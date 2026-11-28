"""Assemble the reviewed candidate from the cleaned pilot and audited top-up."""
from collections import Counter
from pathlib import Path
import json

review = Path(__file__).resolve().parent
run = review.parent
pilot = run.parent / 'pilot-1-cleaned' / 'test.jsonl'
candidate = run / 'candidate.jsonl'

def read_rows(path):
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]

def answer(row):
    return json.loads(row['messages'][-1]['content'])

base = read_rows(pilot)
new = read_rows(run / 'new.jsonl')
download = read_rows(run / 'download' / 'test.jsonl')
assert [r['messages'][1:] for r in download] == [r['messages'][1:] for r in base + new]
reviews = {r['row']: r for f in sorted(review.glob('labels_batch_*.json')) for r in json.loads(f.read_text())}
assert set(reviews) == set(range(1, 46)) and len(base) == 150
held = {6: 'New team, no buffer, existing draft; high and medium are both defensible.',
        9: 'The input rules out external dependencies but requires approval from two stores.',
        20: 'Two mixed precedents and one day between target and promise; high or medium.',
        26: 'Two missing SLA responses with unknown turnaround; medium or low.',
        38: 'Two mixed precedents and unspecified readiness; high or medium.',
        44: 'Two screenshots outstanding and turnaround unknown; low or medium.'}
replace = {4: 'Avoid assuming when the notes are being assessed.',
           5: 'Protect the 80% allocation actually promised.',
           19: 'A named team and a vendor commitment do not establish acceptance by the team.',
           22: 'Preserve the promise to provide corrected figures.',
           25: 'Avoid overstating the length of both historical slips.',
           31: 'Preserve the promised Friday quote and avoid suggesting unverified prices.',
           33: 'The weekday of assessment is unknown. Avoid asserting that the deadline is impossible.',
           37: 'User confirmed that an unexplained nod calls for clarification. Only acceptance is unclear.',
           41: 'Measure past performance against the promised deadline. Three of four were within it.',
           42: 'The prompt supplies no evidence that directors must sign off.',
           45: 'Ask only for the latest dependable time.'}
output = list(base)
agreement = 0
examples = []
summary = []
for number, row in enumerate(new, 1):
    raw = answer(row)
    blind = reviews[number]['label']
    agreement += raw['success_likelihood'] == blind['success_likelihood']
    summary.append({'row': number, 'generated': raw['success_likelihood'],
                    'blind': blind['success_likelihood'], 'disposition':
                    'held' if number in held else 'corrected' if number in replace else 'retained',
                    'note': held.get(number) or replace.get(number)})
    if number in held:
        continue
    if number in replace:
        row['messages'][-1]['content'] = json.dumps(blind, ensure_ascii=False)
    output.append(row)
    if number in [1,2,3,4,7,11,13,16,17,19,22,25,28,31,34,35,37,40,43,45]:
        examples.append((number, row))
assert len({r['messages'][1]['content'] for r in output}) == len(output)
counts = Counter(answer(r)['success_likelihood'] for r in output)
assert len(output) == 189 and len(examples) == 20
candidate.write_text(''.join(json.dumps(r, ensure_ascii=False) + '\n' for r in output))
(review / 'adjudication.json').write_text(json.dumps(summary, indent=2) + '\n')
parts = ['# Commitment benchmark review', 'These 20 cases are drawn from the reviewed top-up. The case numbers refer to the 45 generated rows.']
for n,r in examples:
    o=answer(r)
    parts.extend([f"## Case {n} · {o['success_likelihood']}", r['messages'][1]['content'],
                  '**Risks**\n\n' + ('\n'.join('- '+v for v in o['primary_risks']) or 'None listed.'),
                  '**Suggested adjustment or question**\n\n' + ('\n'.join('- '+v for v in o['recommended_adjustments']) or 'None.')])
(review / 'sample.md').write_text('\n\n'.join(parts) + '\n')
print('Agreement:',agreement,'of',len(new),'Candidate:',len(output),counts)
