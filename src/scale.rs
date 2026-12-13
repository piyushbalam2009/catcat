use crate::{storage::Pages, Result};
use mongodb::bson::Document;

pub fn limit() -> Result<usize> {
    let n = std::env::var("CATCAT_MAX_WORKERS")
        .unwrap_or_else(|_| "4".into())
        .parse()?;
    if !(1..=32).contains(&n) {
        return Err("worker limit must be 1..32".into());
    }
    Ok(n)
}

// Only start workers for available jobs. Join each batch before sizing the next.
pub fn batch<T: Send>(
    name: &str,
    jobs: Vec<T>,
    work: impl Fn(T) -> Result<()> + Sync,
) -> Result<()> {
    eprintln!("{name} workers={}", jobs.len());
    std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .into_iter()
            .map(|job| scope.spawn(|| work(job)))
            .collect();
        for handle in handles {
            handle.join().map_err(|_| "worker panicked")??;
        }
        Ok(())
    })
}

pub fn documents(
    name: &str,
    pages: &Pages,
    filter: Document,
    work: impl Fn(Document) -> Result<()> + Sync,
) -> Result<()> {
    let workers = limit()?;
    let mut cursor = pages.find(filter, None)?;
    loop {
        let jobs = cursor
            .by_ref()
            .take(workers)
            .collect::<mongodb::error::Result<Vec<_>>>()?;
        if jobs.is_empty() {
            return Ok(());
        }
        batch(name, jobs, &work)?;
    }
}
