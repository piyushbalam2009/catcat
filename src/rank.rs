use crate::{storage, Result};
use mongodb::{bson::doc, options::FindOptions};
use std::collections::HashMap;

fn scores(graph: &[Vec<usize>]) -> Vec<f64> {
    let n = graph.len() as f64;
    let mut rank = vec![1.0 / n; graph.len()];
    for _ in 0..100 {
        let dangling: f64 = graph
            .iter()
            .zip(&rank)
            .filter(|(links, _)| links.is_empty())
            .map(|(_, score)| score)
            .sum();
        let mut next = vec![(0.15 + 0.85 * dangling) / n; graph.len()];
        for (links, score) in graph.iter().zip(&rank) {
            for &target in links {
                next[target] += 0.85 * score / links.len() as f64;
            }
        }
        let delta: f64 = rank.iter().zip(&next).map(|(a, b)| (a - b).abs()).sum();
        rank = next;
        if delta < 1e-10 {
            break;
        }
    }
    rank
}

pub fn run() -> Result<()> {
    let pages = storage::pages()?;
    let options = FindOptions::builder()
        .projection(doc! {"targets":1,"revision":1})
        .build();
    let docs = pages
        .find(doc! {"$expr":{"$eq":["$linked","$revision"]}}, options)?
        .collect::<mongodb::error::Result<Vec<_>>>()?;
    if docs.is_empty() {
        return Ok(());
    }
    let ids: HashMap<_, _> = docs
        .iter()
        .enumerate()
        .map(|(i, page)| Ok((page.get_str("_id")?, i)))
        .collect::<Result<_>>()?;
    let mut graph = Vec::new();
    for page in &docs {
        graph.push(
            page.get_array("targets")?
                .iter()
                .filter_map(|url| ids.get(url.as_str()?).copied())
                .collect(),
        );
    }
    for (page, score) in docs.iter().zip(scores(&graph)) {
        pages.update_one(
            doc! {"_id":page.get_str("_id")?,"revision":page.get_str("revision")?},
            doc! {"$set":{"rank":score}},
            None,
        )?;
    }
    Ok(())
}
