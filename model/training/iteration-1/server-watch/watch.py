"""Watch one Distil training run across CLI errors, failed jobs and restarts."""
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
from datetime import datetime, timezone
from decimal import Decimal

RUN = Path(__file__).resolve().parents[1]
if __name__ == "__main__" and sys.argv[1:] == ["--full"]:
    HERE, receipt_prefix, config = RUN / "full-server-watch", "train", "train.yaml"
elif __name__ != "__main__" or not sys.argv[1:]:
    HERE, receipt_prefix, config = RUN / "server-watch", "memory", "train-memory-check.yaml"
else:
    raise SystemExit("Usage: watch.py [--full]")
DATASET = json.loads((RUN / (receipt_prefix + "-dataset.json")).read_text())["id"]
FIRST = json.loads((RUN / (receipt_prefix + "-slm.json")).read_text())["id"]
STATE = HERE / "status.json"
CLI = str(Path.home() / ".local/bin/distil")
FAILED = {"JOB_FAILURE", "JOB_FAILED", "JOB_ERROR"}
CANCELLED = {"JOB_STOPPED", "JOB_CANCELLED", "JOB_CANCELED"}
POLL = 120


def now():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def save(path, data):
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, indent=2) + "\n")
    tmp.replace(path)


def call(*args):
    cmd = subprocess.run([CLI, "slm", *args], capture_output=True, text=True, timeout=90)
    if cmd.returncode != 0:
        raise RuntimeError((cmd.stdout or cmd.stderr or "CLI failed")[-450:])
    return cmd.stdout


def quote_value(quote, label):
    return Decimal(re.search(re.escape(label) + r":\s*\$([\d,.]+)", quote)[1].replace(",", ""))


def step(state):
    job = state["attempts"][-1]
    status = json.loads(call("status", "--output", "json", job))["status"]
    state.update(status=status, checked=now())
    state.pop("read_error", None)
    save(STATE, state)
    if status == "JOB_SUCCESS":
        state["finished"] = now()
        save(STATE, state)
        return True
    if status in CANCELLED:
        state["stopped"] = "Remote cancellation"
        save(STATE, state)
        return True
    if status not in FAILED:
        return False

    # Reconcile before creating: a prior submit may have succeeded without
    # delivering its receipt. Each watched run uses its own dataset.
    jobs = json.loads(call("list", "--output", "json"))
    discovered = sorted((j for j in jobs if j["dataset_id"] == DATASET
                         and j["id"] not in state["attempts"]), key=lambda j: j["created_at"])
    if discovered:
        state["attempts"].append(discovered[-1]["id"])
        state.pop("pending", None)
        save(STATE, state)
        return False
    if state.get("pending"):
        # Give a timed-out create time to appear in repeated successful lists.
        # If the server never created it, resume retries after that grace period.
        state["absent_checks"] = state.get("absent_checks", 0) + 1
        save(STATE, state)
        age = datetime.now(timezone.utc) - datetime.fromisoformat(state["pending"])
        if age.total_seconds() < 1800 or state["absent_checks"] < 5:
            return False

    receipt = HERE / (job + "-failure.json")
    if not receipt.exists():
        save(receipt, json.loads(call("logs", "--output", "json", job)))
    cmd = ["create-from-dataset", "--config", str(RUN / config), DATASET]
    quote = call(*cmd, "--dry-run")
    if quote_value(quote, "Estimated Cost") > quote_value(quote, "Balance"):
        raise RuntimeError("Retry quote exceeds available Distil credit")
    state["pending"] = now()
    state["absent_checks"] = 0
    save(STATE, state)
    try:
        new_job = json.loads(call(*cmd, "--output", "json"))
        if new_job.get("dataset_id") != DATASET or not new_job.get("id"):
            raise ValueError("Unexpected creation receipt")
    except (RuntimeError, subprocess.TimeoutExpired, ValueError) as exc:
        # A DNS failure cannot have reached the service. Other ambiguous
        # responses must be reconciled using the remote job list.
        if re.search(r"ENOTFOUND|ECONNREFUSED|EAI_AGAIN|insufficient balance|rate limit|too many requests", str(exc), re.I):
            state.pop("pending", None)
        save(STATE, state)
        raise
    state["attempts"].append(new_job["id"])
    state.pop("pending", None)
    save(STATE, state)
    return False


def main():
    with (HERE / ".lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
        state = json.loads(STATE.read_text()) if STATE.exists() else {"attempts": [FIRST], "dataset": DATASET}
        if state.get("finished") or state.get("stopped"):
            return
        state["pid"] = os.getpid()
        # Release the idle-sleep assertion automatically when this watcher exits.
        subprocess.Popen(["/usr/bin/caffeinate", "-i", "-w", str(os.getpid())])
        while True:
            try:
                if step(state):
                    return
            except (RuntimeError, ValueError, subprocess.TimeoutExpired, KeyError, TypeError) as exc:
                state.update(read_error=str(exc)[-450:], checked=now())
                save(STATE, state)
            time.sleep(POLL)


if __name__ == "__main__":
    main()
