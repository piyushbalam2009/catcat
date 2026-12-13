mod backlinks;
mod index;
mod rank;
mod search;
mod storage;
use scraper::{Html, Selector};
use serde_json::json;
mod frontier;
use std::io::Read;
use std::time::Duration;
use texting_robots::Robot;
use url::Url;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const AGENT: &str = "CatCat";
const LIMIT: u64 = 2_000_000;

fn read(response: ureq::Response) -> Result<String> {
    let mut body = String::new();
    response
        .into_reader()
        .take(LIMIT + 1)
        .read_to_string(&mut body)?;
    if body.len() as u64 > LIMIT {
        return Err("response too large".into());
    }
    Ok(body)
}

fn fetch(client: &ureq::Agent, url: &Url) -> Result<Html> {
    let response = client.get(url.as_str()).call()?;
    if response.status() != 200 || response.content_type() != "text/html" {
        return Err("expected HTTP 200 HTML".into());
    }
    Ok(Html::parse_document(&read(response)?))
}

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("search") {
        return search::run();
    }
    if std::env::args().nth(1).as_deref() == Some("rank") {
        return rank::run();
    }
    if std::env::args().nth(1).as_deref() == Some("backlinks") {
        return backlinks::run();
    }
    if std::env::args().nth(1).as_deref() == Some("index") {
        return index::run();
    }
    if std::env::args().nth(1).as_deref() == Some("store") {
        return storage::run();
    }
    let mut args = std::env::args().skip(1);
    let mut seed = Url::parse(&args.next().ok_or("usage: catcat URL [depth] [pages]")?)?;
    let max_depth: usize = args.next().as_deref().unwrap_or("2").parse()?;
    let budget: usize = args.next().as_deref().unwrap_or("100").parse()?;
    if !matches!(seed.scheme(), "http" | "https")
        || budget == 0
        || !seed.username().is_empty()
        || seed.password().is_some()
    {
        return Err("expected HTTP(S) URL without credentials and positive budget".into());
    }
    seed.set_fragment(None);
    let client = ureq::AgentBuilder::new()
        .user_agent(AGENT)
        .redirects(0)
        .timeout(Duration::from_secs(15))
        .build();
    let mut queue = frontier::Frontier::open(&seed, max_depth, budget)?;
    let rules = match client.get(seed.join("/robots.txt")?.as_str()).call() {
        Ok(response) if response.status() == 200 => {
            Some(Robot::new(AGENT, read(response)?.as_bytes()).map_err(|e| format!("{e:?}"))?)
        }
        Err(ureq::Error::Status(404, _)) => None,
        _ => return Err("cannot load robots.txt".into()),
    };
    if rules
        .as_ref()
        .is_some_and(|bot| !bot.allowed(seed.as_str()))
    {
        return Err("seed disallowed".into());
    }
    let anchors = Selector::parse("a[href]").unwrap();
    let title = Selector::parse("title").unwrap();
    let content = Selector::parse("h1,h2,h3,p,li,pre").unwrap();
    queue.add(&seed, 0)?;
    let mut attempted = false;
    let mut count = 0;
    while let Some((url, depth)) = queue.current()? {
        attempted = true;

        let page = match fetch(&client, &url) {
            Ok(page) => page,
            Err(error) => {
                eprintln!("{url}: {error}");
                queue.finish()?;
                continue;
            }
        };
        count += 1;
        let mut links = Vec::new();
        for anchor in page.select(&anchors) {
            let Ok(mut link) = url.join(anchor.value().attr("href").unwrap()) else {
                continue;
            };
            link.set_fragment(None);
            if link.origin() != seed.origin()
                || link.scheme() != seed.scheme()
                || !link.username().is_empty()
                || link.password().is_some()
            {
                continue;
            }
            if depth < max_depth && rules.as_ref().is_none_or(|bot| bot.allowed(link.as_str())) {
                queue.add(&link, depth + 1)?;
            }
            links.push(link.to_string());
        }
        let heading = page
            .select(&title)
            .next()
            .map(|node| node.text().collect::<String>());
        let text = page
            .select(&content)
            .flat_map(|node| node.text())
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "{}",
            json!({"url":url.as_str(),"depth":depth,"title":heading,"text":text,"links":links})
        );
        queue.finish()?;
    }
    if count == 0 && attempted {
        return Err("no pages fetched".into());
    }
    Ok(())
}
