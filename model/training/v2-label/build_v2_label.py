#!/usr/bin/env python3
"""Derive fixed-split label-only copies (226 train, 24 valid, 184 test) from repaired v2 datasets."""

from __future__ import annotations

import hashlib
import json
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent
TRAINING_ROOT = ROOT.parent
V2_DIR = TRAINING_ROOT / "v2"
BENCH_V2_LABEL_DIR = TRAINING_ROOT / "benchmark" / "v2-label"
DATASET_DIR = ROOT / "dataset"

ALLOWED = ("out_of_scope", "low", "medium", "high")


def convert_split(src_path: Path, system_prompt: str) -> tuple[list[dict], str]:
    src_rows = [json.loads(l) for l in src_path.read_text(encoding="utf-8").splitlines() if l.strip()]
    out_rows = []
    for r in src_rows:
        user_text = r["messages"][1]["content"]
        gold_obj = json.loads(r["messages"][2]["content"])
        lbl = gold_obj["success_likelihood"]
        assert lbl in ALLOWED, f"Unexpected label: {lbl}"
        out_rows.append(
            {
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_text},
                    {"role": "assistant", "content": lbl},
                ]
            }
        )
    payload = "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in out_rows)
    return out_rows, payload


def main() -> None:
    spec = json.loads((DATASET_DIR / "job_description.json").read_text(encoding="utf-8"))
    system_prompt = spec["task_description"]

    train_rows, train_payload = convert_split(V2_DIR / "dataset/train.jsonl", system_prompt)
    valid_rows, valid_payload = convert_split(V2_DIR / "valid.jsonl", system_prompt)
    test_rows, test_payload = convert_split(TRAINING_ROOT / "benchmark/v2/test.jsonl", system_prompt)

    assert len(train_rows) == 226
    assert len(valid_rows) == 24
    assert len(test_rows) == 184

    DATASET_DIR.mkdir(parents=True, exist_ok=True)
    BENCH_V2_LABEL_DIR.mkdir(parents=True, exist_ok=True)

    (DATASET_DIR / "train.jsonl").write_text(train_payload, encoding="utf-8")
    (DATASET_DIR / "test.jsonl").write_text(test_payload, encoding="utf-8")
    (BENCH_V2_LABEL_DIR / "test.jsonl").write_text(test_payload, encoding="utf-8")
    (ROOT / "valid.jsonl").write_text(valid_payload, encoding="utf-8")

    # Verify 1:1 user-input & label alignment with v2
    v2_test = [json.loads(l) for l in (TRAINING_ROOT / "benchmark/v2/test.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    for a, b in zip(v2_test, test_rows):
        assert a["messages"][1]["content"] == b["messages"][1]["content"]
        assert json.loads(a["messages"][2]["content"])["success_likelihood"] == b["messages"][2]["content"]

    def dist(rows: list[dict]) -> dict[str, int]:
        c = Counter(r["messages"][2]["content"] for r in rows)
        return {k: c[k] for k in ("high", "medium", "low", "out_of_scope")}

    provenance = {
        "schema_version": "v2-label-only",
        "parent_v2_test_sha256": hashlib.sha256((TRAINING_ROOT / "benchmark/v2/test.jsonl").read_bytes()).hexdigest(),
        "parent_v2_train_sha256": hashlib.sha256((V2_DIR / "dataset/train.jsonl").read_bytes()).hexdigest(),
        "parent_v2_valid_sha256": hashlib.sha256((V2_DIR / "valid.jsonl").read_bytes()).hexdigest(),
        "test_v2_label": {
            "rows": len(test_rows),
            "sha256": hashlib.sha256(test_payload.encode("utf-8")).hexdigest(),
            "distribution": dist(test_rows),
        },
        "train_v2_label": {
            "rows": len(train_rows),
            "sha256": hashlib.sha256(train_payload.encode("utf-8")).hexdigest(),
            "distribution": dist(train_rows),
        },
        "valid_v2_label": {
            "rows": len(valid_rows),
            "sha256": hashlib.sha256(valid_payload.encode("utf-8")).hexdigest(),
            "distribution": dist(valid_rows),
        },
    }
    prov_text = json.dumps(provenance, indent=2) + "\n"
    (ROOT / "provenance.json").write_text(prov_text, encoding="utf-8")
    (BENCH_V2_LABEL_DIR / "provenance.json").write_text(prov_text, encoding="utf-8")
    print(prov_text)


if __name__ == "__main__":
    main()
