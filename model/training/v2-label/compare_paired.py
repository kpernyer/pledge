"""Recompute matched scores and paired changes from completed prediction files."""

import hashlib
import json
from math import comb
from pathlib import Path

ROOT = Path(__file__).resolve().parent
LABELS = {"low", "medium", "high", "out_of_scope"}
TEST_SHA = "c3f4fc5f0b1891ae9fc7b16bba60762fbe2b13a0375d71d6ad39c75aa55aed27"
ARMS = {
    "Base Qwen": "baseline/qwen3.5-4b",
    "Adapted Qwen": "eval/qwen3.5-4b-lora",
    "Jev": "baseline/jev-matched",
    "Eevo SystemOne": "baseline/eevo-matched",
}


def read(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def load_arm(name, reference):
    folder = ROOT / ARMS[name]
    records = read(folder / "predictions.jsonl")
    by_id = {r["row"]: r for r in records}
    assert len(records) == len(by_id) == len(reference)
    assert all(r["dataset_sha256"] == TEST_SHA for r in records)
    predictions = []
    for idx, expected in enumerate(reference, 1):
        row = by_id[idx]
        assert row["expected"] == expected
        raw = row["predicted"] if "predicted" in row else row["raw"].strip()
        predictions.append(raw if raw in LABELS else "invalid")
    return predictions


def compare(reference, a, b):
    gained = [i for i, (z, x, y) in enumerate(zip(reference, a, b), 1) if x != z and y == z]
    lost = [i for i, (z, x, y) in enumerate(zip(reference, a, b), 1) if x == z and y != z]
    n = len(gained) + len(lost)
    p = min(1., 2 * sum(comb(n, k) for k in range(min(len(gained),len(lost)) + 1)) / 2**n)
    return {"gained": gained, "lost": lost, "two_sided_exact_p": p}


def main():
    test = ROOT.parent / "benchmark/v2-label/test.jsonl"
    assert hashlib.sha256(test.read_bytes()).hexdigest() == TEST_SHA
    rows = read(test)
    reference = [r["messages"][-1]["content"] for r in rows]
    full = read(ROOT.parent / "benchmark/v2/test.jsonl")
    assert len(full) == len(rows) == 184
    bare = set()
    for i, (r, f) in enumerate(zip(rows, full)):
        assert r["messages"][1] == f["messages"][1]
        answer = json.loads(f["messages"][-1]["content"])
        assert answer["success_likelihood"] == reference[i]
        if reference[i] == "out_of_scope" and any("duration" in risk.lower() for risk in answer["primary_risks"]):
            bare.add(i)
    assert len(bare) == 22
    dated_duration = {
        i for i, row in enumerate(rows)
        if reference[i] != "out_of_scope" and "duration:" in row["messages"][1]["content"].lower()
    }
    assert len(dated_duration) == 30
    all_preds = {name: load_arm(name, reference) for name in ARMS}
    grades = {}
    for name, predictions in all_preds.items():
        pairs = list(zip(reference, predictions))
        grades[name] = {
            "exact": sum(g == p for g,p in pairs),
            "in_scope": sum(g == p and g != "out_of_scope" for g,p in pairs),
            "clarifications_caught": sum(g == p == "out_of_scope" for g,p in pairs),
            "false_clarifications": sum(g != p == "out_of_scope" for g,p in pairs),
            "unanchored_durations": sum(predictions[i] == "out_of_scope" for i in bare),
            "dated_duration_false_clarifications": sum(predictions[i] == "out_of_scope" for i in dated_duration),
            "dated_duration_correct_band": sum(predictions[i] == reference[i] for i in dated_duration),
            "low_to_high": pairs.count(("low","high")),
            "invalid": predictions.count("invalid"),
            "correct_by_label": {label: pairs.count((label,label)) for label in sorted(LABELS)},
        }
    manifests = [json.loads((ROOT / ARMS[a] / "run_manifest.json").read_text())
                 for a in ("Base Qwen", "Adapted Qwen")]
    for field in ("model", "decoding", "dataset_sha256", "system_prompts_sha256"):
        assert manifests[0][field] == manifests[1][field]
    assert manifests[0]["adapter"] is None and manifests[1]["adapter"] is not None
    result = {"dataset_sha256": TEST_SHA, "grades": grades, "paired_against_base": {
        name: compare(reference, all_preds["Base Qwen"], preds)
        for name, preds in all_preds.items() if name != "Base Qwen"}}
    out = ROOT / "comparison-results.json"
    out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(grades, indent=2))


if __name__ == "__main__":
    main()
