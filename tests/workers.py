"""Two processes share one crawl. A fast sibling must wait for the slow one."""
import json
import os
import subprocess
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

requests = []
slow_done = threading.Event()
overlap = threading.Event()
early = threading.Event()


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        requests.append((self.path, time.monotonic()))
        body = ""
        if self.path == "/":
            body = '<a href="/slow"></a><a href="/fast"></a>'
        elif self.path == "/slow":
            time.sleep(3.5)
            slow_done.set()
            body = '<a href="/shared"></a>'
        elif self.path == "/fast":
            if not slow_done.is_set():
                overlap.set()
            body = '<a href="/shared"></a>'
        elif self.path == "/shared" and not slow_done.is_set():
            early.set()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(body.encode())


os.environ["CATCAT_CRAWL_ID"] = uuid.uuid4().hex
with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    seed = f"http://127.0.0.1:{server.server_port}/"
    workers = [
        subprocess.Popen(["target/debug/catcat", seed], stdout=subprocess.PIPE)
        for _ in range(2)
    ]
    try:
        outputs = [worker.communicate(timeout=25)[0] for worker in workers]
        assert all(worker.returncode == 0 for worker in workers)
        assert all(outputs)
        rows = [json.loads(line) for output in outputs for line in output.splitlines()]
        assert sorted(row["depth"] for row in rows) == [0, 1, 1, 2]
        assert overlap.is_set() and not early.is_set(), requests
        paths = [path for path, _ in requests if path != "/robots.txt"]
        assert paths == ["/", "/slow", "/fast", "/shared"], paths
        for previous, current in zip(requests, requests[1:]):
            assert current[1] - previous[1] >= 0.9, requests
    finally:
        for worker in workers:
            if worker.poll() is None:
                worker.kill()
            worker.wait()
        server.shutdown()
