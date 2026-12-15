import json
import os
import subprocess
import uuid

from pymongo import MongoClient

os.environ["CATCAT_DB"] = "test_" + uuid.uuid4().hex
client = MongoClient(os.getenv("CATCAT_MONGO_URL", "mongodb://127.0.0.1:27017"))
db = client[os.environ["CATCAT_DB"]]
pages = db.pages


def run(command, *rows):
    return subprocess.check_output(
        ["target/debug/catcat", command],
        input="".join(json.dumps(row) + "\n" for row in rows),
        text=True, timeout=30
    )


a = {"url": "https://test/a", "title": "Start", "text": "rust rust", "links": ["https://test/b"] * 2}
b = {"url": "https://test/b", "title": None, "text": "rust search", "links": []}
run("store", a, b, a)
assert pages.count_documents({}) == 2
first = pages.find_one({"_id": a["url"]})
assert first["fetched"] and len(first["hash"]) == 64
run("store", dict(b, text=a["text"]))
assert pages.count_documents({"hash": first["hash"]}) == 2
run("store", b)
run("index")
assert pages.count_documents({"postings.term":"rust"}) == 2
assert {"term":"rust","tf":2} in pages.find_one({"_id":a["url"]})["postings"]
run("store", dict(b, text="other"))
run("index")
assert pages.count_documents({"postings.term":"search"}) == 0
run("store", b)
run("index")
run("backlinks")
assert pages.find_one({"targets":b["url"]})["targets"] == [b["url"]]
run("store", dict(a, links=[a["url"]]))
run("backlinks")
assert pages.count_documents({"targets":b["url"]}) == 0
run("store", a)
run("backlinks")
run("index")
run("rank")
scores = {row["_id"]:row["rank"] for row in pages.find()}
assert abs(sum(scores.values()) - 1) < 1e-8
assert scores[b["url"]] > scores[a["url"]]
import time
from urllib.request import urlopen


def query(q, port=8081):
    for _ in range(60):
        try:
            with urlopen(f"http://127.0.0.1:{port}/search?q={q}", timeout=5) as response:
                return json.load(response)
        except OSError:
            time.sleep(0.1)
    raise AssertionError("search unavailable")


engine = subprocess.Popen(["target/debug/catcat", "search"])
try:
    results = query("RUST")
    assert [hit["url"] for hit in results] == [a["url"], b["url"]], results
    assert query("search")[0]["snippet"] == "rust search"
    assert query("absent") == []
    import tempfile
    with tempfile.TemporaryDirectory() as prefix:
        os.mkdir(prefix + "/logs")
        proxy = subprocess.Popen(["nginx", "-p", prefix + "/", "-c", os.path.abspath("nginx.conf"), "-g", "daemon off;"])
        try:
            for path, content_type, marker in [
                ("/?q=rust", "text/html", b"search-form"),
                ("/catcat.css", "text/css", b".search-box"),
                ("/catcat.js", "text/javascript", b"URLSearchParams"),
            ]:
                with urlopen(f"http://127.0.0.1:8080{path}", timeout=5) as response:
                    assert response.headers.get_content_type() == content_type
                    assert marker in response.read()
            assert query("rust", 8080) == results
            import threading
            from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

            class Site(BaseHTTPRequestHandler):
                def do_GET(self):
                    bodies = {
                        "/": '<a href="/one">one</a><a href="/two">two</a>',
                        "/one": '<title>Discover</title><p>quasar</p><a href="/end">end</a>',
                        "/two": "<p>other</p>",
                        "/end": "<p>finish</p>",
                        "/robots.txt": "User-agent: *\nAllow: /\n",
                    }
                    self.send_response(200)
                    self.send_header("Content-Type", "text/html")
                    self.end_headers()
                    self.wfile.write(bodies[self.path].encode())

            with ThreadingHTTPServer(("127.0.0.1", 0), Site) as site:
                threading.Thread(target=site.serve_forever, daemon=True).start()
                seed = f"http://127.0.0.1:{site.server_port}/"
                env = dict(os.environ, CATCAT_CRAWL_ID=uuid.uuid4().hex, CATCAT_MAX_WORKERS="2")
                job = subprocess.run(["target/debug/catcat", "scale", seed],
                                     check=True, env=env, text=True, stderr=subprocess.PIPE, timeout=40)
                sizes = [line for line in job.stderr.splitlines() if line.startswith("spider workers=")]
                assert sizes == ["spider workers=1", "spider workers=2", "spider workers=1"], job.stderr
                assert "index workers=2" in job.stderr and "backlinks workers=2" in job.stderr
                assert query("quasar", 8080)[0]["url"] == seed + "one"
                assert pages.find_one({"_id": seed + "end"})["rank"] > 0
                site.shutdown()
            assert query("search", 8080)[0]["url"] == b["url"]
        finally:
            proxy.terminate()
            proxy.wait()
finally:
    engine.terminate()
    engine.wait()
client.drop_database(db.name)
