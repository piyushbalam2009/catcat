use crate::{Result, Url};

use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub struct Frontier {
    queue: VecDeque<(Url, usize)>,
    seen: HashSet<Url>,
    store: Option<redis::Connection>,
    key: String,
    budget: usize,
    throttle: String,
    job: String,
    token: String,
}

impl Frontier {
    pub fn workers(&mut self, limit: usize) -> Result<Vec<Self>> {
        let db = self
            .store
            .as_mut()
            .ok_or("scale requires CATCAT_REDIS_URL and CATCAT_CRAWL_ID")?;
        let pending: usize = redis::cmd("LLEN")
            .arg(format!("{}:pending", self.key))
            .query(db)?;
        let active: usize = redis::cmd("HLEN")
            .arg(format!("{}:active", self.key))
            .query(db)?;
        let count = pending.max(usize::from(active > 0)).min(limit);
        let client = redis::Client::open(std::env::var("CATCAT_REDIS_URL")?)?;
        (0..count)
            .map(|_| {
                Ok(Self {
                    store: Some(client.get_connection()?),
                    key: self.key.clone(),
                    budget: self.budget,
                    throttle: self.throttle.clone(),
                    ..Self::default()
                })
            })
            .collect()
    }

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
            frontier.throttle = format!("catcat:rate:{}", seed.origin().ascii_serialization());
            frontier.key = format!("catcat:{id}:{depth}:{budget}:{seed}");
        }
        if let Some(db) = &mut frontier.store {
            while redis::cmd("SET")
                .arg(&frontier.throttle)
                .arg(1)
                .arg("PX")
                .arg(1000)
                .arg("NX")
                .query::<Option<String>>(db)?
                .is_none()
            {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        Ok(frontier)
    }

    pub fn add(&mut self, url: &Url, depth: usize) -> Result<()> {
        if let Some(db) = &mut self.store {
            redis::Script::new(
                r#"
                if ARGV[4] ~= '' and redis.call('HGET', KEYS[3], ARGV[4]) ~= ARGV[5] then
                    return redis.error_reply('lease lost')
                end
                if redis.call('SCARD', KEYS[1]) < tonumber(ARGV[1])
                    and redis.call('SADD', KEYS[1], ARGV[2]) == 1 then
                    redis.call('RPUSH', KEYS[2], ARGV[3])
                end
                return 1
            "#,
            )
            .key(format!("{}:seen", self.key))
            .key(format!("{}:pending", self.key))
            .key(format!("{}:active", self.key))
            .arg(self.budget)
            .arg(url.as_str())
            .arg(format!("{depth} {url}"))
            .arg(&self.job)
            .arg(&self.token)
            .invoke::<i32>(db)?;
        } else if self.seen.len() < self.budget && self.seen.insert(url.clone()) {
            self.queue.push_back((url.clone(), depth));
        }
        Ok(())
    }

    // Leave the current page pending until its output and discoveries are complete.
    pub fn current(&mut self) -> Result<Option<(Url, usize)>> {
        let Some(db) = &mut self.store else {
            if !self.queue.is_empty() {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            return Ok(self.queue.front().cloned());
        };
        loop {
            let (job, token): (String, String) = redis::Script::new(include_str!("claim.lua"))
                .key(format!("{}:pending", self.key))
                .key(format!("{}:active", self.key))
                .key(format!("{}:sequence", self.key))
                .key(&self.throttle)
                .invoke(db)?;
            match job.as_str() {
                "done" => return Ok(None),
                "wait" => std::thread::sleep(std::time::Duration::from_millis(100)),
                _ => {
                    self.job = job;
                    self.token = token;
                    let (depth, url) = self.job.split_once(' ').ok_or("invalid queue entry")?;
                    return Ok(Some((Url::parse(url)?, depth.parse()?)));
                }
            }
        }
    }

    pub fn finish(&mut self) -> Result<()> {
        if let Some(db) = &mut self.store {
            let removed: bool = redis::Script::new(
                r#"
                if redis.call('HGET', KEYS[1], ARGV[1]) ~= ARGV[2] then return 0 end
                return redis.call('HDEL', KEYS[1], ARGV[1])
            "#,
            )
            .key(format!("{}:active", self.key))
            .arg(&self.job)
            .arg(&self.token)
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
