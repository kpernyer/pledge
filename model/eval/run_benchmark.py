#!/usr/bin/env python3
"""Honest multi-backend benchmark runner for Pledge commitment forecasting.

Evaluates any subset of:
  - heuristic  : B0 deterministic keyword/rule baseline
  - local-base : B1 untrained base Qwen3.5-4B zero-shot (LOCAL_BASE_MODEL_URL / NAME)
  - local-ft   : S1 post-trained / distilled Qwen3.5-4B (LOCAL_FT_MODEL_URL / PLEDGE_MODEL_URL)
  - gemini     : B2 Frontier Cloud LLM (GEMINI_API_URL / GEMINI_MODEL)
  - jev        : B3 TypeSafe AI SystemOne decision model (TYPESAFE_API_URL)
  - eevo-sys1  : B4a Eevo SystemOne 4-class choice model (EEVO_API_URL)
  - eevo-cb    : B4b Eevo Consequence-Based direct model (cb-decision-direct)

Reports clear Quality metrics (4-class accuracy, OOS F1, Costly-Mistake over-optimism
rate, strict 3-field JSON schema pass rate, confusion breakdown) alongside Latency
(median & P95 ms) and Estimated Cost ($/1k requests).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import pathlib
import statistics
import sys
import time
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from typing import Any

LABELS = ("high", "medium", "low", "out_of_scope")

# Transparent reference pricing ($ per 1M tokens) when an API does not return `cost_usd`.
# Eevo `cb-decision-direct` returns exact `cost_usd`; local & heuristic are $0.
TOKEN_PRICING_PER_1M: dict[str, tuple[float, float]] = {
    "gemini": (2.50, 15.00),            # Est. frontier Pro / Gemini 4 Neon input/output per 1M tokens
    "gemini-decision-1": (0.10, 0.00),  # Official Gemini Decision 1 rate ($0.10/1M input, 0 output tokens)
    "jev": (0.50, 1.50),                # Est. SystemOne input/output per 1M tokens
    "eevo-sys1": (0.05, 0.00),          # Est. 0-output-token SystemOne rate
}


@dataclass
class Prediction:
    label: str | None
    schema_ok: bool | None  # None for label-only / decision-only models (Jev, Eevo)
    latency_ms: float
    input_tokens: int = 0
    output_tokens: int = 0
    cost_usd: float | None = None
    error: str | None = None
    raw: Any = None


@dataclass
class EvalRow:
    index: int
    system_prompt: str
    user_input: str
    gold_label: str
    gold_json: dict[str, Any]


def load_dotenv(path: pathlib.Path) -> None:
    if not path.exists():
        return
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, val = line.split("=", 1)
        key = key.strip()
        val = val.strip().strip('"').strip("'")
        if key and key not in os.environ:
            os.environ[key] = val


def load_dataset(path: pathlib.Path, limit: int | None) -> list[EvalRow]:
    rows: list[EvalRow] = []
    for idx, line in enumerate(path.read_text(encoding="utf-8").splitlines()):
        if not line.strip():
            continue
        obj = json.loads(line)
        msgs = {m["role"]: m["content"] for m in obj["messages"]}
        gold = json.loads(msgs["assistant"])
        rows.append(
            EvalRow(
                index=idx,
                system_prompt=msgs["system"],
                user_input=msgs["user"],
                gold_label=gold["success_likelihood"],
                gold_json=gold,
            )
        )
    if limit is not None and limit < len(rows):
        # Class-stratified round-robin sampling so every class (high/medium/low/out_of_scope) is represented
        buckets: dict[str, list[EvalRow]] = {lbl: [] for lbl in LABELS}
        for r in rows:
            buckets.setdefault(r.gold_label, []).append(r)
        selected: list[EvalRow] = []
        idx_map = {lbl: 0 for lbl in LABELS}
        while len(selected) < limit:
            progressed = False
            for lbl in LABELS:
                if len(selected) >= limit:
                    break
                b = buckets[lbl]
                if idx_map[lbl] < len(b):
                    selected.append(b[idx_map[lbl]])
                    idx_map[lbl] += 1
                    progressed = True
            if not progressed:
                break
        rows = selected
    return rows


def strip_fences(text: str) -> str:
    s = text.strip()
    for prefix in ("```json", "```JSON", "```"):
        if s.startswith(prefix):
            s = s[len(prefix) :]
            break
    if s.endswith("```"):
        s = s[:-3]
    return s.strip()


def validate_three_field_forecast(raw_text: str) -> tuple[str | None, bool]:
    try:
        obj = json.loads(strip_fences(raw_text))
    except Exception:
        return None, False
    if not isinstance(obj, dict):
        return None, False
    expected_keys = {"success_likelihood", "primary_risks", "recommended_adjustments"}
    if set(obj.keys()) != expected_keys:
        return obj.get("success_likelihood") if obj.get("success_likelihood") in LABELS else None, False
    label = obj["success_likelihood"]
    risks = obj["primary_risks"]
    adjs = obj["recommended_adjustments"]
    if label not in LABELS or not isinstance(risks, list) or not isinstance(adjs, list):
        return None, False
    if len(risks) > 3:
        return label, False
    if any(not isinstance(r, str) or not r.strip() for r in risks):
        return label, False
    if any(not isinstance(a, str) or not a.strip() for a in adjs):
        return label, False
    if label == "out_of_scope" and (len(risks) == 0 or len(adjs) == 0):
        return label, False
    return label, True


def http_post_json(url: str, payload: dict[str, Any], headers: dict[str, str], timeout: int = 60) -> dict[str, Any]:
    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json", **headers},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", errors="replace")[:300]
        raise RuntimeError(f"HTTP {e.code}: {body}") from e


# ---------------------------------------------------------------------------
# Backend Adapters
# ---------------------------------------------------------------------------


def run_heuristic(row: EvalRow) -> Prediction:
    t0 = time.perf_counter()
    lower = row.user_input.lower()
    proposal = lower.split("past commitment")[0].split("track record")[0]
    has_deadline = any(
        k in proposal
        for k in ("by ", "friday", "monday", "tuesday", "wednesday", "thursday", "tomorrow", "today", "eod", "q1", "q2", "q3", "q4", "week", "month", "june", "july", "nov", "dec", "jan", "days")
    )
    if len(proposal.split()) < 8 or not has_deadline:
        label = "out_of_scope"
    else:
        past_slips = any(k in lower for k in ("late", "missed", "rework", "skipped", "quality low", "delayed"))
        vendor_dep = any(k in proposal for k in ("vendor", "external", "depend", "third-party", "infra"))
        shared = any(k in proposal for k in ("shared", "50%", "60%", "zero buffer", "0 weeks"))
        zero_hist = "no prior" in lower or "zero prior" in lower or ("past commitment" not in lower and "track record" not in lower)
        risk_score = int(past_slips) + int(vendor_dep) + int(shared) + int(zero_hist)
        if risk_score >= 2 and (past_slips or shared or vendor_dep):
            label = "low"
        elif risk_score >= 1:
            label = "medium"
        else:
            label = "high"
    ms = (time.perf_counter() - t0) * 1000.0
    return Prediction(label=label, schema_ok=True, latency_ms=ms, cost_usd=0.0)


def run_openai_compat(row: EvalRow, base_url: str, model: str, api_key: str | None, pricing_key: str | None) -> Prediction:
    t0 = time.perf_counter()
    headers: dict[str, str] = {}
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"
    payload = {
        "model": model,
        "temperature": 0.0,
        "messages": [
            {"role": "system", "content": row.system_prompt},
            {"role": "user", "content": row.user_input},
        ],
    }
    try:
        data = http_post_json(f"{base_url.rstrip('/')}/chat/completions", payload, headers, timeout=90)
        ms = (time.perf_counter() - t0) * 1000.0
        content = data["choices"][0]["message"]["content"]
        label, schema_ok = validate_three_field_forecast(content)
        usage = data.get("usage") or {}
        in_tok = int(usage.get("prompt_tokens", 0))
        comp_tok = int(usage.get("completion_tokens", 0))
        tot_tok = int(usage.get("total_tokens", in_tok + comp_tok))
        out_tok = max(comp_tok, tot_tok - in_tok)
        cost = 0.0
        if pricing_key and pricing_key in TOKEN_PRICING_PER_1M:
            in_rate, out_rate = TOKEN_PRICING_PER_1M[pricing_key]
            cost = (in_tok * in_rate + out_tok * out_rate) / 1_000_000.0
        return Prediction(
            label=label,
            schema_ok=schema_ok,
            latency_ms=ms,
            input_tokens=in_tok,
            output_tokens=out_tok,
            cost_usd=cost,
            raw=content,
        )
    except Exception as exc:
        ms = (time.perf_counter() - t0) * 1000.0
        return Prediction(label=None, schema_ok=False, latency_ms=ms, error=str(exc))


def run_jev(row: EvalRow) -> Prediction:
    t0 = time.perf_counter()
    url = os.environ.get("TYPESAFE_API_URL", "https://api.typesafe.ai/v1/systemone")
    key = os.environ.get("TYPESAFE_API_KEY", "")
    payload = {
        "model": "jev-latest",
        "state": {"commitment_input": row.user_input},
        "questions": {
            "is_clear_commitment": {
                "type": "noul",
                "instructions": (
                    "Has an actual work commitment been made? A commitment requires ALL THREE: "
                    "(1) explicit owner acceptance (assigning a task records a request; only the owner accepting creates a commitment; a nod alone or unconfirmed assignment is NOT accepted), "
                    "(2) an observable deliverable, and "
                    "(3) rely-on timing clear enough to count on (explicit target-vs-promise flexibility like 'aiming for Tuesday, guaranteed by Friday' is valid, whereas vague timing like 'sometime next week' or 'roughly end of quarter' is NOT). "
                    "Casual wishes or personal errands are NOT commitments."
                ),
            },
            "will_succeed_as_written": {
                "type": "noul",
                "instructions": (
                    "Scoring the proposal AS WRITTEN (before any adjustments), how likely is the owner to deliver "
                    "the original scope by the original deadline at the agreed quality? "
                    "Overestimating likelihood on risky promises is worse than flagging risks. "
                    "Penalize past slips, hitting dates only by cutting quality/skipping tests, shared staff, zero buffer, "
                    "unverified vendor/external dependencies, fixed immovable deadlines, missing prerequisites, and zero prior history (uncertainty, not automatic confidence)."
                ),
            },
        },
    }
    try:
        data = http_post_json(url, payload, {"Authorization": f"Bearer {key}"}, timeout=45)
        ms = (time.perf_counter() - t0) * 1000.0
        answers = data["answers"]
        p_clear = float(answers["is_clear_commitment"]["noul"])
        p_succ = float(answers["will_succeed_as_written"]["noul"])
        if p_clear < 0.50:
            label = "out_of_scope"
        elif p_succ >= 0.72:
            label = "high"
        elif p_succ >= 0.42:
            label = "medium"
        else:
            label = "low"
        usage = data.get("usage") or {}
        in_tok = int(usage.get("input_tokens", 0))
        out_tok = int(usage.get("output_tokens", 0))
        in_rate, out_rate = TOKEN_PRICING_PER_1M["jev"]
        cost = (in_tok * in_rate + out_tok * out_rate) / 1_000_000.0
        return Prediction(
            label=label,
            schema_ok=None,
            latency_ms=ms,
            input_tokens=in_tok,
            output_tokens=out_tok,
            cost_usd=cost,
            raw={"p_clear": p_clear, "p_succ": p_succ},
        )
    except Exception as exc:
        ms = (time.perf_counter() - t0) * 1000.0
        return Prediction(label=None, schema_ok=None, latency_ms=ms, error=str(exc))


def run_gemini_decision(row: EvalRow) -> Prediction:
    t0 = time.perf_counter()
    key = os.environ.get("GEMINI_API_KEY", "")
    base = os.environ.get("GEMINI_DECISIONS_URL", "https://generativelanguage.googleapis.com/v1beta/decisions")
    sep = "&" if "?" in base else "?"
    url = f"{base}{sep}key={key}"
    payload = {
        "model": "models/gemini-decision-1",
        "input": row.user_input,
        "questions": {
            "success_likelihood": {
                "type": "choice",
                "instructions": (
                    "Evaluate in two steps. Step 1: Has an actual work commitment been made? "
                    "A commitment requires explicit owner acceptance (assigning a task is only a request until the owner accepts; a nod alone is unclear), "
                    "an observable deliverable, and rely-on timing (explicit target-vs-promise flexibility is valid; vague timing like 'roughly end of quarter' is not). "
                    "If any of these three is missing or unclear (or it is a casual wish/personal errand), choose out_of_scope. "
                    "Step 2: If clear, forecast the likelihood of delivering the original scope by the original deadline at agreed quality AS WRITTEN, "
                    "weighing past slips/quality cuts, shared staff, zero buffer, unverified vendor/external dependencies, fixed deadlines, and zero prior history (uncertainty)."
                ),
                "criteria": {
                    "high": "Clear accepted work commitment with strong track record, adequate buffer/resources, and no unverified critical dependencies",
                    "medium": "Clear accepted work commitment with real uncertainty or moderate risks (e.g. zero prior history, tight buffer, minor dependencies)",
                    "low": "Clear accepted work commitment with high risk of slip, rework, or failure (past slips or quality cuts/skipped tests, shared staff, unverified vendor/external dependency, zero buffer, immovable deadline)",
                    "out_of_scope": "Needs clarification: missing explicit owner acceptance (e.g. assigned task not yet accepted), missing observable deliverable, vague/missing rely-on timing, or casual wish/personal errand",
                },
            }
        },
    }
    try:
        data = http_post_json(url, payload, {}, timeout=45)
        ms = (time.perf_counter() - t0) * 1000.0
        ans = data["answers"]["success_likelihood"]
        label = ans["choice"]
        usage = data.get("usage") or {}
        in_tok = int(usage.get("total_input_tokens", usage.get("input_tokens", 0)))
        out_tok = int(usage.get("total_output_tokens", usage.get("output_tokens", 0)))
        in_rate, out_rate = TOKEN_PRICING_PER_1M["gemini-decision-1"]
        cost = (in_tok * in_rate + out_tok * out_rate) / 1_000_000.0
        return Prediction(
            label=label,
            schema_ok=None,
            latency_ms=ms,
            input_tokens=in_tok,
            output_tokens=out_tok,
            cost_usd=cost,
            raw=ans,
        )
    except Exception as exc:
        ms = (time.perf_counter() - t0) * 1000.0
        return Prediction(label=None, schema_ok=None, latency_ms=ms, error=str(exc))


def run_eevo_sys1(row: EvalRow) -> Prediction:
    t0 = time.perf_counter()
    url = os.environ.get("EEVO_API_URL", "https://eevo.io/api/v1/systemone")
    key = os.environ.get("EEVO_API_KEY", "")
    payload = {
        "model": "eevo-1",
        "state": row.user_input,
        "questions": {
            "success_likelihood": {
                "type": "choice",
                "instructions": (
                    "Evaluate in two steps. Step 1: Has an actual work commitment been made? "
                    "A commitment requires explicit owner acceptance (assigning a task is only a request until the owner accepts; a nod alone is unclear), "
                    "an observable deliverable, and rely-on timing (explicit target-vs-promise flexibility is valid; vague timing like 'roughly end of quarter' is not). "
                    "If any of these three is missing or unclear (or it is a casual wish/personal errand), choose out_of_scope. "
                    "Step 2: If clear, forecast the likelihood of delivering the original scope by the original deadline at agreed quality AS WRITTEN, "
                    "weighing past slips/quality cuts, shared staff, zero buffer, unverified vendor/external dependencies, fixed deadlines, and zero prior history (uncertainty)."
                ),
                "criteria": {
                    "high": "Clear accepted work commitment with strong track record, adequate buffer/resources, and no unverified critical dependencies",
                    "medium": "Clear accepted work commitment with real uncertainty or moderate risks (e.g. zero prior history, tight buffer, minor dependencies)",
                    "low": "Clear accepted work commitment with high risk of slip, rework, or failure (past slips or quality cuts/skipped tests, shared staff, unverified vendor/external dependency, zero buffer, immovable deadline)",
                    "out_of_scope": "Needs clarification: missing explicit owner acceptance (e.g. assigned task not yet accepted), missing observable deliverable, vague/missing rely-on timing, or casual wish/personal errand",
                },
            }
        },
    }
    try:
        data = http_post_json(url, payload, {"Authorization": f"Bearer {key}"}, timeout=45)
        ms = (time.perf_counter() - t0) * 1000.0
        ans = data["answers"]["success_likelihood"]
        label = ans["choice"]
        usage = data.get("usage") or {}
        in_tok = int(usage.get("input_tokens", 0))
        out_tok = int(usage.get("output_tokens", 0))
        cost = data.get("cost_usd")
        if cost is None:
            in_rate, out_rate = TOKEN_PRICING_PER_1M["eevo-sys1"]
            cost = (in_tok * in_rate + out_tok * out_rate) / 1_000_000.0
        return Prediction(
            label=label,
            schema_ok=None,
            latency_ms=ms,
            input_tokens=in_tok,
            output_tokens=out_tok,
            cost_usd=float(cost),
            raw=ans,
        )
    except Exception as exc:
        ms = (time.perf_counter() - t0) * 1000.0
        return Prediction(label=None, schema_ok=None, latency_ms=ms, error=str(exc))


def run_eevo_cb(row: EvalRow) -> Prediction:
    t0 = time.perf_counter()
    key = os.environ.get("EEVO_API_KEY", "")
    id_to_label = {
        "A": "high",
        "B": "medium",
        "C": "low",
        "D": "out_of_scope",
    }
    payload = {
        "model": "eevo-1",
        "mode": "direct",
        "context": (
            "Rule: A commitment requires explicit owner acceptance (assigning a task is only a request until the owner accepts), "
            "an observable deliverable, and concrete rely-on timing (explicit target-vs-promise flexibility is valid; vague timing is not). "
            "Score the proposal AS WRITTEN.\n\n" + row.user_input
        ),
        "options": [
            {"id": "A", "description": "HIGH likelihood: Clear accepted commitment with strong track record and healthy buffer; commit as written"},
            {"id": "B", "description": "MEDIUM likelihood: Clear accepted commitment with moderate uncertainty or zero prior history; commit with caution"},
            {"id": "C", "description": "LOW likelihood: Clear accepted commitment with high risk of slip, quality cuts, shared staff, or unverified dependencies; do not commit as written"},
            {"id": "D", "description": "OUT OF SCOPE (Needs clarification): Missing explicit owner acceptance, observable deliverable, or concrete rely-on timing, or not a work commitment"},
        ],
        "stakeholders": [
            {"id": "requester", "description": "The person or customer relying on the promise", "values": "Reliable on-time delivery at agreed quality; no surprise slips or unconfirmed tasks"},
            {"id": "owner", "description": "The person or team making the commitment", "values": "Explicitly accepted, realistic commitments; avoiding over-promising and quality cuts"},
        ],
    }
    try:
        data = http_post_json(
            "https://eevo.io/api/v1/cb-decision-direct",
            payload,
            {"Authorization": f"Bearer {key}"},
            timeout=45,
        )
        ms = (time.perf_counter() - t0) * 1000.0
        agg: dict[str, float] = {lbl: 0.0 for lbl in LABELS}
        results = data.get("results", [])
        for r in results:
            for opt_id, prob in r.get("probabilities", {}).items():
                lbl = id_to_label.get(opt_id)
                if lbl in agg:
                    agg[lbl] += float(prob)
        label = max(agg, key=lambda k: agg[k]) if results else None
        usage = data.get("usage") or {}
        in_tok = int(usage.get("input_tokens", 0))
        out_tok = int(usage.get("output_tokens", 0))
        cost = float(data.get("cost_usd", 0.0))
        return Prediction(
            label=label,
            schema_ok=None,
            latency_ms=ms,
            input_tokens=in_tok,
            output_tokens=out_tok,
            cost_usd=cost,
            raw={"agreement": data.get("agreement"), "agg_probs": agg},
        )
    except Exception as exc:
        ms = (time.perf_counter() - t0) * 1000.0
        return Prediction(label=None, schema_ok=None, latency_ms=ms, error=str(exc))


# ---------------------------------------------------------------------------
# Metrics & Reporting
# ---------------------------------------------------------------------------


def compute_metrics(rows: list[EvalRow], preds: list[Prediction]) -> dict[str, Any]:
    n = len(rows)
    exact = sum(1 for r, p in zip(rows, preds) if p.label == r.gold_label)
    errors = sum(1 for p in preds if p.error is not None)

    # Costly mistake: gold == low, predicted == high
    gold_low = [p for r, p in zip(rows, preds) if r.gold_label == "low"]
    costly = sum(1 for p in gold_low if p.label == "high")
    costly_rate = (costly / len(gold_low) * 100.0) if gold_low else 0.0

    # Accepted (in-scope) band accuracy
    in_scope_pairs = [(r, p) for r, p in zip(rows, preds) if r.gold_label != "out_of_scope"]
    in_scope_ok = sum(1 for r, p in in_scope_pairs if p.label == r.gold_label)
    in_scope_acc = (in_scope_ok / len(in_scope_pairs) * 100.0) if in_scope_pairs else 0.0

    # OOS F1 & Recall
    tp_oos = sum(1 for r, p in zip(rows, preds) if r.gold_label == "out_of_scope" and p.label == "out_of_scope")
    fp_oos = sum(1 for r, p in zip(rows, preds) if r.gold_label != "out_of_scope" and p.label == "out_of_scope")
    fn_oos = sum(1 for r, p in zip(rows, preds) if r.gold_label == "out_of_scope" and p.label != "out_of_scope")
    prec_oos = tp_oos / (tp_oos + fp_oos) if (tp_oos + fp_oos) else 0.0
    rec_oos = tp_oos / (tp_oos + fn_oos) if (tp_oos + fn_oos) else 0.0
    f1_oos = (2 * prec_oos * rec_oos / (prec_oos + rec_oos) * 100.0) if (prec_oos + rec_oos) else 0.0

    # Strict 3-field JSON schema rate (only for JSON-generating models)
    schema_checks = [p.schema_ok for p in preds if p.schema_ok is not None]
    schema_rate = (sum(1 for ok in schema_checks if ok) / len(schema_checks) * 100.0) if schema_checks else None

    latencies = [p.latency_ms for p in preds]
    med_ms = statistics.median(latencies) if latencies else 0.0
    p95_ms = sorted(latencies)[int(0.95 * (len(latencies) - 1))] if latencies else 0.0

    costs = [p.cost_usd for p in preds if p.cost_usd is not None]
    cost_per_1k = (sum(costs) / len(costs) * 1000.0) if costs else None

    # Confusion matrix
    confusion: dict[str, dict[str, int]] = {g: {p: 0 for p in (*LABELS, "error")} for g in LABELS}
    for r, p in zip(rows, preds):
        confusion[r.gold_label][p.label if p.label in LABELS else "error"] += 1

    return {
        "n": n,
        "errors": errors,
        "accuracy_pct": exact / n * 100.0 if n else 0.0,
        "in_scope_acc_pct": in_scope_acc,
        "oos_rec_pct": rec_oos * 100.0,
        "oos_f1_pct": f1_oos,
        "costly_mistake_pct": costly_rate,
        "costly_count": f"{costly}/{len(gold_low)}",
        "schema_pass_pct": schema_rate,
        "median_ms": med_ms,
        "p95_ms": p95_ms,
        "est_cost_per_1k_usd": cost_per_1k,
        "confusion": confusion,
    }


def load_saved_predictions(path: pathlib.Path, rows: list[EvalRow]) -> list[Prediction]:
    by_idx: dict[int, dict[str, Any]] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        obj = json.loads(line)
        by_idx[int(obj["row"]) - 1] = obj
    preds: list[Prediction] = []
    for r in rows:
        obj = by_idx.get(r.index)
        if obj is None:
            preds.append(Prediction(label=None, schema_ok=False, latency_ms=0.0, error="missing row"))
        else:
            preds.append(
                Prediction(
                    label=obj.get("predicted"),
                    schema_ok=bool(obj.get("schema_valid")),
                    latency_ms=0.0,
                    cost_usd=0.0,
                )
            )
    return preds


def eval_backend(name: str, rows: list[EvalRow], workers: int) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    if name == "local-base-saved":
        preds = load_saved_predictions(
            pathlib.Path("model/training/baseline/qwen3.5-4b/predictions.jsonl"), rows
        )
        metrics = compute_metrics(rows, preds)
        metrics["wall_s"] = 0.0
        details = [
            {"index": r.index, "gold": r.gold_label, "pred": p.label, "schema_ok": p.schema_ok, "latency_ms": 0.0, "cost_usd": 0.0, "error": p.error}
            for r, p in zip(rows, preds)
        ]
        return metrics, details

    def call(row: EvalRow) -> Prediction:
        if name == "heuristic":
            return run_heuristic(row)
        if name == "local-base":
            return run_openai_compat(
                row,
                os.environ.get("LOCAL_BASE_MODEL_URL", os.environ.get("PLEDGE_MODEL_URL", "http://127.0.0.1:8080/v1")),
                os.environ.get("LOCAL_BASE_MODEL_NAME", "Qwen/Qwen3.5-4B"),
                os.environ.get("LOCAL_BASE_MODEL_API_KEY", os.environ.get("PLEDGE_MODEL_API_KEY")),
                pricing_key=None,
            )
        if name in ("local-ft", "local"):
            return run_openai_compat(
                row,
                os.environ.get("LOCAL_FT_MODEL_URL", os.environ.get("PLEDGE_MODEL_URL", "http://127.0.0.1:8080/v1")),
                os.environ.get("LOCAL_FT_MODEL_NAME", os.environ.get("PLEDGE_MODEL_NAME", "qwen3.5-4b-commitment")),
                os.environ.get("LOCAL_FT_MODEL_API_KEY", os.environ.get("PLEDGE_MODEL_API_KEY")),
                pricing_key=None,
            )
        if name == "gemini":
            return run_openai_compat(
                row,
                os.environ.get("GEMINI_API_URL", "https://generativelanguage.googleapis.com/v1beta/openai"),
                os.environ.get("GEMINI_MODEL", "gemini-3.1-pro-preview"),
                os.environ.get("GEMINI_API_KEY"),
                pricing_key="gemini",
            )
        if name == "gemini-4-neon":
            return run_openai_compat(
                row,
                os.environ.get("GEMINI_API_URL", "https://generativelanguage.googleapis.com/v1beta/openai"),
                "gemini-4-neon",
                os.environ.get("GEMINI_API_KEY"),
                pricing_key="gemini",
            )
        if name == "gemini-decision-1":
            return run_gemini_decision(row)
        if name == "jev":
            return run_jev(row)
        if name == "eevo-sys1":
            return run_eevo_sys1(row)
        if name == "eevo-cb":
            return run_eevo_cb(row)
        raise ValueError(f"Unknown backend: {name}")

    t_start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
        preds = list(pool.map(call, rows))
    wall_s = time.perf_counter() - t_start

    metrics = compute_metrics(rows, preds)
    metrics["wall_s"] = wall_s
    details = [
        {
            "index": r.index,
            "gold": r.gold_label,
            "pred": p.label,
            "schema_ok": p.schema_ok,
            "latency_ms": round(p.latency_ms, 1),
            "cost_usd": p.cost_usd,
            "error": p.error,
        }
        for r, p in zip(rows, preds)
    ]
    return metrics, details


def main() -> int:
    parser = argparse.ArgumentParser(description="Run Pledge multi-backend benchmark.")
    parser.add_argument(
        "--dataset",
        type=pathlib.Path,
        default=pathlib.Path("model/data/test/test.jsonl"),
        help="Path to frozen test JSONL",
    )
    parser.add_argument(
        "--backends",
        default="heuristic,gemini,jev,eevo-sys1,eevo-cb",
        help="Comma-separated backends: heuristic,local-base,local-ft,gemini,jev,eevo-sys1,eevo-cb",
    )
    parser.add_argument("--limit", type=int, default=15, help="Number of test rows (use 150 for full run)")
    parser.add_argument("--workers", type=int, default=4, help="Concurrent requests per backend")
    parser.add_argument("--out", type=pathlib.Path, default=None, help="Optional JSON output path")
    args = parser.parse_args()

    load_dotenv(pathlib.Path(".env"))
    rows = load_dataset(args.dataset, args.limit)
    backends = [b.strip() for b in args.backends.split(",") if b.strip()]

    dist = {lbl: sum(1 for r in rows if r.gold_label == lbl) for lbl in LABELS}
    print(f"Dataset: {args.dataset} ({len(rows)} rows | gold dist: {dist})\n")

    all_results: dict[str, Any] = {"dataset": str(args.dataset), "n": len(rows), "gold_dist": dist, "backends": {}}

    header = "| Backend | 4-Class Acc | In-Scope Acc | OOS Rec / F1 | Costly (`low->high`) | 3-Field JSON | Median / P95 ms | Est. $/1k | Err |"
    sep = "|---|---:|---:|---:|---:|---:|---:|---:|---:|"
    table_lines = [header, sep]

    for name in backends:
        print(f"Running {name}...", file=sys.stderr, flush=True)
        metrics, details = eval_backend(name, rows, args.workers)
        all_results["backends"][name] = {"metrics": metrics, "rows": details}

        schema_str = f"{metrics['schema_pass_pct']:.0f}%" if metrics["schema_pass_pct"] is not None else "N/A (prob)"
        cost_str = f"${metrics['est_cost_per_1k_usd']:.3f}" if metrics["est_cost_per_1k_usd"] is not None else "TBD"
        lat_str = "saved" if name == "local-base-saved" else f"{metrics['median_ms']:.0f} / {metrics['p95_ms']:.0f} ms"
        table_lines.append(
            f"| **{name}** | {metrics['accuracy_pct']:.1f}% | {metrics['in_scope_acc_pct']:.1f}% | "
            f"{metrics['oos_rec_pct']:.1f}% / {metrics['oos_f1_pct']:.1f}% | "
            f"{metrics['costly_mistake_pct']:.1f}% ({metrics['costly_count']}) | {schema_str} | "
            f"{lat_str} | {cost_str} | {metrics['errors']} |"
        )

    print("\n".join(table_lines))

    out_path = args.out or pathlib.Path(f"model/eval/results/bench-{len(rows)}rows-{int(time.time())}.json")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(all_results, indent=2), encoding="utf-8")
    print(f"\nSaved detailed results + confusion matrices to {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
