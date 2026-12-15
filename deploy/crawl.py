"""Run one scheduled refresh using the installed CatCat binary."""
import os
from pathlib import Path
import subprocess
import sys
import uuid


def refresh(path):
    env = os.environ.copy()
    redis_url = env.setdefault("CATCAT_REDIS_URL", "redis://127.0.0.1:6379/")
    redis = ["redis-cli", "-u", redis_url]
    failed = False
    attempted = False
    for number, line in enumerate(path.read_text().splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        fields = line.split()
        if (len(fields) != 3 or not fields[0].startswith(("https://", "http://"))
                or not fields[1].isdecimal() or not fields[2].isdecimal()
                or int(fields[2]) == 0):
            print(f"Invalid seed on line {number}", file=sys.stderr)
            failed = True
            continue

        attempted = True
        crawl_id = "daily-" + uuid.uuid4().hex
        env["CATCAT_CRAWL_ID"] = crawl_id
        print(f"Refreshing {fields[0]} ({crawl_id})")
        try:
            subprocess.run(["catcat", "scale", *fields], env=env, check=True, timeout=3600)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
            print(f"Seed {number} failed: {error}", file=sys.stderr)
            failed = True

        # Scheduled runs never reuse their UUID. Release only this job's queue data.
        try:
            keys = subprocess.check_output(
                [*redis, "--scan", "--pattern", f"catcat:{crawl_id}:*"], timeout=30
            ).splitlines()
            if keys:
                subprocess.run([*redis, "UNLINK", *keys], check=True, timeout=30,
                               stdout=subprocess.DEVNULL)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired, OSError) as error:
            print(f"Redis cleanup failed for {crawl_id}: {type(error).__name__}", file=sys.stderr)
            failed = True

    if not attempted:
        print("No valid seeds configured", file=sys.stderr)
    return int(failed or not attempted)


if __name__ == "__main__":
    sys.exit(refresh(Path(sys.argv[1])))
