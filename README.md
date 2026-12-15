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

## Run shared BFS workers with Redis

Use a dedicated Redis instance. Stop older single-worker binaries before upgrading. Run the same command again after interruption. Use a fresh crawl ID for a new scan.

```sh
export CATCAT_REDIS_URL=redis://127.0.0.1:6379/
export CATCAT_CRAWL_ID=docs-001
cargo run --locked -- https://example.org/ 2 100 >> pages.jsonl
```

The crawl ID, seed, depth and budget identify the queue. Redis retains seen URLs after completion. An interrupted page can appear twice in the output, so deduplicate by URL. Fetch failures are terminal for that crawl. Redis durability depends on your Redis persistence settings.

To share work, start the same command in another terminal with the same environment and arguments, writing to a separate output file. Each worker fetches robots.txt. Redis allows one request start per second per origin across workers. Slow requests may overlap within one depth. The next depth waits for active jobs to finish.

A claim lasts 60 seconds. Another worker can retry an expired claim. Pages that take longer than the lease to process may be repeated. Run the concurrency test with CATCAT_REDIS_URL set using `python3 tests/workers.py`.

## Store a crawl

Run MongoDB 7, then use `target/debug/catcat store < pages.jsonl`. Set CATCAT_MONGO_URL and CATCAT_DB to override localhost and the catcat database. Each URL has one record. Equal text shares a SHA-256 hash. The fetched timestamp records ingestion time.

Run `target/debug/catcat index` after ingestion. MongoDB's multikey index maps normalized terms to pages with term counts. Each page update replaces its posting list atomically.

Run `target/debug/catcat backlinks` to refresh the reverse link index. Query `db.pages.find({targets: url})` for referring pages. Repeated and self links are excluded.

Run `target/debug/catcat rank` after backlinks. PageRank uses 0.85 damping, redistributes dangling mass uniformly and keeps the current graph in RAM.

Run `target/debug/catcat search` then request `http://127.0.0.1:8081/search?q=rust`. Set CATCAT_BIND to change the listener. BM25 ranks the top ten results with PageRank breaking ties. Statistics are calculated at query time for small collections.

## Reverse proxy

Start the search command once per port with CATCAT_BIND set to 127.0.0.1:8081 and 127.0.0.1:8082. From the repository root run the following with Nginx installed.

```sh
mkdir -p target/nginx/logs
nginx -p "$PWD/target/nginx/" -c "$PWD/nginx.conf" -g 'daemon off;'
```

Search at `http://127.0.0.1:8080/search?q=rust`. Nginx retries the other engine on connection errors, timeouts or HTTP 503.

## Automatic worker scaling

With MongoDB and Redis running, build with `cargo build --locked`. Start a crawl with a unique ID.

```sh
export CATCAT_REDIS_URL=redis://127.0.0.1:6379/
export CATCAT_CRAWL_ID=demo-001
export CATCAT_MAX_WORKERS=4
target/debug/catcat scale https://example.org/ 2 100
```

The scale command stores pages before acknowledging Redis jobs, then runs indexing, backlink processing and PageRank. It sizes each batch to available jobs up to the per-process limit (1–32). Threads exit after their batch. Multiple hosts can share the crawl queue. Run search and Nginx separately. Use a fresh crawl ID to recrawl. This is process-level scaling on provisioned hosts.

For the full integration test install PyMongo and Nginx, start Redis and MongoDB, build the debug binary, set CATCAT_REDIS_URL and run `python3 tests/pipeline.py`. The test needs free ports 8080–8082.

On networks requiring an outbound HTTP proxy, set CATCAT_USE_PROXY=1 to use the proxy environment for the spider. TLS uses the system trust store. Leave this unset for local fixture tests.

## Browser search

Open `http://127.0.0.1:8080/` through Nginx or `http://127.0.0.1:8081/` directly on the query engine. Searches use the same indexed data as the JSON API. A URL such as `/?q=rust` opens directly to results.

For an existing Ubuntu deployment using a custom Nginx site, update the proxy location from `location = /search` to `location /` and reload Nginx. Rebuild and restart the CatCat search service to load the bundled frontend.

## Daily background crawls on Ubuntu EC2

Use the Ubuntu VPS setup with /usr/local/bin/catcat, Python 3, redis-tools, local Redis and MongoDB. From the repository root run:

```sh
sudo sh deploy/install-crawl.sh
sudo journalctl -u catcat-crawl.service -n 40 --no-pager
systemctl list-timers catcat-crawl.timer
```

Installation starts a background refresh immediately and schedules one daily at 03:00 UTC (08:30 IST). A missed run is caught up after boot. Systemd runs one copy of the service at a time. Reinstalling preserves your seed list.

Edit `sudo nano /etc/catcat/seeds.txt` to choose sites. Each line contains a direct HTML URL, maximum link depth and URL budget separated by spaces. Blank lines and whole-line comments beginning with # are ignored. The starter entry targets Bleach (manga) on Wikipedia, depth 1 with a 25-URL budget. Sites can restrict fetching. Coverage depends on seeds and same-origin links.

The service runs as ubuntu with two workers per seed. Each seed gets a fresh crawl ID, up to one hour, and a full index and rank refresh via scale. A failed seed marks the run failed while later seeds still run. The service has a 12-hour overall limit. Redis cleanup targets only that scheduled ID. Previous MongoDB pages remain searchable until updated or removed manually.

For custom databases, set CATCAT_MONGO_URL and CATCAT_DB to the same values as the query engines in /etc/catcat/crawl.env before installing. This optional systemd environment file also accepts CATCAT_REDIS_URL, CATCAT_USE_PROXY and CATCAT_MAX_WORKERS. Use one KEY=value per line and restrict the file to root when it contains credentials.

Run `sudo systemctl start --no-block catcat-crawl.service` to refresh after edits. Disable future runs with `sudo systemctl disable --now catcat-crawl.timer`.
