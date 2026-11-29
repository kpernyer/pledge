# Scope v2: commitment-feasibility (Conditional Feasibility on the Commitment Brief)

## Why v2 Exists (and What It Separates)
Iteration 1 (`scope.md` + `D5` + `f4a5c76f`) asked a single 4B model call to handle two distinct responsibilities at once:
1. **Promise / speaker-acceptance recognition** (*"Has the named owner actually agreed, or was this an unanswered request, bare assignment, or silent nod?"*), and
2. **Conditional delivery feasibility forecasting** (*"If accepted as written, how likely is full-scope, agreed-quality delivery by the deadline?"*).

Empirical findings from v1 motivated separating those two layers cleanly:
- **Clarification vs. feasibility split on `D5` (`189` rows):** In v1's second audit pass, `59` pilot cases changed from a risk band to `out_of_scope` (`35` for unstated owner acceptance alone + `24` for unanchored timing), and Base `Qwen3.5-4B` missed all `59` of those reclassified pilot cases (`62` of `102` `D5` clarification cases missed overall, accounting for `62` of Base Qwen's `80` total `D5` errors), while matching `69/87` (`79.3%`) on accepted commitments.
- **Data composition & feature hypothesis:** Half of the v1 training rows (`150/300`) paired scenarios with conversational deferral replies (*"Let me check my board"*), leaving `150` rows (`39 high`, `51 medium`, `60 low`) for feasibility bands. Meanwhile, `77` of `189` `D5` user inputs contained `$` budget amounts versus `0` in v1 training, and `146` raw training pairs named `"Priya"`. Whether removing non-causal persona/budget features improves forecasting accuracy is an empirical **hypothesis** tested on `v2` (and isolated strictly only when comparing full vs. reduced versions of the same briefs under identical feasibility labels).
- **Target hygiene:** Raw teacher pairs in `iteration-1` included `32` `high` scenarios with non-empty `recommended_adjustments` (v1 allowed adjustments on `high` unless none were needed; **v2 introduces an explicit normalization rule that `high` always returns `[]`**) and `33` fixed/cutoff adjustment clauses that suggested moving or extending rigid dates.

In Pledge's server (`pledge-domain::AcceptanceEvidence`, `pledge-server::AppService`), **evidence of owner acceptance is enforced at the server routing boundary**: unconfirmed assignments, unanswered requests (Ravi), and silent nods (Tom) are held in `Clarifying` and never presented or recorded as actual commitments until acceptance is confirmed. **Dataset v2** trains and evaluates the 4B model as a **conditional feasibility assessor on the commitment itself**.

---

## The Job (v2)
Evaluate **the commitment brief itself** in two steps:

1. **Step 1 — Is the commitment brief well-formed enough to assess?**
   - Return `success_likelihood: "out_of_scope"` **only** when the brief lacks:
     - **An observable deliverable / completion criteria** (e.g., open-ended wishes like *"improve morale"*, behavioral aspirations with a date like *"be more disciplined by September 30"*, or personal non-work errands), **or**
     - **A concrete timing condition others can rely on** (e.g., omitted deadline, vague timing like *"sometime next week"* or *"roughly end of quarter"*, or an unanchored duration like *"Duration: 5 weeks"* with no start or target delivery date).
   - Explicit target-vs-promise windows (*"aiming for Tuesday, count on Friday"*) are valid.
   - Do **not** require a person's name, job title, dollar budget, or verbal acceptance quote in the brief.
   - When `"out_of_scope"`, cite **only** the missing/unclear deliverable or timing in `primary_risks`, and ask **one concise question** that resolves it in `recommended_adjustments`.

2. **Step 2 — Conditional on acceptance, how likely is full-scope, agreed-quality delivery by the stated deadline?**
   - Score the brief **as written** (`"high"`, `"medium"`, or `"low"`) before any suggested adjustment.
   - Overestimating a commitment that slips or cuts quality (`low -> high`) is the costliest mistake.

---

## Reduced 5-Feature Input Schema (Commitment Brief)
Inputs strip persona names, job titles, chat/meeting headers, and `$` budget figures (`0` `$` signs across all splits), retaining the **5 causal commitment signals**:
1. **Deliverable & Quality Bar** — Observable output and explicit acceptance/testing criteria.
2. **Timing & Deadline Rigidity** — Concrete rely-on deadline (or target + promise window) and whether the cutoff is **flexible** vs. **fixed / immovable** (regulatory, contractual, portal lock, external event).
3. **Scope, Slack & Capacity Contention** — Effort vs. window, schedule buffer (`buffer` vs. `0 slack`), and focus (`dedicated` vs. `shared / competing load`).
4. **Prerequisites & External Dependencies** — Ready inputs vs. unconfirmed upstream handoff, third-party vendor, legal/compliance gate, or missing access.
5. **Prior Delivery Track Record (`0–5` outcomes)** — De-identified historical outcomes (`on time`, `late slip`, `hit date by cutting tests/scope`, or `none / zero prior history` treated as baseline uncertainty).

---

## Locked Output Contract (`pledge-domain::Forecast`)
Exact 3-key JSON object (no `decision` key, no markdown fences):
- `success_likelihood`: `"high"` | `"medium"` | `"low"` | `"out_of_scope"`
- `primary_risks`: `0..=3` short, grounded commitment risk phrases (no persona names; no invented facts)
- `recommended_adjustments`:
  - `[]` (empty list) whenever `success_likelihood` is `"high"` (**explicit v2 rule**)
  - `1..=3` concrete, constraint-respecting adjustments to scope, phased rollout, prerequisites, escalation, buffer, or dedicated capacity when `"medium"` or `"low"` (**never** suggest moving, extending, or renegotiating a fixed/immovable/portal-cutoff deadline)
  - `1` concise clarifying question about the missing deliverable or target date when `"out_of_scope"`
