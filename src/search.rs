use crate::{
    index,
    storage::{self, Pages},
    Result,
};
use mongodb::bson::doc;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use tiny_http::{Header, Response, Server};

fn search(pages: &Pages, query: &str) -> Result<Value> {
    let terms: BTreeSet<_> = index::terms(query).take(32).collect();
    if terms.is_empty() {
        return Ok(json!([]));
    }
    let valid = doc! {"$expr":{"$eq":["$indexed","$revision"]}};
    let mut summary = pages.aggregate(
        vec![
            doc! {"$match":valid.clone()},
            doc! {"$group":{"_id":null,"n":{"$sum":1.0},"avg":{"$avg":"$length"}}},
        ],
        None,
    )?;
    let Some(stats) = summary.next().transpose()? else {
        return Ok(json!([]));
    };
    let n = stats.get_f64("n")?;
    let average = stats.get_f64("avg")?.max(1.0);
    let mut weights = HashMap::new();
    for word in &terms {
        let mut filter = valid.clone();
        filter.insert("postings.term", word.as_str());
        let df = pages.count_documents(filter, None)? as f64;
        weights.insert(word.as_str(), ((n + 1.0) / (df + 0.5)).ln());
    }
    let mut filter = valid;
    filter.insert(
        "postings.term",
        doc! {"$in":terms.iter().cloned().collect::<Vec<_>>()},
    );
    let mut hits = Vec::new();
    for row in pages.find(filter, None)? {
        let page = row?;
        let length = page.get_i64("length")? as f64;
        let norm = 1.2 * (0.25 + 0.75 * length / average);
        let mut score = 0.0;
        for item in page.get_array("postings")? {
            let Some(post) = item.as_document() else {
                continue;
            };
            if let Some(weight) = weights.get(post.get_str("term")?) {
                let tf = post.get_i64("tf")? as f64;
                score += weight * tf * 2.2 / (tf + norm);
            }
        }
        let rank = page.get_f64("rank").unwrap_or_default();
        let url = page.get_str("_id")?.to_owned();
        let title = page.get_str("title")?;
        let text = page.get_str("text")?;
        let start = text
            .split_whitespace()
            .position(|word| index::terms(word).any(|term| terms.contains(&term)))
            .unwrap_or_default()
            .saturating_sub(6);
        let snippet = text
            .split_whitespace()
            .skip(start)
            .take(32)
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(240)
            .collect::<String>();
        hits.push((score,rank,url,json!({"url":page.get_str("_id")?,"title":title,"snippet":snippet,"score":score,"rank":rank})));
    }
    hits.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then(b.1.total_cmp(&a.1))
            .then(a.2.cmp(&b.2))
    });
    Ok(Value::Array(
        hits.into_iter().take(10).map(|hit| hit.3).collect(),
    ))
}

pub fn run() -> Result<()> {
    let pages = storage::pages()?;
    let bind = std::env::var("CATCAT_BIND").unwrap_or_else(|_| "127.0.0.1:8081".into());
    let server = Server::http(bind).map_err(|err| err.to_string())?;
    for request in server.incoming_requests() {
        let (path, args) = request.url().split_once('?').unwrap_or((request.url(), ""));
        let asset = match path {
            "/" => Some(("text/html", include_str!("../web/index.html"))),
            "/catcat.css" => Some(("text/css", include_str!("../web/catcat.css"))),
            "/catcat.js" => Some(("text/javascript", include_str!("../web/catcat.js"))),
            _ => None,
        };
        if let Some((mime, content)) = asset {
            let response = Response::from_string(content)
                .with_header(Header::from_bytes("Content-Type", mime).unwrap());
            if let Err(err) = request.respond(response) {
                eprintln!("{err}");
            }
            continue;
        }
        let query = url::form_urlencoded::parse(args.as_bytes())
            .find(|(key, _)| key == "q")
            .map(|(_, value)| value);
        let (status, body) = match (path, query) {
            ("/search", Some(q)) if q.len() <= 512 => match search(&pages, &q) {
                Ok(hits) => (200, hits),
                Err(err) => {
                    eprintln!("{err}");
                    (503, json!({"error":"search unavailable"}))
                }
            },
            ("/search", _) => (400, json!({"error":"supply q up to 512 bytes"})),
            _ => (404, json!({"error":"unknown route"})),
        };
        let response = Response::from_string(body.to_string())
            .with_status_code(status)
            .with_header(Header::from_bytes("Content-Type", "application/json").unwrap());
        if let Err(err) = request.respond(response) {
            eprintln!("{err}");
        }
    }
    Ok(())
}
