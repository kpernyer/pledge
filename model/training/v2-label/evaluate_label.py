#!/usr/bin/env python3
"""Score untrained or fine-tuned label-only models on the 184-row v2-label benchmark.

Enforces the exact same run_manifest.json fingerprint guard as evaluate_v2.py so an adapter
run can never silently reuse a base-model output directory (or vice versa).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from collections import Counter
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "v2"))
from evaluate_v2 import build_run_manifest

ALLOWED = ("out_of_scope", "low", "medium", "high")


def score_label_records(
    label_rows: list[dict[str, Any]],
    json_rows: list[dict[str, Any]],
    records: list[dict[str, Any]],
    manifest: dict[str, Any],
) -> dict[str, Any]:
    assert len(label_rows) == len(json_rows) == len(records)

    bare_duration_indices = {
        idx
        for idx, jr in enumerate(json_rows, 1)
        if json.loads(jr["messages"][2]["content"])["success_likelihood"] == "out_of_scope"
        and any("duration" in rk.lower() for rk in json.loads(jr["messages"][2]["content"])["primary_risks"])
    }

    evaluated = []
    for idx, (row, rec) in enumerate(zip(label_rows, records), 1):
        expected = row["messages"][-1]["content"].strip()
        raw_trimmed = rec["raw"].strip()
        valid_format = raw_trimmed in ALLOWED
        pred = raw_trimmed if valid_format else "invalid"
        evaluated.append(
            {
                "row": idx,
                "expected": expected,
                "predicted": pred,
                "valid_label_format": valid_format,
                "binary_exact": pred == expected,
            }
        )

    matrix = {lbl: Counter(r["predicted"] for r in evaluated if r["expected"] == lbl) for lbl in ALLOWED}
    in_scope = [r for r in evaluated if r["expected"] != "out_of_scope"]
    oos = [r for r in evaluated if r["expected"] == "out_of_scope"]
    pred_oos = sum(r["predicted"] == "out_of_scope" for r in evaluated)
    tp_oos = sum(r["predicted"] == "out_of_scope" for r in oos)
    oos_rec = tp_oos / max(1, len(oos))
    oos_prec = tp_oos / max(1, pred_oos)
    oos_f1 = (2 * oos_prec * oos_rec / (oos_prec + oos_rec)) if (oos_prec + oos_rec) else 0.0
    bare_caught = sum(
        r["predicted"] == "out_of_scope" for r in evaluated if r["row"] in bare_duration_indices
    )
    exact_correct = sum(r["binary_exact"] for r in evaluated)

    return {
        "run_fingerprint": manifest["run_fingerprint"],
        "dataset": manifest["dataset"],
        "dataset_sha256": manifest["dataset_sha256"],
        "system_prompts_sha256": manifest["system_prompts_sha256"],
        "model": manifest["model"],
        "adapter": manifest["adapter"],
        "decoding": manifest["decoding"],
        "n": len(evaluated),
        "binary_exact_correct": exact_correct,
        "binary_accuracy_pct": round(100.0 * exact_correct / len(evaluated), 2),
        "valid_label_format": sum(r["valid_label_format"] for r in evaluated),
        "valid_label_format_pct": round(
            100.0 * sum(r["valid_label_format"] for r in evaluated) / len(evaluated), 2
        ),
        "in_scope_n": len(in_scope),
        "in_scope_correct": sum(r["binary_exact"] for r in in_scope),
        "in_scope_acc_pct": round(
            100.0 * sum(r["binary_exact"] for r in in_scope) / len(in_scope), 2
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
        "confusion_matrix": {k: dict(v) for k, v in matrix.items()},
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("model", help="Local path or HF repo for student model")
    parser.add_argument("--adapter", help="Optional LoRA adapter directory")
    parser.add_argument(
        "--dataset",
        type=Path,
        default=Path(__file__).resolve().parents[1] / "benchmark/v2-label/test.jsonl",
    )
    parser.add_argument(
        "--output",
        type=Path,
        required=True,
        help="Dedicated output directory for this exact (model, adapter, dataset, prompt) run",
    )
    args = parser.parse_args()

    decoding = {"temperature": 0.0, "max_tokens": 16, "enable_thinking": False}
    rows = [json.loads(l) for l in args.dataset.read_text(encoding="utf-8").splitlines() if l.strip()]
    json_ref_path = Path(__file__).resolve().parents[1] / "benchmark/v2/test.jsonl"
    json_rows = [json.loads(l) for l in json_ref_path.read_text(encoding="utf-8").splitlines() if l.strip()]

    manifest = build_run_manifest(args.dataset, rows, args.model, args.adapter, decoding)
    args.output.mkdir(parents=True, exist_ok=True)
    manifest_path = args.output / "run_manifest.json"
    predictions_path = args.output / "predictions.jsonl"

    if manifest_path.exists():
        existing = json.loads(manifest_path.read_text(encoding="utf-8"))
        if existing.get("run_fingerprint") != manifest["run_fingerprint"]:
            raise SystemExit(
                f"Refusing to reuse {args.output}: run_manifest.json belongs to a different configuration."
            )
    elif predictions_path.exists():
        raise SystemExit(f"Refusing to reuse {args.output}: predictions.jsonl lacks run_manifest.json.")

    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    records = (
        [json.loads(l) for l in predictions_path.read_text(encoding="utf-8").splitlines() if l.strip()]
        if predictions_path.exists()
        else []
    )
    for i, rec in enumerate(records, 1):
        if rec.get("row") != i or rec.get("run_fingerprint") != manifest["run_fingerprint"]:
            raise SystemExit(f"Row {i} fingerprint mismatch in {predictions_path}")

    if len(records) < len(rows):
        from mlx_lm import batch_generate, load
        from mlx_lm.sample_utils import make_sampler

        model, tokenizer = load(args.model, adapter_path=args.adapter)
        for start in range(len(records), len(rows), 16):
            batch = rows[start : start + 16]
            prompts = []
            for row in batch:
                messages = row["messages"][:-1]
                prompt = tokenizer.apply_chat_template(
                    messages,
                    tokenize=False,
                    add_generation_prompt=True,
                    enable_thinking=False,
                )
                prompts.append(tokenizer.encode(prompt, add_special_tokens=False))
            output = batch_generate(model, tokenizer, prompts, max_tokens=16, sampler=make_sampler(temp=0.0))
            with predictions_path.open("a", encoding="utf-8") as fh:
                for offset, (row, raw) in enumerate(zip(batch, output.texts), 1):
                    rec = {
                        "row": start + offset,
                        "run_fingerprint": manifest["run_fingerprint"],
                        "dataset_sha256": manifest["dataset_sha256"],
                        "expected": row["messages"][-1]["content"],
                        "raw": raw,
                    }
                    fh.write(json.dumps(rec, ensure_ascii=False) + "\n")
                    records.append(rec)
            print(f"{len(records)}/{len(rows)}", flush=True)

    metrics = score_label_records(rows, json_rows, records, manifest)
    (args.output / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(metrics, indent=2))


if __name__ == "__main__":
    main()
