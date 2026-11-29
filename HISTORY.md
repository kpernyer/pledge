# Engineering History, Decisions & Trade-Offs

This document consolidates the chronological evolution of **Pledge** across November 28–29, 2026: architectural decisions, dataset and post-training iterations, trade-offs we weighed, hypotheses that failed held-out checks, and what those results changed in the system.

For the **current system architecture and usage**, start at [`README.md`](README.md), [`server/README.md`](server/README.md), [`model/README.md`](model/README.md), and [`VAULT/index.md`](VAULT/index.md).

---

## 1. Timeline Summary

| Phase | What Changed | Outcome / What Shifted Next |
|---|---|---|
| **1. Bootstrap & Type Boundaries** (`2026-11-28` afternoon, `ADR-001`–`ADR-004`) | Created the 5-crate Rust 2024 workspace (`pledge-domain`, `pledge-inference`, `pledge-transport`, `pledge-store`, `pledge-server`), locked the 3-field JSON `Forecast` contract (`model/training/scope.md`), banned stringly-typed APIs and anonymous intervals (`AGENTS.md`), and wired a 3-turn SMS clarification loop. | Established deterministic boundaries (`#![forbid(unsafe_code)]`, zero `.unwrap()`, `proptest` suites), Vonage Messages API v1 integration, and an initial JSON ledger. |
| **2. Frozen `D5` Benchmark (`189` rows)** (`2026-11-28` evening) | Evaluated heuristic rules, untrained `Qwen3.5-4B`, `gemini-3.1-pro-preview`, `jev-1.14.0`, and `eevo-1.4` (`SystemOne` + `Consequence`) on the same SHA-256-frozen 189-row `D5` test set (`87` in-scope, `102` `out_of_scope`). | Revealed a sharp split: decision models caught `85–97%` of ambiguous/unaccepted turns in `200–310ms` (`~50%` on risk bands, no text advice), while generative models led on in-scope risk bands (`74.7–85.1%` with 3-field SMS advice) and plateaued near `39–41%` on owner-acceptance gating. |
| **3. Iteration-1 SFT (`300` rows on `D5`)** (`2026-11-28` night) | Trained `Qwen3.5-4B` locally via 1-block MLX LoRA (`107/189` = `56.6%`) and on Distil Cloud via full 32-block LoRA (`61369a9e`, `113/189` = `59.8%`, `81.6%` in-scope) vs. untrained `Qwen3.5-4B` (`109/189` = `57.7%`, `79.3%` in-scope). | Full-depth cloud SFT improved `D5` in-scope accuracy by `+2.3 pp` with `0/30` `low -> high` errors, while introducing `6` JSON formatting failures (`96.8%` vs. `100%` base) and leaving `60/102` `out_of_scope` cases unflagged because one prompt was being asked both to verify verbal acceptance and to score feasibility. |
| **4. Pure-Rust `TursoDB` & Live Multi-Device Verification** (`2026-11-28` late night, `ADR-006`) | Replaced flat file storage with embedded pure-Rust `TursoDB` (`turso`), separated `ModelClient` judgment from `SmsComposer` phrasing, added multi-topic parking (`Session.parked_topics`), `Organisation` + `User` shared team memory, HS256 JWT + SHA-256 `payload_hash` Vonage verification, and `message_uuid` idempotency. | Verified end-to-end across two mobile phones via Vonage + Tailscale Funnel + local `Qwen3.5-4B` + `TursoDB`. |
| **5. Task Split & Repaired `v2` Benchmark (`184` rows)** (`2026-11-28` → `2026-11-29` early morning, `ADR-005`, `ADR-007`) | Moved owner-acceptance verification into deterministic Rust (`AcceptanceEvidence::evaluate` default-closed gate) and narrowed the model task to conditional commitment feasibility on de-identified 5-feature briefs (`226` train, `24` valid, `184` test). | Auditing our own initial `v2` cleaner caught three bugs before training: comma-delimited promise truncation (test rows `121`, `129`, `131`), validation stock-phrase shortcuts (`8/8` trigram overlap), and `33` fixed-deadline contradictions. Repaired all three (`v2.1`) and clarified the array-of-strings prompt (`111/184 -> 135/184` valid+correct on Base `Qwen3.5-4B`, `100%` JSON). |
| **6. `v2-label` Controlled SFT vs. Prompt Sensitivity** (`2026-11-29` morning, `ADR-008`, `ADR-009`) | Isolated 4-way label classification (`184` briefs) to test local 4-block LoRA (`r=16`, `129/184`) and Distil Cloud full 32-block LoRA (`3eaebeec`, `r=64`, `84.93M` params, `$0.06`, `107/184` vs. `133/184` cloud untuned / `138/184` local MLX base), plus paired prompt variants on `Jev` (`153/184` vs. `132/184`) and `Eevo` (`150/184` vs. `133/184`). | Proved why held-out gates matter: `22/22` `Duration:` rows in the 226 training examples were `out_of_scope` (`0` in-scope), so full-depth SFT memorized `Duration: -> out_of_scope`—catching `22/22` bare durations while falsely rejecting `22/30` valid dated projects containing `Duration:`. Closed synthetic expansion (`expand-train-600.yaml`), kept unadapted `Qwen3.5-4B` + deterministic fixed-date guardrails (`Forecast::enforce_fixed_deadline_constraints`), and paired optional `Jev` / `gemini-decision-1` clarity routing on the live SMS path. |
| **7. Security, Open-World Routing & `D5` Expansion** (`2026-11-29` morning, `ADR-010`) | Added Vonage 2FA (`VonageVerifyV2Client` `/v2/verify` + `VonageMessagesOtp`, `OtpCode`, `VerificationWindow`, `OtpAttemptBudget`), side-effect-free `AskWorld` SMS lookup (`gemini-decision-1` + `Tavily` + `Gemini 4` + local Qwen fallback), `PLEDGE_OFFLINE=true`, `ThreadRecency` (`90s` subject anchoring), and benchmarked `gemini-4-neon` (`61.4%`, `85.1%` in-scope) + `gemini-decision-1` (`68.3%`, `85.3%` OOS recall in `310ms`) on all `189` `D5` rows. | Prevented phone spoofing on shared org ledgers, kept external questions from corrupting active commitment drafts, and confirmed the decision-model vs. generative-model split across ten configurations. |
| **8. Sequence-Preserving `TursoDB` v2 & Proactive Org Outreach** (`2026-11-29` morning, `ADR-011`) | Upgraded `TursoStore` to 9 normalized SQL tables (`v2_sequence_and_collaboration`), separated Job-1 suggestion feedback from Job-2 censored/renegotiated commitment trajectories, and added personalised org Morning Briefs (`BRIEF`, `POST /api/v1/orgs/{id}/morning-brief`) and due-soon/overdue reminders (`ON TRACK`, `EXTEND`, `POST /api/v1/orgs/{id}/reminders`). | Eliminated loose text inference during learning: pre-commit steering is marked `SupersededBeforeCommit`, post-commit extensions preserve the immutable original promise (`delivered_as_promised: false`, `delivered_after_renegotiation: true`), and unanswered open items stay `Unanswered` (`74/74` workspace tests green). |

---

## 2. Key Architectural Discussions & Trade-Offs

### 2.1 Server-Side Local 4B Model vs. On-Device Mobile vs. Cloud LLM (`ADR-001`)
- **Discussion:** Could commitment checking run directly on a phone GPU, or simply call a frontier cloud LLM?
- **Trade-off:**
  - *On-device client:* Requires installing an app, cannot hold shared team delivery history, and excludes standard SMS phones.
  - *Cloud LLM only:* High latency (`8.1–8.9s` median on `D5`), recurring API cost (`$3.17–$17.27` per 1k calls), sycophantic defaults, and sends sensitive internal delivery slips and vendor issues outside the organisation's perimeter.
  - *Decision:* Run `Qwen3.5-4B` on a self-hosted server alongside embedded `TursoDB`, exposed over plain SMS/WhatsApp (`Vonage`). Keep optional cloud services (`Gemini`, `Tavily`, `Jev`) strictly isolated from historical `TursoDB` ledger records and disableable via `PLEDGE_OFFLINE=true`.

### 2.2 Messaging-Only Interface vs. Web Dashboard (`ADR-002`)
- **Discussion:** Should Pledge include a web dashboard or Kanban UI for creating and editing commitments?
- **Trade-off:**
  - Web forms make state management trivial (dropdowns enforce dates, tabs isolate threads), whereas a single linear SMS stream makes multi-topic state, elapsed time, and side-questions much harder.
  - However, over-commitment happens in hallways and at the end of calls where nobody opens a project dashboard.
  - *Decision:* Invest engineering effort in SMS conversation state instead of frontend chrome: multi-topic thread parking (`session_threads`), `<90s` vs. `>=90s` recency anchoring (`In regards to "<subject>"`), 10-minute stale-draft etiquette, one-word date overrides (`DraftOffer::apply_date_override`), and proactive Morning Briefs / due-soon check-ins. Provide read-only CLI inspection (`just org-watch`, `just monitor`) for operators.

### 2.3 Strict Domain Types & Excluded `decision` Field (`ADR-003`, `scope.md`)
- **Discussion:** Early prototypes considered a 4-field model output including `"decision": "approve" | "adjust_first" | "decline"`.
- **Trade-off:**
  - Whether a `low`-likelihood commitment is still worth attempting depends on business stakes external to the text (e.g., a contractual penalty vs. an internal draft). Encoding `approve`/`decline` inside the model conflates empirical likelihood estimation with risk appetite.
  - *Decision:* Lock `Forecast` permanently to 3 fields (`success_likelihood`, `primary_risks` `<= 3`, `recommended_adjustments`) and reject unknown fields like `decision` at deserialization (`#[serde(deny_unknown_fields)]`). Encode bounds in Rust types (`PhoneNumber`, `CommitmentWindow`, `HistoryLimit`, `RiskList`, `LookaheadHorizon`) verified by negative and `proptest` suites.

### 2.4 Splitting Acceptance Recognition from Conditional Feasibility (`ADR-005` → `ADR-007`)
- **Discussion:** Why did every zero-shot generative LLM (`Qwen3.5-4B` `39.2%`, `gemini-3.1-pro-preview` `41.2%`, `gemini-4-neon` `41.2%`) miss more than half of the `out_of_scope` rows on `D5`?
- **Finding:** `59` of `102` `D5` clarification cases looked like detailed project plans (`Owner: Ravi ...` or `"Can you send the quote by Friday?"`) where the named person had never said yes—or had nodded without speaking. Generative models defaulted to scoring how hard the work sounded rather than whether anyone had committed to it.
- **Trade-off & Decision:** Moving verbal undertaking checks (`AcceptanceEvidence::evaluate`) and fixed-deadline advice filtering (`Forecast::enforce_fixed_deadline_constraints`) into deterministic, unit-tested Rust code let each component do what it is reliable at:
  1. Rust verifies positive, non-negated undertaking evidence (blocking bare requests, `"has not accepted"`, `"Yes, I received the request"`, and `"I'll try"`).
  2. Optional fast decision models (`jev-1.14.0` / `gemini-decision-1`) classify draft clarity and open-world detours in `200–310ms`.
  3. Local `Qwen3.5-4B` scores conditional delivery risk and proposes grounded adjustments.

### 2.5 Synthetic SFT Shortcuts vs. Real Sequence-Preserving Outcomes (`ADR-008`, `ADR-011`)
- **Discussion:** When Base `Qwen3.5-4B` missed all `22/22` bare duration briefs (`"Estimated effort: 3 weeks"` with no date) on `test-v2`, could Distil Cloud full-depth LoRA (`32/32` blocks, `r=64`, `84.93M` trainable parameters) teach the rule from our 226 reviewed `train-v2` examples, and should we spend credits expanding to `600` synthetic rows?
- **What Happened (`3eaebeec`):**
  - Full-depth cloud LoRA drove training loss to `~1e-5` in 2 epochs (`$0.06`) and jumped from `0/22` to **`22/22`** on catching bare durations.
  - Yet overall accuracy **dropped** (`133/184 -> 107/184` under cloud vLLM; vs. `138/184` local MLX base). Auditing the predictions alongside the 226 training inputs showed why: all `22` training examples containing `Duration:` or `Estimated effort:` were `out_of_scope`, and **zero** in-scope training examples contained `Duration:`. Full-depth SFT learned the cheaper surface rule `"Duration:" -> out_of_scope`, falsely rejecting `22/30` valid dated test commitments that included both an effort estimate and a deadline.
  - Meanwhile, a 1-sentence prompt clarification (`recommended_adjustments` is always an array of strings, even for a single clarifying question) lifted Base `Qwen3.5-4B` usable valid output on `test-v2` from **`111/184` (`60.3%`) to `135/184` (`73.4%`, `184/184` valid JSON)** without touching weights.
- **Decision:**
  - Hold the 600-row synthetic expansion and retain unadapted `Qwen3.5-4B` weights in production (thanks to removable LoRA adapters).
  - Redesign `TursoDB` (`ADR-011`) to collect clean, non-synthetic training signals directly from live usage across **two distinct jobs**:
    - **Job 1 (`suggestion_feedback`):** Did the user accept our suggested owner/date/adjustment, override the date (`DateOverridden`), delegate (`OwnerDelegated`), or dismiss (`DismissedOrCancelled`)?
    - **Job 2 (`commitment_revisions` + `commitments`):** Preserve the full sequence (`DraftEvaluated` → `AcceptedPromise` → `RenegotiatedAfterCommit`) with explicit statistical censoring (`SupersededBeforeCommit`, `AbandonedDraft`, `SupersededByRenegotiation`, `Observable`) so pre-commit steering and post-commit `EXTEND` renegotiations never masquerade as effortless on-time delivery of the original risky draft, and unanswered `Open` items remain strictly unknown.

---

## 3. Dataset & Run Ledger Reference

| Artifact / Run | Split / Scope | Key Result | Location |
|---|---|---|---|
| **`D5` (`benchmark/v1`)** | `189` test rows (`87` in-scope, `102` OOS), SHA-256 `2c7b1fe6...` | 10-model comparison (`B0`–`B4`, `S1`, `S2`) | [`model/eval/EVALUATION.md`](model/eval/EVALUATION.md) |
| **Iteration-1 Cloud LoRA (`61369a9e`)** | `300` train rows → `D5` (`32/32` blocks, `r=64`) | `113/189` (`59.8%` overall, `81.6%` in-scope) vs. `109/189` (`57.7%`) base | [`model/training/iteration-1/run.md`](model/training/iteration-1/run.md) |
| **`v2.1` Repaired Suite** | `226` train, `24` valid, `184` test (`123` in-scope, `61` OOS) | Base `Qwen3.5-4B` clarified prompt: `135/184` (`73.4%`) valid+correct, `100%` JSON | [`model/training/v2/README.md`](model/training/v2/README.md) |
| **`v2-label` Local 4-Block LoRA** | `226` train → `184` test (`4/32` blocks, `r=16`, `3.76M` params) | `129/184` vs. `138/184` base (`0/22` bare durations, middle-band shift) | [`model/training/v2-label/results.md`](model/training/v2-label/results.md) |
| **`v2-label` Cloud 32-Block LoRA (`3eaebeec`)** | `226` train → `184` test (`32/32` blocks, `r=64`, `84.93M` params) | `107/184` vs. `133/184` cloud untuned (`22/22` bare durations, `22/30` dated `Duration:` false OOS) | [`model/training/v2-label/cloud-qwen3.5-4b/results.md`](model/training/v2-label/cloud-qwen3.5-4b/results.md) |
