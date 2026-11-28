"""Unpack teacher-authored matched cases into ordinary three-field forecast rows."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import random
import re

root = Path(__file__).resolve().parent
project = root.parent
parser = argparse.ArgumentParser()
parser.add_argument("source", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--limit", type=int, default=150)
parser.add_argument("--vary-names", action="store_true", help="Vary the overrepresented synthetic first name consistently within each pair.")
args = parser.parse_args()
name_rng = random.Random(708)
names = "Priya Sarah Elena Mira Olivia Hana Mei Nora Naomi Amina Ines Marta Leah Grace Sofia Anika Clara Yuna Maya Rina Eva Tessa Lila Nia".split()
def vary_name(text, name):
    return re.sub(r"\bPriya\b", lambda m: name.lower() if m[0].islower() else name, text, flags=re.I)

def normalized(s):
    return ' '.join(re.findall(r"\w+", s.casefold()))
def messages(path):
    return [json.loads(line)["messages"] for line in path.read_text().splitlines() if line.strip()]
def shingles(s):
    words = normalized(s).split()
    return set(zip(words, words[1:], words[2:], words[3:], words[4:]))
def valid(o, allowed):
    return (isinstance(o, dict) and set(o) == {"success_likelihood", "primary_risks", "recommended_adjustments"}
            and o["success_likelihood"] in allowed and all(isinstance(o[k], list) and
            all(isinstance(x, str) and x.strip() for x in o[k]) for k in ("primary_risks","recommended_adjustments"))
            and len(o["primary_risks"]) <= 3 and (o["success_likelihood"]!="out_of_scope" or
            (bool(o["recommended_adjustments"]) and bool(o["primary_risks"]))))
test = project / 'benchmark/v1/test.jsonl'
assert hashlib.sha256(test.read_bytes()).hexdigest() == "2c7b1fe6df340018cb908e6b6a2f5822292fd3cf341716988b8db102cb294fbc"
test_signatures = [shingles(m[-2]["content"]) for m in messages(test)]
spec = json.loads((project/"draft_job_description.json").read_text())
seen = set()
rows, groups, rejected = [], [], Counter()
for idx, msg in enumerate(messages(args.source),1):
    user = msg[-2]["content"].strip()
    try:
        a = json.loads(msg[-1]["content"])
        if set(a) != {"unconfirmed_reply","unconfirmed_forecast","accepted_reply","accepted_forecast"}:
            raise ValueError("pair shape")
        if not all(isinstance(a[k],str) and a[k].strip() for k in ("unconfirmed_reply","accepted_reply")):
            raise ValueError("reply type")
        if not valid(a["unconfirmed_forecast"], {"out_of_scope"}) or not valid(a["accepted_forecast"], {"low","medium","high"}):
            raise ValueError("forecast shape")
        if normalized(a["accepted_reply"]) == normalized(a["unconfirmed_reply"]):
            raise ValueError("identical replies")
        normalized_user = normalized(user)
        if normalized_user in seen:
            raise ValueError("duplicate shared scenario")
        signature = shingles(user)
        if any(len(signature & t)/max(1,len(signature | t)) > 0.45 for t in test_signatures):
            raise ValueError("near match to frozen test")
    except (ValueError,TypeError,KeyError) as exc:
        rejected[str(exc)] += 1
        continue
    seen.add(normalized_user)
    if len(groups)>=args.limit:
        continue
    if args.vary_names and re.search(r"\bPriya\b", user, re.I):
        encoded = json.dumps(a, ensure_ascii=False)
        existing = set(re.findall(r"\w+", (user + encoded).casefold()))
        available = [n for n in names if n == "Priya" or n.casefold() not in existing]
        alias = name_rng.choice(available)
        user = vary_name(user, alias)
        a = json.loads(vary_name(encoded, alias))
    group={"pair":idx,"shared":user}
    for side in ("unconfirmed","accepted"):
        text = user+"\n\n"+a[side+"_reply"].strip()
        answer = a[side+"_forecast"]
        rows.append({"messages":[{"role":"system","content":spec["task_description"]},{"role":"user","content":text},
                                 {"role":"assistant","content":json.dumps(answer,ensure_ascii=False)}]})
        group[side+"_input"] = text
        group[side+"_forecast"] = answer
    groups.append(group)
if not groups:
    raise SystemExit(f"No usable pairs: {rejected}")
args.output.mkdir(parents=True,exist_ok=True)
random.Random(114).shuffle(rows)
for name,entries in [('train.jsonl',rows),('pairs.jsonl',groups)]:
    (args.output/name).write_text(''.join(json.dumps(v,ensure_ascii=False)+'\n' for v in entries))
print(json.dumps({"retained_pairs":len(groups),"rejected":dict(rejected),"labels":Counter(g['accepted_forecast']['success_likelihood'] for g in groups)}))
