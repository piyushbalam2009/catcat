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
