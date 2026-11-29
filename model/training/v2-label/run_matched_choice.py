"""Give a native choice API the verbatim label definitions used by Qwen."""

import argparse
import concurrent.futures
import hashlib
import json
import os
import time
import urllib.error

from run_jev_v2 import (
    ALLOWED, ROOT, V2_CRITERIA, V2_INSTRUCTIONS, V2_LABEL_TEST, http_post_json, load_dotenv,
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("provider", choices=("jev", "eevo"))
    parser.add_argument("--earlier-eevo-prompt", action="store_true",
                        help="Reproduce the diagnostic Eevo run with the earlier Jev wording")
    args = parser.parse_args()
    if args.earlier_eevo_prompt and args.provider != "eevo":
        parser.error("--earlier-eevo-prompt needs the eevo provider")
    load_dotenv(ROOT.parents[2] / ".env")
    if args.provider == "jev":
        key = os.environ["TYPESAFE_API_KEY"]
        url = os.environ.get("TYPESAFE_API_URL", "https://api.typesafe.ai/v1/systemone")
        model = "jev-latest"
    else:
        key = os.environ["EEVO_API_KEY"]
        url = os.environ.get("EEVO_API_URL", "https://eevo.io/api/v1/systemone")
        model = "eevo-1"

    rows = [json.loads(line)["messages"] for line in V2_LABEL_TEST.read_text().splitlines()]
    digest = hashlib.sha256(V2_LABEL_TEST.read_bytes()).hexdigest()
    prompts = {m[0]["content"] for m in rows}
    assert len(prompts) == 1
    prompt = prompts.pop()
    criteria = dict(line[2:].split(": ", 1) for line in prompt.splitlines() if line.startswith("- "))
    assert set(criteria) == set(ALLOWED)
    # Separate the text into the native API's fields, preserving every instruction.
    instructions = "\n".join(line for line in prompt.splitlines() if not line.startswith("- ")).strip()
    arm = args.provider + "-matched"
    if args.earlier_eevo_prompt:
        instructions, criteria = V2_INSTRUCTIONS, V2_CRITERIA
        arm = "eevo-systemone"
    question = {"type": "choice", "instructions": instructions, "criteria": criteria}
    dest = ROOT / "baseline" / arm / "predictions.jsonl"
    dest.parent.mkdir(exist_ok=True)
    completed = set()
    if dest.exists():
        for line in dest.read_text().splitlines():
            record = json.loads(line)
            assert record["dataset_sha256"] == digest
            completed.add(record["row"])

    def predict(i):
        brief = rows[i-1][1]["content"]
        state = {"commitment_brief": brief} if args.provider == "jev" else brief
        payload = {"model": model, "state": state, "questions": {"label": question}}
        for attempt in range(4):
            try:
                result = http_post_json(url, payload, {"Authorization": f"Bearer {key}"})
                break
            except (TimeoutError, urllib.error.URLError) as err:
                code = getattr(err, "code", None)
                if attempt == 3 or (code is not None and code != 429 and code < 500):
                    raise
                time.sleep(2**attempt)
        answer = result["answers"]["label"]
        return {"row": i, "expected": rows[i-1][-1]["content"], "predicted": answer["choice"],
                "model": result.get("model", model), "dataset_sha256": digest, "raw": answer}

    pending = [i for i in range(1, len(rows)+1) if i not in completed]
    if pending:
        first = predict(pending.pop(0))
        with dest.open("a") as out:
            out.write(json.dumps(first) + "\n")
            out.flush()
            with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
                for result in pool.map(predict, pending):
                    out.write(json.dumps(result) + "\n")
                    out.flush()
    print(f"{len(dest.read_text().splitlines())} {args.provider} responses saved")


if __name__ == "__main__":
    main()
