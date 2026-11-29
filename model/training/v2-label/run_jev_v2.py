#!/usr/bin/env python3
"""Evaluate actual Jev (jev-latest) on the 184 repaired v2 briefs using the exact v2 4-label definitions."""

from __future__ import annotations

import concurrent.futures
import hashlib
import json
import os
import statistics
import time
import urllib.error
import urllib.request
from collections import Counter
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent
TRAINING_ROOT = ROOT.parent
V2_JSON_TEST = TRAINING_ROOT / "benchmark/v2/test.jsonl"
V2_LABEL_TEST = TRAINING_ROOT / "benchmark/v2-label/test.jsonl"
OUT_DIR = ROOT / "baseline/jev"
ALLOWED = ("out_of_scope", "low", "medium", "high")


def load_dotenv(path: Path) -> None:
    if not path.exists():
        return
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        k = k.strip()
        v = v.strip().strip('"').strip("'")
        if k and k not in os.environ:
            os.environ[k] = v


def http_post_json(url: str, payload: dict[str, Any], headers: dict[str, str], timeout: int = 45) -> dict[str, Any]:
    body = json.dumps(payload).encode("utf-8")
    req_headers = {
        "Content-Type": "application/json",
        "Accept": "application/json",
        "User-Agent": "pledge-v2-label-eval/1.0",
        **headers,
    }
    req = urllib.request.Request(url, data=body, headers=req_headers, method="POST")
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


V2_INSTRUCTIONS = (
    "Evaluate strictly on the commitment brief itself (do NOT require a named owner, job title, dollar budget, or verbal acceptance quote). "
    "Step 1: Is the commitment brief well-formed? It requires BOTH (a) a concrete, observable deliverable with clear completion criteria "
    "(not open-ended wishes like 'improve morale', behavioral aspirations like 'be more disciplined by Sept 30', or personal errands) "
    "AND (b) a timing condition clear enough to rely on (a specific date, anchored relative deadline like 'Due 4 weeks from today', "
    "or explicit target-vs-promise window like 'aiming for Tuesday, count on Friday'; NOT omitted deadlines, vague timing like 'sometime next week', "
    "or unanchored durations like 'Duration: 12 weeks' / 'Estimated effort: 3 weeks' without a start or target delivery date). "
    "Step 2: If well-formed, forecast the likelihood of delivering full scope by the stated deadline at agreed quality AS WRITTEN."
)

V2_CRITERIA = {
    "out_of_scope": "Needs clarification: missing or non-observable deliverable, personal errand, omitted deadline, vague timing, or unanchored duration/effort estimate with no start or target delivery date",
    "high": "Well-formed commitment brief with high likelihood of full-scope, on-time, agreed-quality delivery as written (adequate slack, ready prerequisites, strong/clean history)",
    "medium": "Well-formed commitment brief with moderate uncertainty or manageable risks as written (tight buffer, minor upstream/review dependencies, partial contention, or zero prior history)",
    "low": "Well-formed commitment brief with low likelihood of full-scope, on-time, agreed-quality delivery as written (blocking prerequisites past deadline, unconfirmed critical external/vendor dependency, heavy shared load against fixed cutoff, or history of slips/skipped tests)",
}


def probe_jev_mode(url: str, key: str, sample_brief: str) -> str:
    """Checks whether Jev supports 4-way `choice` directly; falls back to 2-question `noul` if not."""
    choice_payload = {
        "model": "jev-latest",
        "state": {"commitment_brief": sample_brief},
        "questions": {
            "label": {
                "type": "choice",
                "instructions": V2_INSTRUCTIONS,
                "criteria": V2_CRITERIA,
            }
        },
    }
    try:
        res = http_post_json(url, choice_payload, {"Authorization": f"Bearer {key}"}, timeout=20)
        ans = res.get("answers", {}).get("label", {})
        if ans.get("choice") in ALLOWED:
            return "choice"
    except Exception:
        pass
    return "noul"


def call_jev_row(idx: int, brief: str, expected: str, mode: str, url: str, key: str) -> dict[str, Any]:
    t0 = time.perf_counter()
    if mode == "choice":
        payload = {
            "model": "jev-latest",
            "state": {"commitment_brief": brief},
            "questions": {
                "label": {
                    "type": "choice",
                    "instructions": V2_INSTRUCTIONS,
                    "criteria": V2_CRITERIA,
                }
            },
        }
    else:
        payload = {
            "model": "jev-latest",
            "state": {"commitment_brief": brief},
            "questions": {
                "is_well_formed_brief": {
                    "type": "noul",
                    "instructions": (
                        "Is this commitment brief well-formed enough to assess? Requires BOTH: "
                        "(1) a concrete, observable work deliverable with clear completion criteria (NOT open-ended wishes like 'improve morale', behavioral aspirations, or personal errands), AND "
                        "(2) a concrete timing condition others can rely on (a specific date, an anchored relative deadline like 'Due 4 weeks from today', or an explicit target-vs-promise window; "
                        "NOT omitted deadlines, vague timing like 'sometime next week' or 'roughly end of quarter', and NOT an unanchored duration like 'Duration: 12 weeks' or 'Estimated effort: 3 weeks' without a start date or target delivery date). "
                        "Do NOT require a named owner, job title, dollar budget, or verbal acceptance quote."
                    ),
                },
                "will_succeed_as_written": {
                    "type": "noul",
                    "instructions": (
                        "Conditional on this commitment brief being accepted AS WRITTEN (before any adjustments), how likely is full-scope, agreed-quality delivery by the stated deadline? "
                        "Overestimating a risky commitment is worse than flagging risks. Penalize blocking prerequisites scheduled after the deadline, unverified vendor/external dependencies, "
                        "shared-capacity contention, zero schedule buffer, fixed immovable cutoffs, past late slips or hitting dates by skipping tests/cutting scope, and treat zero prior history as baseline uncertainty."
                    ),
                },
            },
        }

    data = http_post_json(url, payload, {"Authorization": f"Bearer {key}"}, timeout=45)
    ms = (time.perf_counter() - t0) * 1000.0
    model_resolved = data.get("model", "jev-latest")
    usage = data.get("usage") or {}
    in_tok = int(usage.get("input_tokens", 0))
    out_tok = int(usage.get("output_tokens", 0))

    if mode == "choice":
        ans = data["answers"]["label"]
        pred = ans["choice"]
        raw_scores = ans
    else:
        p_clear = float(data["answers"]["is_well_formed_brief"]["noul"])
        p_succ = float(data["answers"]["will_succeed_as_written"]["noul"])
        if p_clear < 0.50:
            pred = "out_of_scope"
        elif p_succ >= 0.72:
            pred = "high"
        elif p_succ >= 0.42:
            pred = "medium"
        else:
            pred = "low"
        raw_scores = {"p_clear": p_clear, "p_succ": p_succ}

    return {
        "row": idx,
        "model": model_resolved,
        "mode": mode,
        "expected": expected,
        "predicted": pred,
        "latency_ms": round(ms, 1),
        "input_tokens": in_tok,
        "output_tokens": out_tok,
        "raw": raw_scores,
    }


def main() -> None:
    repo_root = TRAINING_ROOT.parents[1]
    load_dotenv(repo_root / ".env")
    url = os.environ.get("TYPESAFE_API_URL", "https://api.typesafe.ai/v1/systemone")
    key = os.environ.get("TYPESAFE_API_KEY", "")
    if not key:
        raise SystemExit("TYPESAFE_API_KEY not found in environment or .env")

    label_rows = [json.loads(l) for l in V2_LABEL_TEST.read_text(encoding="utf-8").splitlines() if l.strip()]
    json_rows = [json.loads(l) for l in V2_JSON_TEST.read_text(encoding="utf-8").splitlines() if l.strip()]
    assert len(label_rows) == len(json_rows) == 184

    dataset_sha256 = hashlib.sha256(V2_LABEL_TEST.read_bytes()).hexdigest()
    mode = probe_jev_mode(url, key, label_rows[0]["messages"][1]["content"])
    print(f"Running Jev ({url}, mode={mode}) across {len(label_rows)} v2 briefs...", flush=True)

    def _work(item: tuple[int, dict[str, Any]]) -> dict[str, Any]:
        idx, r = item
        return call_jev_row(idx, r["messages"][1]["content"], r["messages"][2]["content"], mode, url, key)

    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        records = list(pool.map(_work, enumerate(label_rows, 1)))

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / "predictions.jsonl").write_text(
        "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in records),
        encoding="utf-8",
    )

    bare_duration_indices = {
        idx
        for idx, jr in enumerate(json_rows, 1)
        if json.loads(jr["messages"][2]["content"])["success_likelihood"] == "out_of_scope"
        and any("duration" in rk.lower() for rk in json.loads(jr["messages"][2]["content"])["primary_risks"])
    }

    matrix = {lbl: Counter(r["predicted"] for r in records if r["expected"] == lbl) for lbl in ALLOWED}
    in_scope = [r for r in records if r["expected"] != "out_of_scope"]
    oos = [r for r in records if r["expected"] == "out_of_scope"]
    pred_oos = sum(r["predicted"] == "out_of_scope" for r in records)
    tp_oos = sum(r["predicted"] == "out_of_scope" for r in oos)
    oos_rec = tp_oos / max(1, len(oos))
    oos_prec = tp_oos / max(1, pred_oos)
    oos_f1 = (2 * oos_prec * oos_rec / (oos_prec + oos_rec)) if (oos_prec + oos_rec) else 0.0
    bare_caught = sum(
        r["predicted"] == "out_of_scope" for r in records if r["row"] in bare_duration_indices
    )
    latencies = [r["latency_ms"] for r in records]
    in_toks = sum(r["input_tokens"] for r in records)
    out_toks = sum(r["output_tokens"] for r in records)
    est_cost_per_1k = ((in_toks * 0.50 + out_toks * 1.50) / 1_000_000.0) * (1000.0 / len(records))

    metrics = {
        "model": records[0]["model"],
        "mode": mode,
        "dataset": str(V2_LABEL_TEST),
        "dataset_sha256": dataset_sha256,
        "n": len(records),
        "label_correct": sum(r["predicted"] == r["expected"] for r in records),
        "label_accuracy_pct": round(
            100.0 * sum(r["predicted"] == r["expected"] for r in records) / len(records), 2
        ),
        "in_scope_n": len(in_scope),
        "in_scope_correct": sum(r["predicted"] == r["expected"] for r in in_scope),
        "in_scope_acc_pct": round(
            100.0 * sum(r["predicted"] == r["expected"] for r in in_scope) / len(in_scope), 2
        ),
        "in_scope_false_oos": sum(r["predicted"] == "out_of_scope" for r in in_scope),
        "oos_n": len(oos),
        "oos_tp": tp_oos,
        "oos_recall_pct": round(100.0 * oos_rec, 2),
        "oos_precision_pct": round(100.0 * oos_prec, 2),
        "oos_f1_pct": round(100.0 * oos_f1, 2),
        "bare_duration_oos_recall": f"{bare_caught}/{len(bare_duration_indices)}",
        "bare_duration_oos_recall_pct": round(100.0 * bare_caught / len(bare_duration_indices), 2),
        "low_predicted_high": matrix["low"]["high"],
        "median_ms": round(statistics.median(latencies), 1),
        "p95_ms": round(sorted(latencies)[int(0.95 * (len(latencies) - 1))], 1),
        "est_cost_per_1k_usd": round(est_cost_per_1k, 3),
        "confusion_matrix": {k: dict(v) for k, v in matrix.items()},
    }
    (OUT_DIR / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(metrics, indent=2))


if __name__ == "__main__":
    main()
