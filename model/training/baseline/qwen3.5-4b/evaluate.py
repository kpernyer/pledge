"""Score the untrained local Qwen model on a fixed set of commitment forecasts."""
import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path

from mlx_lm import batch_generate, load
from mlx_lm.sample_utils import make_sampler

parser = argparse.ArgumentParser()
parser.add_argument("model")
parser.add_argument("--adapter")
parser.add_argument("--output", type=Path)
args = parser.parse_args()
source = Path(__file__).resolve().parent
if args.adapter and not args.output:
    parser.error("An adapter evaluation requires its own output directory.")
run = args.output or source
if args.adapter and run.resolve() == source:
    parser.error("Use a separate output directory for adapter predictions.")
run.mkdir(parents=True, exist_ok=True)
dataset = source.parents[1] / "benchmark/v1/test.jsonl"
fingerprint = hashlib.sha256(dataset.read_bytes()).hexdigest()
rows = [json.loads(line) for line in dataset.read_text().splitlines()]
model, tokenizer = load(args.model, adapter_path=args.adapter)
predictions = run / "predictions.jsonl"
records = [json.loads(line) for line in predictions.read_text().splitlines()] if predictions.exists() else []
assert all(r["row"] == i and r["dataset_sha256"] == fingerprint for i, r in enumerate(records, 1))
labels = ["out_of_scope", "low", "medium", "high"]
for start in range(len(records), len(rows), 8):
    batch = rows[start:start + 8]
    prompts = []
    for row in batch:
        messages = row["messages"][:-1]
        assert [message["role"] for message in messages] == ["system", "user"]
        prompt = tokenizer.apply_chat_template(messages, tokenize=False, add_generation_prompt=True,
                                                enable_thinking=False)
        prompts.append(tokenizer.encode(prompt, add_special_tokens=False))
    output = batch_generate(model, tokenizer, prompts, max_tokens=384, sampler=make_sampler(temp=0))
    assert len(output.texts) == len(batch)
    with predictions.open("a") as file:
        for offset, (row, raw) in enumerate(zip(batch, output.texts), 1):
            expected = json.loads(row["messages"][-1]["content"])["success_likelihood"]
            try:
                response = json.loads(raw)
            except ValueError:
                response = None
            likelihood = response.get("success_likelihood") if isinstance(response, dict) else None
            valid_label = isinstance(likelihood, str) and likelihood in labels
            valid = valid_label and set(response) == {"success_likelihood", "primary_risks", "recommended_adjustments"}
            if valid:
                fields = (response["primary_risks"], response["recommended_adjustments"])
                valid = all(isinstance(f, list) and all(isinstance(v, str) and v.strip() for v in f) for f in fields) and len(fields[0]) <= 3
            record = dict(row=start + offset, dataset_sha256=fingerprint, expected=expected,
                          predicted=likelihood if valid_label else "invalid", schema_valid=valid, raw=raw)
            file.write(json.dumps(record, ensure_ascii=False) + "\n")
            records.append(record)
    print(f"{len(records)}/{len(rows)}", flush=True)

matrix = {label: Counter(r["predicted"] for r in records if r["expected"] == label) for label in labels}
def group(rs):
    return dict(n=len(rs), correct=sum(r["predicted"] == r["expected"] for r in rs))
metrics = dict(dataset_sha256=fingerprint, **group(records), schema_valid=sum(r["schema_valid"] for r in records),
               low_predicted_high=matrix["low"]["high"], confusion_matrix=matrix,
               pilot=group(records[:150]), top_up=group(records[150:]))
(run / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n")
print(json.dumps(metrics))
