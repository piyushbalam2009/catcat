use crate::{Result, Url};
use redis::Commands;
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub struct Frontier {
    queue: VecDeque<(Url, usize)>,
    seen: HashSet<Url>,
    store: Option<redis::Connection>,
    key: String,
    budget: usize,
}

impl Frontier {
    pub fn open(seed: &Url, depth: usize, budget: usize) -> Result<Self> {
        let mut frontier = Self {
            budget,
            ..Self::default()
        };
        if let Ok(endpoint) = std::env::var("CATCAT_REDIS_URL") {
            let id = std::env::var("CATCAT_CRAWL_ID")?;
            if id.is_empty() {
                return Err("empty crawl ID".into());
            }
            frontier.store = Some(redis::Client::open(endpoint)?.get_connection()?);
            frontier.key = format!("catcat:{id}:{depth}:{budget}:{seed}");
        }
        frontier.add(seed, 0)?;
        Ok(frontier)
    }

    pub fn add(&mut self, url: &Url, depth: usize) -> Result<()> {
        if let Some(db) = &mut self.store {
            redis::Script::new(
                r#"
                if redis.call('SCARD', KEYS[1]) < tonumber(ARGV[1])
                    and redis.call('SADD', KEYS[1], ARGV[2]) == 1 then
                    redis.call('RPUSH', KEYS[2], ARGV[3])
                end
                return 1
            "#,
            )
            .key(format!("{}:seen", self.key))
            .key(format!("{}:pending", self.key))
            .arg(self.budget)
            .arg(url.as_str())
            .arg(format!("{depth} {url}"))
            .invoke::<i32>(db)?;
        } else if self.seen.len() < self.budget && self.seen.insert(url.clone()) {
            self.queue.push_back((url.clone(), depth));
        }
        Ok(())
    }

    // Leave the current page pending until its output and discoveries are complete.
    pub fn current(&mut self) -> Result<Option<(Url, usize)>> {
        let Some(db) = &mut self.store else {
            return Ok(self.queue.front().cloned());
        };
        let item: Option<String> = db.lindex(format!("{}:pending", self.key), 0)?;
        let Some(item) = item else { return Ok(None) };
        let (depth, url) = item.split_once(' ').ok_or("invalid queue entry")?;
        Ok(Some((Url::parse(url)?, depth.parse()?)))
    }

    pub fn finish(&mut self, url: &Url, depth: usize) -> Result<()> {
        if let Some(db) = &mut self.store {
            let removed: bool = redis::Script::new(
                r#"
                if redis.call('LINDEX', KEYS[1], 0) ~= ARGV[1] then return 0 end
                redis.call('LPOP', KEYS[1])
                return 1
            "#,
            )
            .key(format!("{}:pending", self.key))
            .arg(format!("{depth} {url}"))
            .invoke(db)?;
            if !removed {
                return Err("crawl already advanced".into());
            }
        } else {
            self.queue.pop_front();
        }
        Ok(())
    }
}
