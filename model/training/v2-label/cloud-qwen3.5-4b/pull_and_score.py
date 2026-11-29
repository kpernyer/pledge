#!/usr/bin/env python3
"""Pull Distil Cloud SLM artifacts, verify actual LoRA layer coverage from weights + logs,
and evaluate against the predeclared v2-label benchmark gate.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import math
import re
import struct
import subprocess
import sys
import tarfile
from collections import Counter
from datetime import datetime, timezone
from math import comb
from pathlib import Path
from typing import Any

SLM_ID_DEFAULT = "3eaebeec-2d27-485c-8bbc-51898baaa17d"
ALLOWED = ("out_of_scope", "low", "medium", "high")


def run_distil(args: list[str], expect_json: bool = True) -> Any:
    cmd = ["distil", *args]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    if not expect_json:
        return proc.stdout
    stdout = proc.stdout.strip()
    idx = stdout.find("{")
    if idx == -1:
        idx = stdout.find("[")
    if idx == -1:
        raise RuntimeError(f"No JSON found in output of {' '.join(cmd)}:\n{stdout}")
    return json.loads(stdout[idx:])


def mcnemar_two_sided(gains: int, losses: int) -> float:
    n = gains + losses
    if n == 0:
        return 1.0
    k = min(gains, losses)
    tail = sum(comb(n, i) for i in range(k + 1)) / (2**n)
    return min(1.0, 2.0 * tail)


def inspect_model_tar(tar_path: Path, meta_dir: Path) -> dict[str, Any]:
    meta_dir.mkdir(parents=True, exist_ok=True)
    tar_sha256 = hashlib.sha256(tar_path.read_bytes()).hexdigest()
    members_summary: list[dict[str, Any]] = []
    adapter_config: dict[str, Any] | None = None
    safetensors_summary: dict[str, Any] = {}

    with tarfile.open(tar_path, "r:*") as tf:
        for member in tf.getmembers():
            members_summary.append({"name": member.name, "size_bytes": member.size, "isfile": member.isfile()})
            if not member.isfile():
                continue
            base = Path(member.name).name
            if base.endswith((".json", ".yaml", ".yml", ".md", ".txt")) and member.size < 2_000_000:
                extracted = tf.extractfile(member)
                if extracted is not None:
                    data = extracted.read()
                    (meta_dir / base).write_bytes(data)
                    if base == "adapter_config.json":
                        adapter_config = json.loads(data.decode("utf-8"))
            elif base.endswith(".safetensors"):
                extracted = tf.extractfile(member)
                if extracted is not None:
                    header_len_bytes = extracted.read(8)
                    if len(header_len_bytes) == 8:
                        (header_len,) = struct.unpack("<Q", header_len_bytes)
                        header_json = json.loads(extracted.read(header_len).decode("utf-8"))
                        tensor_names = [k for k in header_json.keys() if k != "__metadata__"]
                        total_params = 0
                        layer_indices: set[int] = set()
                        module_suffixes: Counter[str] = Counter()
                        dtypes: Counter[str] = Counter()
                        for name in tensor_names:
                            info = header_json[name]
                            shape = info.get("shape", [])
                            dtypes[info.get("dtype", "unknown")] += 1
                            params = math.prod(shape) if shape else 0
                            total_params += params
                            m = re.search(r"\blayers\.(\d+)\.(.+?)\.lora_[AB]\b", name)
                            if m:
                                layer_indices.add(int(m.group(1)))
                                module_suffixes[m.group(2)] += 1
                            else:
                                module_suffixes[name] += 1
                        sorted_layers = sorted(layer_indices)
                        safetensors_summary[base] = {
                            "tensor_count": len(tensor_names),
                            "total_trainable_params": total_params,
                            "dtypes": dict(dtypes),
                            "adapted_layer_count": len(sorted_layers),
                            "adapted_layer_min": sorted_layers[0] if sorted_layers else None,
                            "adapted_layer_max": sorted_layers[-1] if sorted_layers else None,
                            "adapted_layers": sorted_layers,
                            "module_lora_tensor_counts": dict(sorted(module_suffixes.items())),
                        }

    return {
        "model_tar_path": str(tar_path),
        "model_tar_size_bytes": tar_path.stat().st_size,
        "model_tar_sha256": tar_sha256,
        "members": members_summary,
        "adapter_config": adapter_config,
        "safetensors_header_audit": safetensors_summary,
    }


def extract_log_highlights(raw_logs_obj: Any, log_txt_path: Path) -> list[str]:
    if isinstance(raw_logs_obj, dict):
        text = raw_logs_obj.get("logs") or raw_logs_obj.get("log") or json.dumps(raw_logs_obj, indent=2)
    elif isinstance(raw_logs_obj, list):
        text = "\n".join(str(x) for x in raw_logs_obj)
    else:
        text = str(raw_logs_obj)
    log_txt_path.write_text(text if text.endswith("\n") else text + "\n", encoding="utf-8")

    keywords = re.compile(
        r"(trainable params|all params|lora|peft|target_modules|layers_to_transform|rank|alpha|epoch|eval_loss|train_loss|learning_rate|Qwen3\.5-4B)",
        re.IGNORECASE,
    )
    highlights = []
    for line in text.splitlines():
        clean = line.strip()
        if clean and keywords.search(clean):
            highlights.append(clean[:300])
    return highlights[:80]


def align_and_score_predictions(
    pred_jsonl_path: Path,
    label_test_path: Path,
    json_test_path: Path,
    local_base_pred_path: Path,
    local_lora_pred_path: Path,
) -> dict[str, Any]:
    label_rows = [json.loads(l) for l in label_test_path.read_text(encoding="utf-8").splitlines() if l.strip()]
    json_rows = [json.loads(l) for l in json_test_path.read_text(encoding="utf-8").splitlines() if l.strip()]
    distil_rows = [json.loads(l) for l in pred_jsonl_path.read_text(encoding="utf-8").splitlines() if l.strip()]
    base_rows = [json.loads(l) for l in local_base_pred_path.read_text(encoding="utf-8").splitlines() if l.strip()]
    lora_rows = [json.loads(l) for l in local_lora_pred_path.read_text(encoding="utf-8").splitlines() if l.strip()]

    assert len(label_rows) == len(json_rows) == len(distil_rows) == len(base_rows) == len(lora_rows) == 184, (
        f"Length mismatch: label={len(label_rows)}, distil={len(distil_rows)}"
    )

    bare_duration_indices = {
        idx
        for idx, jr in enumerate(json_rows, 1)
        if json.loads(jr["messages"][2]["content"])["success_likelihood"] == "out_of_scope"
        and any("duration" in rk.lower() for rk in json.loads(jr["messages"][2]["content"])["primary_risks"])
    }
    assert len(bare_duration_indices) == 22

    # Index Distil predictions by user message content (verify uniqueness)
    by_user: dict[str, list[tuple[int, dict[str, Any]]]] = {}
    for d_idx, d_row in enumerate(distil_rows, 1):
        prompt_msgs = d_row["prompt"]
        user_msg = next(m["content"] for m in prompt_msgs if m["role"] == "user")
        by_user.setdefault(user_msg, []).append((d_idx, d_row))

    order_preserved = True
    evaluated: list[dict[str, Any]] = []
    for idx, (l_row, b_rec, lora_rec) in enumerate(zip(label_rows, base_rows, lora_rows), 1):
        user_msg = l_row["messages"][1]["content"]
        expected = l_row["messages"][2]["content"].strip()
        candidates = by_user.get(user_msg, [])
        if not candidates:
            raise RuntimeError(f"Benchmark row {idx} user prompt missing from distil-predictions.jsonl")
        d_idx, d_row = candidates.pop(0)
        if d_idx != idx:
            order_preserved = False

        distil_ref = d_row["completion"]["content"].strip()
        if distil_ref != expected:
            raise RuntimeError(f"Row {idx} reference mismatch: benchmark={expected!r} vs distil={distil_ref!r}")

        raw_pred = d_row["prediction"]["content"]
        trimmed = raw_pred.strip()
        valid_format = trimmed in ALLOWED
        pred = trimmed if valid_format else "invalid"

        base_pred = b_rec["raw"].strip() if b_rec["raw"].strip() in ALLOWED else "invalid"
        lora_pred = lora_rec["raw"].strip() if lora_rec["raw"].strip() in ALLOWED else "invalid"

        evaluated.append(
            {
                "row": idx,
                "distil_row": d_idx,
                "expected": expected,
                "is_bare_duration": idx in bare_duration_indices,
                "cloud_raw": raw_pred,
                "cloud_pred": pred,
                "valid_label_format": valid_format,
                "binary_exact": pred == expected,
                "distil_row_binary": d_row.get("binary"),
                "local_base_pred": base_pred,
                "local_base_correct": base_pred == expected,
                "local_lora_pred": lora_pred,
                "local_lora_correct": lora_pred == expected,
            }
        )

    matrix = {lbl: Counter(r["cloud_pred"] for r in evaluated if r["expected"] == lbl) for lbl in ALLOWED}
    in_scope = [r for r in evaluated if r["expected"] != "out_of_scope"]
    oos = [r for r in evaluated if r["expected"] == "out_of_scope"]
    pred_oos = sum(r["cloud_pred"] == "out_of_scope" for r in evaluated)
    tp_oos = sum(r["cloud_pred"] == "out_of_scope" for r in oos)
    oos_rec = tp_oos / len(oos)
    oos_prec = tp_oos / max(1, pred_oos)
    oos_f1 = (2 * oos_prec * oos_rec / (oos_prec + oos_rec)) if (oos_prec + oos_rec) else 0.0
    bare_caught = sum(r["cloud_pred"] == "out_of_scope" for r in evaluated if r["is_bare_duration"])
    exact_correct = sum(r["binary_exact"] for r in evaluated)
    in_scope_correct = sum(r["binary_exact"] for r in in_scope)
    in_scope_false_oos = sum(r["cloud_pred"] == "out_of_scope" for r in in_scope)
    low_to_high = matrix["low"]["high"]

    gains_vs_base = [r for r in evaluated if r["binary_exact"] and not r["local_base_correct"]]
    losses_vs_base = [r for r in evaluated if not r["binary_exact"] and r["local_base_correct"]]
    changed_vs_base = [r for r in evaluated if r["cloud_pred"] != r["local_base_pred"]]

    gains_vs_local_lora = [r for r in evaluated if r["binary_exact"] and not r["local_lora_correct"]]
    losses_vs_local_lora = [r for r in evaluated if not r["binary_exact"] and r["local_lora_correct"]]

    gate = {
        "beat_138_of_184_overall": exact_correct > 138,
        "catch_some_of_22_bare_durations": bare_caught > 0,
        "preserve_at_least_102_of_123_in_scope": in_scope_correct >= 102,
        "zero_low_to_high_false_optimism": low_to_high == 0,
    }
    gate["all_passed"] = all(gate.values())

    return {
        "evaluated_rows": evaluated,
        "summary": {
            "n": len(evaluated),
            "order_preserved_in_distil_predictions": order_preserved,
            "binary_exact_correct": exact_correct,
            "binary_accuracy_pct": round(100.0 * exact_correct / len(evaluated), 2),
            "distil_row_binary_sum": round(sum(float(r["distil_row_binary"] or 0.0) for r in evaluated), 4),
            "valid_label_format": sum(r["valid_label_format"] for r in evaluated),
            "valid_label_format_pct": round(
                100.0 * sum(r["valid_label_format"] for r in evaluated) / len(evaluated), 2
            ),
            "in_scope_n": len(in_scope),
            "in_scope_correct": in_scope_correct,
            "in_scope_acc_pct": round(100.0 * in_scope_correct / len(in_scope), 2),
            "in_scope_false_oos": in_scope_false_oos,
            "oos_n": len(oos),
            "oos_tp": tp_oos,
            "oos_recall_pct": round(100.0 * oos_rec, 2),
            "oos_precision_pct": round(100.0 * oos_prec, 2),
            "oos_f1_pct": round(100.0 * oos_f1, 2),
            "bare_duration_caught": bare_caught,
            "bare_duration_oos_recall": f"{bare_caught}/22",
            "bare_duration_oos_recall_pct": round(100.0 * bare_caught / 22.0, 2),
            "low_predicted_high": low_to_high,
            "predicted_distribution": dict(Counter(r["cloud_pred"] for r in evaluated)),
            "confusion_matrix": {k: dict(v) for k, v in matrix.items()},
            "paired_vs_local_untrained_base": {
                "base_correct": sum(r["local_base_correct"] for r in evaluated),
                "cloud_correct": exact_correct,
                "net_delta": exact_correct - sum(r["local_base_correct"] for r in evaluated),
                "labels_changed_count": len(changed_vs_base),
                "gains_count": len(gains_vs_base),
                "losses_count": len(losses_vs_base),
                "mcnemar_two_sided_p": round(mcnemar_two_sided(len(gains_vs_base), len(losses_vs_base)), 6),
                "gain_transitions": dict(
                    Counter(f"{r['expected']}: {r['local_base_pred']}->{r['cloud_pred']}" for r in gains_vs_base)
                ),
                "loss_transitions": dict(
                    Counter(f"{r['expected']}: {r['local_base_pred']}->{r['cloud_pred']}" for r in losses_vs_base)
                ),
            },
            "paired_vs_local_4block_lora": {
                "local_lora_correct": sum(r["local_lora_correct"] for r in evaluated),
                "cloud_correct": exact_correct,
                "net_delta": exact_correct - sum(r["local_lora_correct"] for r in evaluated),
                "gains_count": len(gains_vs_local_lora),
                "losses_count": len(losses_vs_local_lora),
                "mcnemar_two_sided_p": round(
                    mcnemar_two_sided(len(gains_vs_local_lora), len(losses_vs_local_lora)), 6
                ),
            },
            "decision_gate": gate,
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--slm-id", default=SLM_ID_DEFAULT)
    args = parser.parse_args()

    here = Path(__file__).resolve().parent
    v2_label_dir = here.parent
    training_dir = v2_label_dir.parent
    out_dir = here / "output"
    out_dir.mkdir(parents=True, exist_ok=True)

    status_obj = run_distil(["slm", "status", "--output", "json", args.slm_id])
    (out_dir / "status.json").write_text(json.dumps(status_obj, indent=2) + "\n", encoding="utf-8")
    status = status_obj.get("status")
    print(f"SLM {args.slm_id} status: {status}", flush=True)

    if status != "JOB_SUCCESS":
        if status == "JOB_FAILURE":
            logs_obj = run_distil(["slm", "logs", "--output", "json", args.slm_id])
            (out_dir / "job-failure-logs.json").write_text(json.dumps(logs_obj, indent=2) + "\n", encoding="utf-8")
            extract_log_highlights(logs_obj, out_dir / "job-failure.log")
            print("Saved failure logs to output/job-failure.log", flush=True)
        sys.exit(2 if status in ("JOB_NOT_STARTED", "JOB_PENDING", "JOB_RUNNING") else 1)

    # 1. Cloud internal metrics (untuned vs tuned Qwen under same cloud eval)
    distil_metrics = run_distil(["slm", "metrics", "--output", "json", args.slm_id])
    (out_dir / "distil-metrics.json").write_text(json.dumps(distil_metrics, indent=2) + "\n", encoding="utf-8")

    # 2. Cloud predictions on the 184 test rows
    pred_path = out_dir / "distil-predictions.jsonl"
    run_distil(["slm", "download-predictions", "--file-name", str(pred_path), args.slm_id], expect_json=False)

    # 3. Job logs (for training args & layer coverage verification)
    logs_obj = run_distil(["slm", "logs", "--output", "json", args.slm_id])
    (out_dir / "job.json").write_text(json.dumps(logs_obj, indent=2) + "\n", encoding="utf-8")
    log_highlights = extract_log_highlights(logs_obj, out_dir / "job.log")

    # 4. Model adapter archive download (< 14:00 Berlin time requirement)
    model_dir = out_dir / "model"
    model_dir.mkdir(parents=True, exist_ok=True)
    run_distil(["slm", "download", "--destination", str(model_dir), args.slm_id], expect_json=False)
    tar_candidates = sorted(model_dir.rglob("*.tar*"))
    if not tar_candidates:
        raise RuntimeError(f"No model.tar found under {model_dir}")
    coverage_audit = inspect_model_tar(tar_candidates[0], out_dir / "adapter-metadata")

    # 5. Score predictions against v2-label benchmark & decision gate
    scored = align_and_score_predictions(
        pred_jsonl_path=pred_path,
        label_test_path=training_dir / "benchmark/v2-label/test.jsonl",
        json_test_path=training_dir / "benchmark/v2/test.jsonl",
        local_base_pred_path=v2_label_dir / "baseline/qwen3.5-4b/predictions.jsonl",
        local_lora_pred_path=v2_label_dir / "eval/qwen3.5-4b-lora/predictions.jsonl",
    )

    row_comp_path = out_dir / "row-comparison.jsonl"
    with row_comp_path.open("w", encoding="utf-8") as fh:
        for r in scored["evaluated_rows"]:
            fh.write(json.dumps(r, ensure_ascii=False) + "\n")

    report = {
        "slm_id": args.slm_id,
        "dataset_id": "a9f4ca60-6470-41c7-a4b7-a58a8689ebd0",
        "pulled_at_utc": datetime.now(timezone.utc).isoformat(),
        "distil_cloud_metrics": distil_metrics,
        "layer_coverage_audit": coverage_audit,
        "log_highlights": log_highlights,
        "benchmark_evaluation": scored["summary"],
    }
    (out_dir / "evaluation-summary.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
