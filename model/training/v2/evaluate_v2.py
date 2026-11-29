#!/usr/bin/env python3
"""Score Base Qwen3.5-4B or a v2 adapter on the repaired 184-row commitment-centric v2 benchmark.

Guarantees:
  1. Strict run-identity verification (`run_manifest.json`): hashes dataset, system prompts,
     model config/index revision, adapter weights (if any), and decoding settings. Refuses to
     reuse or overwrite an output directory belonging to a different model, adapter, or prompt.
  2. Reports `usable_correct` (both exact label AND valid 3-field JSON schema) alongside raw
     label accuracy, unanchored-duration OOS recall (`0/22` target), and false OOS rate (`0/123`).
  3. Computes automated fixed-date pass rate strictly over schema-valid `medium`/`low` predictions
     whose input actually triggers `has_rigid_cue`, emitting `flagged_fixed_date_rows` for manual review.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path
from typing import Any

RIGID_CUES = (
    "immovable", "cannot move", "can't move", "fixed", "hard launch", "hard cutoff",
    "no extensions", "closes", "cutoff", "regulator", "regulatory", "insurer",
    "state portal", "city portal", "esubmitter", "sponsor portal", "app store feature slot",
    "already booked", "investor day", "black friday", "lease on the old floor ends",
)


def has_rigid_cue(user_text: str) -> bool:
    u_low = user_text.lower()
    return any(c in u_low for c in RIGID_CUES)


def hash_files(paths: list[Path]) -> str:
    h = hashlib.sha256()
    for p in sorted(paths):
        h.update(p.name.encode("utf-8"))
        h.update(b"\0")
        h.update(p.read_bytes())
        h.update(b"\0")
    return h.hexdigest()


def resolve_model_identity(model_arg: str) -> dict[str, str]:
    p = Path(model_arg)
    if p.exists() and p.is_dir():
        meta_files = [
            f
            for name in ("config.json", "model.safetensors.index.json", "tokenizer_config.json", "chat_template.jinja")
            if (f := p / name).exists()
        ]
        return {
            "model_path": str(p.resolve()),
            "model_metadata_sha256": hash_files(meta_files) if meta_files else "unknown",
        }
    return {"model_id": model_arg, "model_metadata_sha256": "remote_or_hf_id"}


def resolve_adapter_identity(adapter_arg: str | None) -> dict[str, str] | None:
    if adapter_arg is None:
        return None
    p = Path(adapter_arg)
    if not p.exists() or not p.is_dir():
        raise SystemExit(f"Adapter directory does not exist: {adapter_arg}")
    files = [f for f in sorted(p.iterdir()) if f.is_file() and f.suffix in (".json", ".safetensors")]
    if not files:
        raise SystemExit(f"No adapter .json/.safetensors files found in: {adapter_arg}")
    return {
        "adapter_path": str(p.resolve()),
        "adapter_sha256": hash_files(files),
    }


def build_run_manifest(
    dataset_path: Path,
    rows: list[dict[str, Any]],
    model_arg: str,
    adapter_arg: str | None,
    decoding: dict[str, Any],
) -> dict[str, Any]:
    dataset_sha256 = hashlib.sha256(dataset_path.read_bytes()).hexdigest()
    prompt_hasher = hashlib.sha256()
    for r in rows:
        prompt_hasher.update(r["messages"][0]["content"].encode("utf-8"))
        prompt_hasher.update(b"\0")
    manifest_core = {
        "dataset_sha256": dataset_sha256,
        "system_prompts_sha256": prompt_hasher.hexdigest(),
        "model": resolve_model_identity(model_arg),
        "adapter": resolve_adapter_identity(adapter_arg),
        "decoding": decoding,
    }
    run_fingerprint = hashlib.sha256(
        json.dumps(manifest_core, sort_keys=True).encode("utf-8")
    ).hexdigest()
    return {
        "run_fingerprint": run_fingerprint,
        "dataset": str(dataset_path.resolve()),
        **manifest_core,
    }


def score_saved_records(
    rows: list[dict[str, Any]],
    records: list[dict[str, Any]],
    manifest: dict[str, Any],
) -> dict[str, Any]:
    from build_v2_datasets import independent_fixed_date_audit

    labels = ["out_of_scope", "low", "medium", "high"]
    assert len(records) == len(rows)

    evaluated: list[dict[str, Any]] = []
    flagged_fixed: list[dict[str, Any]] = []
    rigid_triggered_count = 0
    rigid_passed_count = 0

    bare_duration_total = 0
    bare_duration_caught = 0

    for idx, (row, rec) in enumerate(zip(rows, records), 1):
        user_text = row["messages"][1]["content"]
        gold_obj = json.loads(row["messages"][-1]["content"])
        expected = gold_obj["success_likelihood"]
        is_bare_duration_oos = expected == "out_of_scope" and any(
            "duration" in r.lower() for r in gold_obj["primary_risks"]
        )
        if is_bare_duration_oos:
            bare_duration_total += 1

        raw = rec["raw"]
        cleaned_raw = raw.strip()
        if cleaned_raw.startswith("```"):
            cleaned_raw = cleaned_raw.strip("`")
            if cleaned_raw.lower().startswith("json"):
                cleaned_raw = cleaned_raw[4:].strip()
        try:
            response = json.loads(cleaned_raw)
        except ValueError:
            response = None

        likelihood = response.get("success_likelihood") if isinstance(response, dict) else None
        valid_label = isinstance(likelihood, str) and likelihood in labels
        schema_ok = (
            valid_label
            and isinstance(response, dict)
            and set(response) == {"success_likelihood", "primary_risks", "recommended_adjustments"}
        )
        high_empty_adj_ok = True
        rigid_applicable = False
        fixed_date_ok: bool | None = None

        if schema_ok:
            fields = (response["primary_risks"], response["recommended_adjustments"])
            schema_ok = (
                all(isinstance(f, list) and all(isinstance(v, str) and v.strip() for v in f) for f in fields)
                and len(fields[0]) <= 3
            )
            if schema_ok and likelihood == "out_of_scope":
                schema_ok = bool(fields[0]) and bool(fields[1])
            if schema_ok and likelihood == "high":
                high_empty_adj_ok = len(fields[1]) == 0
            if schema_ok and likelihood in ("medium", "low") and has_rigid_cue(user_text):
                rigid_applicable = True
                rigid_triggered_count += 1
                try:
                    independent_fixed_date_audit(user_text, response)
                    fixed_date_ok = True
                    rigid_passed_count += 1
                except AssertionError:
                    fixed_date_ok = False
                    flagged_fixed.append(
                        {
                            "row": idx,
                            "expected": expected,
                            "predicted": likelihood,
                            "recommended_adjustments": response["recommended_adjustments"],
                        }
                    )

        pred_label = likelihood if valid_label else "invalid"
        if is_bare_duration_oos and pred_label == "out_of_scope":
            bare_duration_caught += 1

        evaluated.append(
            {
                "row": idx,
                "expected": expected,
                "predicted": pred_label,
                "schema_valid": schema_ok,
                "usable_correct": (pred_label == expected) and schema_ok,
                "high_empty_adj_ok": high_empty_adj_ok,
                "rigid_cue_applicable": rigid_applicable,
                "fixed_date_ok": fixed_date_ok,
            }
        )

    matrix = {label: Counter(r["predicted"] for r in evaluated if r["expected"] == label) for label in labels}
    in_scope = [r for r in evaluated if r["expected"] != "out_of_scope"]
    oos = [r for r in evaluated if r["expected"] == "out_of_scope"]
    pred_oos = sum(r["predicted"] == "out_of_scope" for r in evaluated)
    tp_oos = sum(r["predicted"] == "out_of_scope" for r in oos)
    oos_rec = tp_oos / max(1, len(oos))
    oos_prec = tp_oos / max(1, pred_oos)
    oos_f1 = (2 * oos_prec * oos_rec / (oos_prec + oos_rec)) if (oos_prec + oos_rec) else 0.0

    high_valid = [r for r in evaluated if r["predicted"] == "high" and r["schema_valid"]]
    usable_correct = sum(r["usable_correct"] for r in evaluated)
    label_correct = sum(r["predicted"] == r["expected"] for r in evaluated)

    return {
        "run_fingerprint": manifest["run_fingerprint"],
        "dataset": manifest["dataset"],
        "dataset_sha256": manifest["dataset_sha256"],
        "system_prompts_sha256": manifest["system_prompts_sha256"],
        "model": manifest["model"],
        "adapter": manifest["adapter"],
        "decoding": manifest["decoding"],
        "n": len(evaluated),
        "usable_correct": usable_correct,
        "usable_accuracy_pct": round(100.0 * usable_correct / len(evaluated), 2),
        "label_correct": label_correct,
        "label_accuracy_pct": round(100.0 * label_correct / len(evaluated), 2),
        "schema_valid": sum(r["schema_valid"] for r in evaluated),
        "schema_valid_pct": round(100.0 * sum(r["schema_valid"] for r in evaluated) / len(evaluated), 2),
        "in_scope_n": len(in_scope),
        "in_scope_correct": sum(r["predicted"] == r["expected"] for r in in_scope),
        "in_scope_usable_correct": sum(r["usable_correct"] for r in in_scope),
        "in_scope_acc_pct": round(
            100.0 * sum(r["predicted"] == r["expected"] for r in in_scope) / len(in_scope), 2
        ),
        "in_scope_false_oos": sum(r["predicted"] == "out_of_scope" for r in in_scope),
        "oos_n": len(oos),
        "oos_tp": tp_oos,
        "oos_usable_tp": sum(r["usable_correct"] for r in oos),
        "oos_recall_pct": round(100.0 * oos_rec, 2),
        "oos_precision_pct": round(100.0 * oos_prec, 2),
        "oos_f1_pct": round(100.0 * oos_f1, 2),
        "bare_duration_oos_recall": f"{bare_duration_caught}/{bare_duration_total}",
        "bare_duration_oos_recall_pct": round(100.0 * bare_duration_caught / max(1, bare_duration_total), 2),
        "low_predicted_high": matrix["low"]["high"],
        "high_empty_adjustments": f"{sum(r['high_empty_adj_ok'] for r in high_valid)}/{len(high_valid)}",
        "fixed_date_automated_pass": f"{rigid_passed_count}/{rigid_triggered_count}",
        "fixed_date_automated_pass_pct": (
            round(100.0 * rigid_passed_count / rigid_triggered_count, 2)
            if rigid_triggered_count
            else None
        ),
        "flagged_fixed_date_rows": flagged_fixed,
        "confusion_matrix": {k: dict(v) for k, v in matrix.items()},
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("model", help="Local path or HF repo for Qwen3.5-4B")
    parser.add_argument("--adapter", help="Optional LoRA adapter directory")
    parser.add_argument(
        "--dataset",
        type=Path,
        default=Path(__file__).resolve().parents[1] / "benchmark/v2/test.jsonl",
    )
    parser.add_argument(
        "--output",
        type=Path,
        required=True,
        help="Dedicated output directory for this exact (model, adapter, dataset, prompt) run",
    )
    parser.add_argument(
        "--rescore-only",
        action="store_true",
        help="Recompute metrics.json from existing predictions.jsonl after verifying manifest",
    )
    args = parser.parse_args()

    decoding = {"temperature": 0.0, "max_tokens": 384, "enable_thinking": False}
    rows = [json.loads(line) for line in args.dataset.read_text(encoding="utf-8").splitlines() if line.strip()]
    manifest = build_run_manifest(args.dataset, rows, args.model, args.adapter, decoding)

    args.output.mkdir(parents=True, exist_ok=True)
    manifest_path = args.output / "run_manifest.json"
    predictions_path = args.output / "predictions.jsonl"

    if manifest_path.exists():
        existing_manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        if existing_manifest.get("run_fingerprint") != manifest["run_fingerprint"]:
            raise SystemExit(
                f"Refusing to reuse {args.output}: existing run_manifest.json belongs to a different "
                f"(model, adapter, prompt, or dataset) configuration.\n"
                f"  existing: {existing_manifest.get('run_fingerprint')}\n"
                f"  current : {manifest['run_fingerprint']}\n"
                f"Pass a dedicated --output directory for each distinct run."
            )
    elif predictions_path.exists() and not args.rescore_only:
        raise SystemExit(
            f"Refusing to reuse {args.output}: predictions.jsonl exists without a matching run_manifest.json. "
            f"Use a fresh --output directory."
        )

    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    records = (
        [json.loads(line) for line in predictions_path.read_text(encoding="utf-8").splitlines() if line.strip()]
        if predictions_path.exists()
        else []
    )
    if records and not args.rescore_only:
        for i, rec in enumerate(records, 1):
            if rec.get("row") != i or rec.get("run_fingerprint") != manifest["run_fingerprint"]:
                raise SystemExit(
                    f"Existing predictions.jsonl row {i} does not match current run_fingerprint; use a fresh --output."
                )

    if not args.rescore_only and len(records) < len(rows):
        from mlx_lm import batch_generate, load
        from mlx_lm.sample_utils import make_sampler

        model, tokenizer = load(args.model, adapter_path=args.adapter)
        for start in range(len(records), len(rows), 8):
            batch = rows[start : start + 8]
            prompts = []
            for row in batch:
                messages = row["messages"][:-1]
                assert [m["role"] for m in messages] == ["system", "user"]
                prompt = tokenizer.apply_chat_template(
                    messages,
                    tokenize=False,
                    add_generation_prompt=True,
                    enable_thinking=decoding["enable_thinking"],
                )
                prompts.append(tokenizer.encode(prompt, add_special_tokens=False))
            output = batch_generate(
                model,
                tokenizer,
                prompts,
                max_tokens=decoding["max_tokens"],
                sampler=make_sampler(temp=decoding["temperature"]),
            )
            assert len(output.texts) == len(batch)

            with predictions_path.open("a", encoding="utf-8") as fh:
                for offset, (row, raw) in enumerate(zip(batch, output.texts), 1):
                    expected = json.loads(row["messages"][-1]["content"])["success_likelihood"]
                    record = {
                        "row": start + offset,
                        "run_fingerprint": manifest["run_fingerprint"],
                        "dataset_sha256": manifest["dataset_sha256"],
                        "expected": expected,
                        "raw": raw,
                    }
                    fh.write(json.dumps(record, ensure_ascii=False) + "\n")
                    records.append(record)
            print(f"{len(records)}/{len(rows)}", flush=True)

    metrics = score_saved_records(rows, records, manifest)
    (args.output / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(metrics, indent=2))


if __name__ == "__main__":
    main()
