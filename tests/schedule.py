import os
import subprocess
import tempfile
import threading
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from pymongo import MongoClient


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        if self.path == "/":
            self.wfile.write(f"<p>{self.server.word}</p>".encode())


os.environ["CATCAT_DB"] = "schedule_test_" + uuid.uuid4().hex
os.environ["PATH"] = str(Path("target/debug").resolve()) + ":" + os.environ["PATH"]
client = MongoClient(os.getenv("CATCAT_MONGO_URL", "mongodb://127.0.0.1:27017"))
db = client[os.environ["CATCAT_DB"]]
with tempfile.TemporaryDirectory() as directory, ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    seeds = Path(directory) / "seeds.txt"
    seed = f"http://127.0.0.1:{server.server_port}/ 0 1"
    try:
        for word, bad in [("first", "http://127.0.0.1:1/ 0 1"), ("updated", "")]:
            seeds.write_text(f"# sample\n{bad}\n{seed}\n")
            server.word = word
            run = subprocess.run(["python3", "deploy/crawl.py", seeds],
                                 capture_output=True, text=True, timeout=45)
            assert run.returncode == int(bool(bad)), run.stderr
            assert db.pages.count_documents({}) == 1
            assert db.pages.find_one({"postings.term": word})["text"] == word
            for line in run.stdout.splitlines():
                if line.startswith("Refreshing "):
                    job = line.split()[-1].strip("()")
                    assert not subprocess.check_output([
                        "redis-cli", "-u", os.environ["CATCAT_REDIS_URL"],
                        "--scan", "--pattern", f"catcat:{job}:*"
                    ])
    finally:
        server.shutdown()
        client.drop_database(db.name)
