# Audit Report: Pilot-1 Synthetic Test Set (150 Scored Cases, 1 Excluded)

- **Raw source (preserved untouched):** `synthetic-test/pilot-1/test.jsonl` (151 rows)
- **Cleaned scored copy (3-field forecast schema):** `synthetic-test/pilot-1-cleaned/test.jsonl` (150 rows; raw Row 94 excluded)
- **Per-row tags & diff log (with `raw_row_index` preserved):** `synthetic-test/pilot-1-cleaned/audit.json`

## 1. Proposal-Only Coverage Across the Five Scope Categories (Overlap Allowed)

Tagged strictly against each **current proposal** (excluding historical mentions, document titles, `"no team context"`, and `"External dependencies: none"`):

| Category | Count (of 119 in-scope) | Share | Coverage Verdict |
|---|---:|---:|---|
| 1. Individual commitment | 43 | 36.1% | Covered for multi-week deliverables, **but 0 simple everyday promises** (e.g., sending one email/quote) |
| 2. Team / project commitment | 76 | 63.9% | Well covered |
| 3. Zero prior history | **4** | 3.4% | **Gap** — needs ~15–20 zero-history cases across both individuals and teams |
| 4. Fixed regulatory / external deadline | 31 | 26.1% | Well covered |
| 5. Multi-team / external vendor dependency | 47 | 39.5% | Well covered (active critical-path dependencies only) |
| Out-of-scope / Needs clarification (separate) | 31 (of 150 scored) | 20.7% | Covered |

## 2. Label Distribution (150 Scored Cases)

| `success_likelihood` | Count |
|---|---:|
| `high` | 45 |
| `medium` | 27 |
| `low` | 47 |
| `out_of_scope` (Needs clarification) | 31 |
| **Total scored** | **150** |

## 3. Borderline Cases Resolved

- **Raw Row 14 (`Owner: Daniel Okafor... Draft a memo summarizing options for the office holiday party venue. Deadline: end of next quarter, roughly. Track record: none.`):** Kept in **`out_of_scope` (*Needs clarification*)** because `"end of next quarter, roughly"` is not a timing condition others can rely on. Corrected the reference to flag **only** the unconfirmed deadline (not owner or deliverable, which are clear) and ask the smallest clarifying question (*"What exact date can others count on Daniel to deliver the venue-options memo?"*).
- **Raw Row 94 (`Please remind the facilities team to restock the kitchen supplies by Friday and let everyone know the new coffee machine arrives next week.`):** **Excluded** from the scored benchmark because it combines three distinct actions (reminder request, facilities task, announcement) and would teach the wrong boundary for simple promises like Kenneth's email.

## 4. Reference & Schema Repairs Applied (All 150 Scored Rows Verified)

- **Removed `decision`** from all 150 scored rows and updated the system prompt to the locked 3-field `task_description`.
- **Fixed all 11 fixed-deadline adjustment violations** (`raw rows 40, 48, 54, 61, 80, 99, 105, 125, 131, 134, 145`) so no reference recommends renegotiating, moving, or extending an immovable regulatory/contractual/event deadline.
- **Out-of-scope repairs (30 rows):** Populated missing `primary_risks` on 7 rows and missing `recommended_adjustments` on 14 rows so every OOS reference cites and asks for the missing owner, deliverable, and/or deadline.
- **Risk cap:** Trimmed 11 rows with 4 `primary_risks` down to 3.
- **Empty risky adjustments:** Filled concrete, constraint-respecting adjustments on `raw rows 72` (`medium`, zero-history) and `140` (`low`, fixed-deadline).
- **Deterministic verification:** 150/150 pass valid JSON, exact 3 keys, `≤3` risks, non-empty OOS risks & adjustments, empty adjustments on `high`, non-empty adjustments on `medium`/`low`, and **0 fixed-deadline adjustment violations**.

## 5. Gaps to Fill Before Freezing & Scoring Untrained Qwen

1. **Simple everyday promises (0 rows):** Add everyday individual promises (e.g., Kenneth emailing a revised quote or meeting notes by a deadline), **both with and without history**, plus matched counterfactual pairs (e.g., quote ready vs. awaiting customer response).
2. **Zero prior history (5 rows):** Add zero-history cases for **both individuals and teams** (overlapping with simple everyday promises where natural) so uncertainty handling is reliably measured.
