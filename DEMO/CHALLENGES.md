# Technology Architecture & Lessons Learned

This document describes how Pledge uses each core technology in its stack—**Vonage**, **Distil Labs + MLX + `Qwen3.5-4B`**, **`TursoDB`**, **Google Gemini & Decision Models**, and **Tavily**—covering architectural boundaries, concrete implementation details, and engineering lessons learned during development.

---

## 1. System Overview & Trust Boundaries

| Technology | Subsystem | Role in Pledge | Access to Private `TursoDB` History? |
|---|---|---|---|
| **Vonage** (`Messages v1` + `Verify v2`) | `interaction/pledge-transport`, `server/pledge-server` | Inbound/outbound SMS & WhatsApp transport, webhook JWT + `payload_hash` verification, `message_uuid` idempotency, and 2FA phone ownership verification | Inbound/outbound user messages only |
| **Local `Qwen3.5-4B` + Distil Labs / MLX** | `model/inference`, `model/training`, `model/eval` | Private 3-field commitment feasibility forecasting (`success_likelihood`, `primary_risks`, `recommended_adjustments`) + offline evaluation & SFT pipelines | **Yes (local server only)** |
| **`TursoDB` (`turso` pure Rust)** | `server/pledge-store` | 9-table embedded relational store for organisations, users, multi-threaded sessions, commitments, censored revisions, suggestion feedback, and check-ins | Owns the store locally (`server/data/pledge.db`) |
| **Google `gemini-decision-1` & `Gemini 4` + `Jev`** | `model/inference` (`gemini_decision.rs`, `world.rs`, `jev.rs`) | Optional online sub-second intent/clarity routing (`0` output tokens) and conversational phrasing / web-answer compression | **No** (active message or search query only; disabled in `PLEDGE_OFFLINE=true`) |
| **Tavily (`POST /search`)** | `model/inference` (`world.rs`) | Side-effect-free web grounding for open-world factual questions mid-thread | **No** (sanitized `SearchQuery` only; disabled in `PLEDGE_OFFLINE=true`) |

---

## 2. Deep-Dive & Lessons Learned by Technology

### A. Vonage (`Messages API v1` & `Verify v2`)

**Implementation (`interaction/pledge-transport/src/vonage.rs`, `server/pledge-server/src/service.rs`):**
- **Transport abstraction:** `VonageMessagesClient` implements `Transport` across `VonageChannel::Sms` (`https://api.nexmo.com/v1/messages`) and `VonageChannel::Whatsapp` (`https://messages-sandbox.nexmo.com/v1/messages`), supporting Application Bearer JWT and HTTP Basic over `rustls`.
- **2FA phone ownership gate:** Because CLI and HTTP callers identify users by E.164 `PhoneNumber`, knowing an `ORG-XXXX` code is insufficient to prove phone ownership. `POST /api/v1/orgs/{id}/2fa/start` and `/2fa/verify` (plus SMS `VERIFY <6-digit code>`) trigger challenges via `VonageVerifyV2Client` (`/v2/verify`) with fallback OTP delivery over `VonageMessagesClient`, enforcing a 5-minute `VerificationWindow`, a 3-attempt `OtpAttemptBudget`, constant-time code comparison, and `403 Forbidden` on unverified access.
- **Webhook integrity & idempotency:** `verify_vonage_webhook_jwt` checks HS256 JWT signatures and SHA-256 `payload_hash` digests over the raw body; `processed_messages` deduplicates retries by `message_uuid`; `STOP`/`START` toggles `users.opted_out`.

**Lessons Learned:**
- Webhook retries and sandbox onboarding messages (`"Join <word1> <word2>"`) will corrupt stateful multi-turn sessions unless deduplicated (`message_uuid`) and explicitly parsed (`Command::SandboxJoin` vs. `Command::JoinOrg`) before reaching the draft state machine.
- Supporting WhatsApp Sandbox and carrier SMS behind a single `VonageChannel` enum let us test multi-user team interactions across real phones before switching a single env var to carrier SMS.

---

### B. Local `Qwen3.5-4B`, Distil Labs & Apple Silicon `MLX`

**Implementation (`model/inference/`, `model/training/`, `server/pledge-domain/`):**
- **Locked 3-field schema:** `Forecast` enforces `success_likelihood` (`high | medium | low | out_of_scope`), `primary_risks` (`0..=3`), and `recommended_adjustments` (`#[serde(deny_unknown_fields)]`), stripping `<think>` blocks and running at `SamplingTemperature::DETERMINISTIC` (`0.0`).
- **Distil Labs & MLX experiments:** We built two SHA-256-frozen benchmarks (`189`-row `D5` and `184`-row `v2` / `v2-label`) and ran both local Apple Silicon MLX LoRA (`1/32` and `4/32` blocks with cached prefix activations) and Distil Cloud full-depth `32/32`-block LoRA (`61369a9e` on `D5`; `3eaebeec` on `v2-label`, `r=64`, `84.93M` trainable params).
- **Deterministic domain guardrails:** `AcceptanceEvidence::evaluate` handles verbal acceptance gating upstream of the model, and `Forecast::enforce_fixed_deadline_constraints` removes date-extension suggestions when a proposal specifies a fixed/regulatory/portal cutoff.

**Lessons Learned:**
1. **Verify actual adapter layer coverage from `.safetensors` headers:** Cloud configs that omit explicit layer lists adapted all `32/32` language blocks (`256` LoRA tensors, `84.93M` params), whereas memory-safe local MLX runs adapted `1` or `4` blocks (`3.76M` params). Attributing differences to "cloud vs. local" without inspecting tensor headers is misleading.
2. **Small synthetic datasets easily create lexical shortcuts under full-depth SFT:** On `D5`, Distil Cloud LoRA (`61369a9e`) improved accuracy from `57.7% -> 59.8%` (`81.6%` in-scope). On `v2-label` (`3eaebeec`), however, all `22` training examples containing `Duration:` or `Estimated effort:` were `out_of_scope` (`0` in-scope). Full-depth LoRA memorized `"Duration:" -> out_of_scope`—catching `22/22` bare durations on test while falsely rejecting `22/30` valid dated commitments that also mentioned `Duration:` (`107/184` vs. `138/184` local base).
3. **Prompt clarity and deterministic post-checks solved formatting and fixed-date leaks without weight regressions:** Specifying in one sentence that `recommended_adjustments` is always an array of strings raised Base `Qwen3.5-4B` schema validity on `test-v2` from `158/184` to `184/184` (`111 -> 135` valid+correct), and `enforce_fixed_deadline_constraints` closed all `6/29` remaining fixed-date advice leaks while keeping unadapted `Qwen3.5-4B` intact.

---

### C. Pure-Rust `TursoDB` (`turso`)

**Implementation (`server/pledge-store/src/turso_store.rs`, `server/pledge-domain/src/learning.rs`):**
- Uses pure-Rust `turso` (`0.9`, verified via `just deps` to pull zero C `libsqlite3-sys`) with automatic schema versioning (`schema_meta`) across 9 normalized tables (`organisations`, `users`, `processed_messages`, `sessions`, `session_threads`, `commitments`, `commitment_revisions`, `suggestion_feedback`, `outreach_check_ins`).
- Combines indexed relational columns (`effective_due_date`, `org_id`, `is_closed`, `censoring`, `resolution_kind`, `local_date`) with canonical serde JSON payloads for strict type round-tripping.

**Lessons Learned:**
- Storing only the final `CommitmentRecord` loses the causal sequence needed for learning. Separating `suggestion_feedback` (Job 1: how users respond to offered dates/owners/adjustments) from `commitment_revisions` (Job 2: `SupersededBeforeCommit`, `AbandonedDraft`, `SupersededByRenegotiation`, `Observable`) prevents pre-commit risk steering and post-commit `EXTEND` renegotiations from polluting outcome calibration.
- Note on `turso` Rust API ergonomics: `IntoParams` implements tuples up to 16 columns; wider normalized tables (`commitments` has 21 columns) cleanly bind via `Vec<turso::Value>`.

---

### D. Google Gemini (`gemini-decision-1` & `Gemini 4`) and TypeSafe `Jev` / `Eevo`

**Implementation (`model/inference/src/gemini_decision.rs`, `jev.rs`, `world.rs`):**
- Benchmarked `gemini-4-neon` (`61.4%` overall, `85.1%` in-scope at `8.9s` median), `gemini-3.1-pro-preview` (`56.6%` at `8.1s`), `gemini-decision-1` (`68.3%` overall, `85.3%` OOS recall in `310ms` at `$0.047/1k`), `jev-1.14.0` (`76.2%` overall, `97.1%` OOS recall in `197ms`), and `eevo-1.4` (`70.4–74.1%`, `85.3–96.1%` OOS recall in `~260ms`) on frozen `D5`.
- Wired `GeminiDecisionClient` (`gemini-decision-1`) for fast open-world SMS intent routing, `JevClient` (`--sms-jev`) for optional draft-gap and `WorkSize` detection, and `Gemini 4` in `FallbackChainComposer` / `LiveWorldKnowledgeClient` with automatic fallback to local `Qwen3.5-4B`.

**Lessons Learned:**
- **Zero-output-token decision APIs and generative LLMs have orthogonal strengths:** Decision models run in `200–310ms` with `0` output tokens and high ambiguity recall, making them well-suited as front-door routers/gates rather than standalone forecasters (since SMS still needs grounded risks and concrete adjustments).
- **Prompt decomposition shifts decision-model scores by `>10 pp`:** On `184`-row `v2-label`, `Jev` scored `153/184` (`22/22` bare durations) with a step-by-step two-question structure vs. `132/184` (`2/22` bare durations) when given verbatim 4-class label descriptions (`Eevo`: `150/184` vs. `133/184`). Evaluations must lock and report the exact API field layout alongside model versions.

---

### E. Tavily (`POST /search`)

**Implementation (`model/inference/src/world.rs`, `server/pledge-domain/src/session.rs`):**
- `Command::AskWorld(SearchQuery)` (bounded to `1..=400` chars) and `GeminiDecisionClient` intercept external factual lookups (*"Find information about IKEA"*, *"What is the capital of Botswana?"*) before `handle_proposal_turn` mutates `SessionState`.
- `TavilyClient` fetches curated search snippets and answers, synthesized into `<320` SMS characters while appending a gentle reminder if the user still has an active commitment draft open.

**Lessons Learned:**
- In a stateful SMS agent, any unrouted factual question gets treated as a task refinement and corrupts the active draft. Handling open-world detours side-effect-free—with strict input-length bounds and zero access to internal `TursoDB` state—keeps multi-turn commitment threads clean during real conversations.
