# Scope v2: commitment-feasibility (Commitment-Centric, De-Identified)

## Why v2 Exists
Iteration 1 (`scope.md` + `D5` + `f4a5c76f`) asked a single 4B model call to solve two orthogonal tasks at once:
1. **Conversational speech-act / owner-acceptance policing** (*"Did Named Person X explicitly say yes vs. get listed on a planning card, nod, or react with an emoji?"*), and
2. **Commitment delivery risk forecasting** (*"Will this deliverable hit its deadline at full scope and quality?"*).

Empirical audit of v1 showed three bottlenecks for fine-tuning `Qwen3.5-4B` on small synthetic data:
- **Label & capacity dilution:** 59 of 150 pilot cases were flipped to `out_of_scope` purely over unstated owner acceptance, and 50% of the 300 training rows (`150/300`) were conversational deferral replies (*"Let me check my board"*), leaving only 150 examples to teach risk bands (`39 high`, `51 medium`, `60 low`).
- **High-dimensional non-causal feature noise:** Inputs carried personal names (`146` mentions of `"Priya"`), job titles, Slack/standup headers, raw dollar budgets (`$140K–$480K`), and headcount vanity metrics that do not causally determine delivery risk.
- **Supervision inconsistencies in raw teacher pairs:** 32 of 45 `high` training scenarios included non-empty `recommended_adjustments` (while the benchmark required `[]`), and 16 immovable-deadline scenarios suggested requesting deadline extensions.

In Pledge's architecture (`ADR-005`, `pledge-server`), **who is responsible and whether they confirm** is handled cleanly by the SMS session & ledger boundary (`OwnerName`, `ClarificationRound`). **Dataset v2** narrows the 4B model exclusively to **the commitment itself**.

---

## The Job (v2)
Evaluate **the commitment itself** in two steps (assuming ownership/intent to evaluate is already established by the caller):

1. **Step 1 — Is the commitment itself well-formed?**
   - Return `success_likelihood: "out_of_scope"` (displayed as *"Needs clarification"*) **only** when the commitment lacks:
     - **An observable deliverable / done criteria** (e.g., vague wishes like *"improve morale"*, *"be more data-driven"*, open-ended *"explore someday"*, or personal non-work errands), **or**
     - **A concrete timing condition others can rely on** (e.g., missing deadline, vague timing like *"sometime next week"* or *"end of next quarter, roughly"*, or an unanchored duration like *"Duration: 12 weeks"* with no start date or promised delivery date).
   - Explicit target-vs-promise windows (*"aiming for Tuesday, count on Friday"*) are valid commitments.
   - Do **not** require a person's name, job title, budget, or verbal *"I accept"* quote to evaluate a clear deliverable with a concrete deadline.
   - When `"out_of_scope"`, cite **only** the missing/unclear deliverable or timing in `primary_risks`, and ask **one concise question** that resolves it in `recommended_adjustments`.

2. **Step 2 — How likely is delivery of the original scope by the original deadline at the agreed quality?**
   - Score the commitment **as written** (`"high"`, `"medium"`, or `"low"`) before any suggested adjustment.
   - Overestimating a commitment that slips or cuts quality (`low -> high`) is the costliest mistake.

---

## Reduced 5-Feature Input Schema (Commitment Brief)
All inputs strip persona names, job titles, Slack/standup wrappers, and non-causal dollar budgets, keeping only the **5 causal commitment signals**:
1. **Deliverable & Quality Bar** — Observable output and explicit acceptance/testing criteria (from a 10-minute email/quote to a multi-week migration).
2. **Timing & Deadline Rigidity** — Concrete rely-on deadline (or target + promise window) and whether the cutoff is **flexible** vs. **fixed / immovable** (regulatory, contractual, external event, portal lock).
3. **Scope, Slack & Capacity Contention** — Effort vs. window, explicit schedule buffer (`buffer` vs. `0 buffer`), and focus (`dedicated` vs. `shared / competing operational load`).
4. **Prerequisites & External Dependencies** — Self-contained / inputs ready vs. unconfirmed upstream handoff, third-party vendor, legal/compliance gate, or missing access.
5. **Prior Delivery Track Record (`0–5` outcomes)** — De-identified historical outcomes (`on time`, `late slip`, `hit date only by cutting tests/scope`, or `none / zero prior history` treated as baseline uncertainty).

---

## Locked Output Contract (Unchanged — `pledge-domain::Forecast`)
Exact 3-key JSON object (no `decision` key, no markdown fences):
- `success_likelihood`: `"high"` | `"medium"` | `"low"` | `"out_of_scope"`
- `primary_risks`: `0..=3` short, grounded commitment risk phrases (no persona names; no invented facts)
- `recommended_adjustments`:
  - `[]` (empty list) whenever `success_likelihood` is `"high"`
  - `1..=3` concrete, constraint-respecting adjustments to scope, phased rollout, prerequisites, escalation, buffer, or dedicated capacity when `"medium"` or `"low"` (**never** suggest moving or extending a fixed/immovable deadline)
  - `1` concise clarifying question about the missing deliverable or target date when `"out_of_scope"`
