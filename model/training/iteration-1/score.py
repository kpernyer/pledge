"""Compare a Distil prediction export with the frozen benchmark and local baseline."""
import hashlib
import json
from collections import Counter
from pathlib import Path

run = Path(__file__).resolve().parent
project = run.parent
output = run / 'evaluation'
test_file = project / 'benchmark/v1/test.jsonl'
digest = hashlib.sha256(test_file.read_bytes()).hexdigest()
assert digest == '2c7b1fe6df340018cb908e6b6a2f5822292fd3cf341716988b8db102cb294fbc'
def read(path):
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
def question(messages):
    return next(m['content'] for m in reversed(messages) if m['role']=='user').strip()
def content(val):
    if isinstance(val,list):
        return val[-1]['content']
    if isinstance(val,dict):
        return val.get('content',val)
    return val
def forecast(val):
    value=content(val)
    if isinstance(value,str):
        try:
            value=json.loads(value)
        except ValueError:
            return {}
    return value if isinstance(value,dict) else {}

tests = read(test_file)
preds = read(output / 'distil-predictions.jsonl')
base = read(project / 'baseline/qwen3.5-4b/predictions.jsonl')
lookup = {question(p['prompt']):p for p in preds}
assert len(lookup)==len(preds)==len(tests)==len(base)==189
matrix = {k:Counter() for k in ['out_of_scope','low','medium','high']}
rows=[]
for i,(test,b) in enumerate(zip(tests,base),1):
    prompt=question(test['messages'])
    result=lookup[prompt]
    ref=json.loads(test['messages'][-1]['content'])
    expected=ref['success_likelihood']; assert expected==b['expected'] and b['dataset_sha256']==digest
    if 'completion' in result: assert forecast(result['completion'])==ref
    ans=forecast(result['prediction'])
    pred=ans.get('success_likelihood')
    if not isinstance(pred,str) or pred not in matrix: pred='invalid'
    fields=('primary_risks','recommended_adjustments')
    valid=(set(ans)==set(ref) and pred!='invalid' and
           all(isinstance(ans[k],list) and all(isinstance(v,str) and v.strip() for v in ans[k]) for k in fields)
           and len(ans['primary_risks'])<=3)
    clarification_complete=valid and (pred!='out_of_scope' or all(ans[k] for k in fields))
    matrix[expected][pred]+=1
    rows.append({'row':i,'expected':expected,'base':b['predicted'],'tuned':pred,
                 'schema_valid':bool(valid),'contract_valid':bool(clarification_complete)})
def group(data):
    return {'n':len(data),'base_correct':sum(r['base']==r['expected'] for r in data),
            'tuned_correct':sum(r['tuned']==r['expected'] for r in data)}
metrics={'dataset_sha256':digest,**group(rows),'matrix':matrix,'pilot':group(rows[:150]),
         'top_up':group(rows[150:]),'accepted':group([r for r in rows if r['expected']!='out_of_scope']),
         'clarification':group([r for r in rows if r['expected']=='out_of_scope']),
         'schema_valid':sum(r['schema_valid'] for r in rows),'contract_valid':sum(r['contract_valid'] for r in rows),
         'low_to_high':matrix['low']['high']}
(output/'comparison.json').write_text(json.dumps(metrics,indent=2)+'\n')
(output/'row-comparison.jsonl').write_text(''.join(json.dumps(r)+'\n' for r in rows))
print(json.dumps(metrics,indent=2))
