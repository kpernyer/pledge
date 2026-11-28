# Commitment Benchmark v2 (`test-v2`) — Commitment-Centric & De-Identified

- **File:** `model/training/benchmark/v2/test.jsonl` (symlinked at `model/data/test-v2/test.jsonl`)
- **Rows:** `184`
- **SHA-256:** `2d5ec004962b8fa7a032df8b8d8473e83fa9bcae075e55538b1614e29beab58c`
- **Builder:** [`model/training/v2/build_v2_datasets.py`](../../v2/build_v2_datasets.py)
- **Provenance manifest:** [`provenance.json`](provenance.json)

## Class Distribution

| `success_likelihood` | Count | Share | What It Evaluates |
|---|---:|---:|---|
| `high` | 48 | 26.1% | Well-formed commitment with realistic slack, ready prerequisites, and strong/manageable track record (`recommended_adjustments: []`) |
| `medium` | 32 | 17.4% | Well-formed commitment with moderate slack/dependency/zero-history uncertainty |
| `low` | 43 | 23.4% | Well-formed commitment with severe execution bottlenecks (blocking prerequisites past deadline, zero slack + shared load, quality/slip history) |
| `out_of_scope` | 61 | 33.2% | **Commitment-level ambiguity only:** missing/non-observable deliverable (`30`), unanchored duration with no target date (`24`), or vague/missing deadline (`7`) |
| **Total** | **184** | **100%** | **123 in-scope commitments (66.8%) + 61 commitment-ambiguity cases (33.2%)** |

## Provenance from v1 (`pilot-1-cleaned` + `D5`)
1. **Preserves v1 (`benchmark/v1/test.jsonl`) untouched** so ongoing Distil Cloud v1 training & `D5` leaderboard results remain 100% reproducible.
2. **Restores 36 clear planning-card commitments** (`35` from pilot + `D5` row `167` from top-up) that had concrete deliverables, concrete deadlines, and audited `high`/`medium`/`low` labels, which v1 had flipped to `out_of_scope` solely because an owner name was listed without a verbal acceptance quote.
3. **Drops 5 pure conversational speech-act puzzles** (`D5` rows `180–184`: emoji reaction, silent nod, no chat reply, *"see what she can do"*), because speaker confirmation belongs in the SMS dialog state machine rather than the commitment feasibility scorer.
4. **De-identifies & prunes non-causal features:** strips personal names, job titles, chat/meeting headers, and raw `$` budgets, while enforcing `recommended_adjustments: []` on all `high` cases and zero deadline-extension suggestions on fixed/immovable deadlines.
