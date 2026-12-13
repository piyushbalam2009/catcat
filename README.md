# CatCat

Run the single-worker BFS spider with a recent stable Rust toolchain.

```sh
cargo run --release -- https://example.org/ 2 100 > pages.jsonl
```

Arguments are the seed URL, maximum link depth (default 2) and unique URL budget (default 100 including the seed). Each JSON line contains url, depth, title, text and same-origin links. Use a direct HTML URL. Redirects are skipped. The spider checks robots.txt and waits one second between requests.

## Test locally

```sh
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo build
python3 tests/crawl.py
```

The HTTP fixture checks request order, cycles, fragments, denied paths, depth and page limits, and extracted content.

## Resume with Redis

Use one active spider per crawl with a dedicated Redis instance. Run the same command again after interruption. Use a fresh crawl ID for a new scan.

```sh
export CATCAT_REDIS_URL=redis://127.0.0.1:6379/
export CATCAT_CRAWL_ID=docs-001
cargo run --locked -- https://example.org/ 2 100 >> pages.jsonl
```

The crawl ID, seed, depth and budget identify the queue. Redis retains seen URLs after completion. An interrupted page can appear twice in the output, so deduplicate by URL. Fetch failures are terminal for that crawl. Redis durability depends on your Redis persistence settings.
