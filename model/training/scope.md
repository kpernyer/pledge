# Scope: commitment-likelihood

## The Job
- **Definition of a commitment:** An undertaking an owner accepts, with a result and a timing condition clear enough for someone else to rely on. Assigning a task records a request; the owner accepting it creates the commitment. Explicitly agreed flexibility is valid (e.g., *"aiming for Tuesday, you can count on it by Friday"* — Tuesday is the target, Friday is the promise), whereas vague timing like *"sometime next week"* or *"roughly end of quarter"* needs clarification.
- **Two questions the model answers:**
  1. **Has a commitment actually been made?** If owner acceptance, the observable deliverable, or the rely-on timing is unclear, return `success_likelihood: "out_of_scope"` (displayed to users as *"Needs clarification"*), cite **only** what is missing or unclear in `primary_risks`, and ask the smallest question that resolves it in `recommended_adjustments`.
  2. **How likely is the owner to keep it?** Once the promise is clear, forecast `high`, `medium`, or `low` using the proposal and relevant history. A difficult promise can be perfectly clear and still have `low` likelihood.
- **Definition of success:** Delivering the original scope by the original deadline at the agreed quality.
- **Scoring rule:** Score the proposal **as written**, before applying any suggested adjustment. Keep planning judgment (`approve` / `adjust_first` / `decline`) outside the model output — callers can reasonably accept a risky promise.
- **Caller / consumer:** Decision makers or planning tools reviewing a proposed commitment before accepting it.
- **Costly mistake:** Overestimating the likelihood of success on a commitment that fails, slips badly, or compromises quality hurts more than flagging risks on a healthy commitment.

## Input Inventory
Each input is structured plain text combining a new commitment proposal and zero to five past commitment outcomes for the same person or team.
- **Common — Individual commitment with track record:** One person, an observable deliverable (including simple everyday promises like emailing meeting notes or sending a revised quote), a deadline, and 1–5 past individual outcomes (on time, late, forgotten, quality/rework). Budget, headcount, and external dependencies are omitted or `none`.
- **Common — Team or project commitment with track record:** A team deliverable with deadline, duration, budget estimate, schedule buffer, headcount, allocation rate (full-time vs shared), external dependencies, and 1–5 past team outcomes (delivery timing, quality outcome, mid-flight budget/staff/scope adjustments).
- **Rare but important — Commitment with zero prior history:** A new person, new team, or new work type with no past outcomes listed (uncertainty must be reflected conservatively based on scope, buffer, dependencies, and allocation).
- **Rare but important — Fixed regulatory or external deadline:** A commitment where the date cannot move, so only scope, resources, or budget can be adjusted.
- **Rare but important — Multi-team or external vendor dependency:** A commitment whose critical path depends on another team or external vendor.

## Out-of-Scope / Needs Clarification Inputs
- Casual wishes, personal errands outside work, unaccepted requests, or proposals where owner acceptance, the deliverable, or the rely-on timing is unclear (e.g., *"sometime next week"* or *"end of next quarter, roughly"*).
- Expected response: JSON object with `success_likelihood: "out_of_scope"` (shown to users as *"Needs clarification"*), `primary_risks` citing **only** the specific missing or unclear element(s), and `recommended_adjustments` asking the smallest question that resolves it.

## Outputs
- Format: JSON object (`synthgen.output_is_json: true`).
- Exact 3 fields:
  - `success_likelihood`: `"high"` | `"medium"` | `"low"` | `"out_of_scope"`
  - `primary_risks`: list of up to 3 concise risk drivers grounded in the input
  - `recommended_adjustments`: list of concrete, constraint-respecting changes to deadline, buffer, budget, scope, or resources (empty list when `success_likelihood` is `"high"` and no adjustment is needed; for `"out_of_scope"`, ask the smallest question about the unclear acceptance, deliverable, or timing)

## Task Type
- `question-answering` (`synthgen.output_is_json: true`). No tool calls needed.

## Available Data
- Entry C (no existing dataset, no production LLM).
- All test and train rows will be generated synthetically on the platform.
- Production baseline: none.

## Resolved Decisions
1. Schema is locked to 3 forecast fields: `success_likelihood`, `primary_risks`, and `recommended_adjustments`. Planning judgment (`approve` / `adjust_first` / `decline`) is excluded from the model output.
2. Success means delivering the original scope by the original deadline at the agreed quality, scored on the proposal as written before any suggested adjustment.
3. `success_likelihood` uses `"high"`, `"medium"`, `"low"`, or `"out_of_scope"` (for example, when owner acceptance, the deliverable, or the timing others can rely on is unclear).
4. Simple individual promises (such as sending an email by a deadline) are in scope; zero prior history is a valid signal of uncertainty.
5. Past commitment history uses 0–5 recent outcomes per input.

## Proposed commitment and outcome records

The experiment covers a promise by one person as well as a staffed project. “Kenneth will email the meeting notes to the team by November 30” has an owner, an observable deliverable and a deadline. Budget and headcount can be omitted for that case.

| Record | Minimum fields | Add when relevant |
|---|---|---|
| Commitment, captured when made | Commitment ID, owner, date promised, original due date, deliverable and what counts as done | Estimated effort, available time, budget, staffing and allocation, external dependencies, schedule buffer, fixed deadline or quality requirements |
| Outcome, linked by commitment ID | Observation date, status (open, delivered, cancelled or unknown), actual delivery date if delivered, whether the original acceptance criteria were met | Actual cost or effort, rework or defects, dated changes to scope, deadline, budget or staffing and the reason for each |

Preserve the original promise when recording adjustments. Sending the email on December 2 can meet its content requirements and still miss its November 30 deadline. A project can meet its deadline by dropping a required test and still miss its quality commitment.

For a prediction, use only details and prior outcomes known on the decision date. Keep the new commitment's eventual outcome separate for scoring. The pilot uses synthetic judgments. To test predictive value later, compare forecasts with observed outcomes on later commitments, including a baseline such as the on-time, accepted delivery rate for similar past work.
