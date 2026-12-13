import os
import uuid
import json
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

os.environ["CATCAT_CRAWL_ID"] = uuid.uuid4().hex

pages = {
    "/robots.txt": "User-agent: *\nDisallow: /private\n",
    "/": '<a href="/private"></a><a href="/a"></a><a href="/a#x"></a><a href="/b"></a><a href="https://example.org"></a>',
    "/a": '<a href="c"></a><a href="/"></a>',
    "/b": '<a href="/c"></a>',
    "/c": '<title>Cat</title><p>Found it</p><a href="/deep"></a>',
}
visited = []


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        visited.append(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(pages.get(self.path, "").encode())


with HTTPServer(("127.0.0.1", 0), Handler) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    seed = f"http://127.0.0.1:{server.server_port}/"
    output = subprocess.check_output(["target/debug/catcat", seed], timeout=15)
    rows = [json.loads(line) for line in output.splitlines()]
    assert visited == list(pages), visited
    assert [row["depth"] for row in rows] == [0, 1, 1, 2]
    assert rows[-1]["title"] == "Cat" and rows[-1]["text"] == "Found it"
    visited.clear()
    subprocess.run(["target/debug/catcat", seed, "2", "2"], check=True, timeout=10)
    assert visited == ["/robots.txt", "/", "/a"], visited
    visited.clear()
    subprocess.run(["target/debug/catcat", seed, "0"], check=True, timeout=10)
    assert visited == ["/robots.txt", "/"], visited

    visited.clear()
    denied = subprocess.run(
        ["target/debug/catcat", seed + "private"], capture_output=True, timeout=10
    )
    assert denied.returncode != 0 and not denied.stdout
    assert visited == ["/robots.txt"], visited
    if "CATCAT_REDIS_URL" in os.environ:
        visited.clear()
        subprocess.run(["target/debug/catcat", seed], check=True, timeout=10)
        assert visited == ["/robots.txt"], visited
    server.shutdown()
