mod backlinks;
mod index;
mod rank;
mod scale;
mod search;
mod storage;
use scraper::{Html, Selector};
use serde_json::json;
mod frontier;
use std::io::Read;
use std::time::Duration;
use texting_robots::Robot;
use url::Url;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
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
    let mut args = std::env::args().skip(1).peekable();
    let scaling = match args.peek().map(String::as_str) {
        Some("search") => return search::run(),
        Some("rank") => return rank::run(),
        Some("backlinks") => return backlinks::run(),
        Some("index") => return index::run(),
        Some("store") => return storage::run(),
        Some("scale") => {
            args.next();
            true
        }
        _ => false,
    };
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
        .try_proxy_from_env(std::env::var("CATCAT_USE_PROXY").as_deref() == Ok("1"))
        .redirects(0)
        .timeout(Duration::from_secs(15))
        .build();
    let mut queue = frontier::Frontier::open(&seed, max_depth, budget)?;
    let rules = match client.get(seed.join("/robots.txt")?.as_str()).call() {
        Ok(response) if response.status() == 200 => {
            Some(Robot::new(AGENT, read(response)?.as_bytes()).map_err(|e| format!("{e:?}"))?)
        }
        Err(ureq::Error::Status(404, _)) => None,
        Err(error) => return Err(format!("cannot load robots.txt: {error}").into()),
        Ok(response) => return Err(format!("robots.txt HTTP {}", response.status()).into()),
    };
    if rules
        .as_ref()
        .is_some_and(|bot| !bot.allowed(seed.as_str()))
    {
        return Err("seed disallowed".into());
    }
    queue.add(&seed, 0)?;
    let spider = Spider {
        seed,
        max_depth,
        client,
        rules,
    };
    if scaling {
        use std::sync::atomic::{AtomicBool, Ordering};
        let attempted = AtomicBool::new(false);
        let stored = AtomicBool::new(false);
        let limit = scale::limit()?;
        let pages = storage::pages()?;
        loop {
            let jobs = queue.workers(limit)?;
            if jobs.is_empty() {
                break;
            }
            scale::batch("spider", jobs, |mut worker| {
                if let Some((url, depth)) = worker.current()? {
                    attempted.store(true, Ordering::Relaxed);
                    if spider.visit(&mut worker, url, depth, Some(&pages))? {
                        stored.store(true, Ordering::Relaxed);
                    }
                }
                Ok(())
            })?;
        }
        if attempted.load(Ordering::Relaxed) && !stored.load(Ordering::Relaxed) {
            return Err("no pages fetched".into());
        }
        index::run()?;
        backlinks::run()?;
        return rank::run();
    }
    let mut attempted = false;
    let mut success = false;
    while let Some((url, depth)) = queue.current()? {
        attempted = true;
        success |= spider.visit(&mut queue, url, depth, None)?;
    }
    if attempted && !success {
        return Err("no pages fetched".into());
    }
    Ok(())
}

struct Spider {
    seed: Url,
    max_depth: usize,
    client: ureq::Agent,
    rules: Option<Robot>,
}

impl Spider {
    fn visit(
        &self,
        queue: &mut frontier::Frontier,
        url: Url,
        depth: usize,
        pages: Option<&storage::Pages>,
    ) -> Result<bool> {
        let anchors = Selector::parse("a[href]").unwrap();
        let title = Selector::parse("title").unwrap();
        let content = Selector::parse("h1,h2,h3,p,li,pre").unwrap();
        let page = match fetch(&self.client, &url) {
            Ok(page) => page,
            Err(error) => {
                eprintln!("{url}: {error}");
                queue.finish()?;
                return Ok(false);
            }
        };

        let mut links = Vec::new();
        for anchor in page.select(&anchors) {
            let Ok(mut link) = url.join(anchor.value().attr("href").unwrap()) else {
                continue;
            };
            link.set_fragment(None);
            if link.origin() != self.seed.origin()
                || link.scheme() != self.seed.scheme()
                || !link.username().is_empty()
                || link.password().is_some()
            {
                continue;
            }
            if depth < self.max_depth
                && self
                    .rules
                    .as_ref()
                    .is_none_or(|bot| bot.allowed(link.as_str()))
            {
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
        let record =
            json!({"url":url.as_str(),"depth":depth,"title":heading,"text":text,"links":links});
        if let Some(db) = pages {
            storage::save(db, serde_json::from_value(record)?)?;
        } else {
            println!("{record}");
        }
        queue.finish()?;
        Ok(true)
    }
}
