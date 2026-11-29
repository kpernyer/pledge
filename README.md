# Pledge

> **Self-hosted commitment forecasting, multi-threaded SMS collaboration, and sequence-preserving outcome learning.**

---

## Overview

Most over-commitments happen away from project tools—in a hallway, on a call, or at the end of a meeting (*"Sure, I'll get that to you by Friday"*). Project dashboards are too far away in that moment, people forget recent delivery slips and shared-capacity bottlenecks, and public cloud chat models both default to optimism and require sending internal team history outside your perimeter.

**Pledge** is a self-hosted Rust system that runs over **SMS and WhatsApp** (via Vonage) for a multi-user, single-organisation team:

1. **Multi-threaded conversational intake:** Text a rough task (*"Email the quote to Acme"*). Pledge tracks up to 5 concurrent draft threads per user, infers calendar-aware working dates and teammates from your organisation roster, and lets you confirm or override a date in one word (*"Thursday"*, `1`, `YES`).
2. **Private local 4B feasibility forecast:** Once an accountable owner, deliverable, and deadline are clear, Pledge retrieves the organisation's last **0–5 closed outcomes** from embedded **TursoDB**, queries a locally hosted **`Qwen3.5-4B`** model, enforces deterministic fixed-deadline guardrails, and returns a locked 3-field assessment:
   - `success_likelihood`: `high` | `medium` | `low` | `out_of_scope`
   - `primary_risks`: `0..=3` grounded risk drivers
   - `recommended_adjustments`: concrete scope/capacity adjustments (never moving an immovable cutoff)
3. **Proactive team outreach:** Dispatches daily personalised **Morning Briefs** (`BRIEF` or `POST /api/v1/orgs/{org_id}/morning-brief`) and **Upcoming / Overdue Check-Ins** (`POST /api/v1/orgs/{org_id}/reminders`), letting accountable owners confirm `ON TRACK <ID>`, renegotiate via `EXTEND <ID> <new date>`, or close outcomes (`DONE` / `LATE` / `MISSED`).
4. **Sequence-preserving commitment learning:** Captures structured interaction data directly in normalized `TursoDB` tables—separating **Job 1** (which owner/date/adjustment suggestions make conversations faster) from **Job 2** (which promises actually deliver on scope, time, and quality, with explicit censoring for pre-commit steering and post-commit renegotiation).

---

## Architecture Deep-Dive

```mermaid
flowchart LR
    Phone["Team Phones (SMS / WhatsApp)"] <-->|"interaction/ (Vonage + 2FA)"| Server["server/ (Axum + Domain + TursoDB)"]
    Server <-->|"Private Forecast"| Qwen["Local Qwen3.5-4B (MLX / llama.cpp / vLLM)"]
    Server -.->|"Optional Online Gating & Detours"| Cloud["Jev / Gemini Decision 1 + Tavily + Gemini 4"]
    Server -->|"GET /api/v1/learning-dataset"| Learn["model/ (Benchmarks & Post-Training)"]
```

| Directory | Subsystem | Responsibility |
|---|---|---|
| [`interaction/`](interaction/README.md) | **Transport & 2FA** | `Transport` & `TwoFactorVerifier` traits, Vonage Messages API v1 (`sms` & `whatsapp` sandbox), Vonage Verify v2 / OTP 2FA, HS256 JWT + SHA-256 `payload_hash` webhook verification, `StdoutTransport` |
| [`server/`](server/README.md) | **Domain, Store & Runtime** | Validated newtypes (`pledge-domain`), 9-table pure-Rust `TursoDB` store (`pledge-store`), multi-threaded `AppService`, proactive briefs/reminders, Axum webhooks & CLI (`pledge-server`) |
| [`model/`](model/README.md) | **Inference, Eval & Training** | `ModelClient` / `SmsComposer` / `WorldKnowledgeClient` (`pledge-inference`), frozen `D5` (`189` rows) & `v2` (`184` rows) benchmarks (`model/eval/`), Distil Labs & MLX LoRA pipelines (`model/training/`) |
| [`DEMO/`](DEMO/README.md) | **Walkthrough & Technical Notes** | Live walkthrough (`DEMO/PITCH.md`), messaging-vs-dashboard state architecture (`DEMO/NO_UI_SIDEKICK.md`), technology deep-dives & lessons learned (`DEMO/CHALLENGES.md`) |
| [`VAULT/`](VAULT/index.md) | **Knowledge Base** | Architecture Decision Records (`ADR-001`–`ADR-011`), concept notes, and daily operation logs |
| [`HISTORY.md`](HISTORY.md) | **Engineering History** | Chronological record of iterations, discussions, benchmark trade-offs, and failed hypotheses |
| [`AGENTS.md`](AGENTS.md) | **Engineering Rules** | Rust type-system invariants, `#![forbid(unsafe_code)]`, zero `.unwrap()`, and mandatory positive/negative/`proptest` suites |

### 1. Personal vs. Organisational State in `TursoDB`
`TursoStore` (`server/data/pledge.db`, pure-Rust `turso` crate with zero C `libsqlite3-sys` dependency) separates personal session state from shared organisational commitment state across 9 tables:
- **Identity & Compliance (`organisations`, `users`, `processed_messages`):** E.164 `PhoneNumber` identity, 2FA verification timestamps (`verified_at`), `STOP`/`START` opt-out compliance (`opted_out`), and `message_uuid` webhook deduplication.
- **Personal Multi-Threaded Sessions (`sessions`, `session_threads`):** Each phone maintains an active draft plus up to 5 parked threads (`NEW:`, `BACK TO <topic>`), projected into SQL rows with `ThreadRecency` (`<90s` concise replies vs. `>=90s` `"In regards to \"<subject>\" — ..."` anchoring) and a 10-minute stale-draft guard.
- **Shared Commitment Ledger (`commitments`):** Stores immutable `proposal` and `initial_due_date` alongside `effective_due_date` (indexed for due-soon queries), `responsible_user_id` / `responsible_phone`, `counterparty`, `has_fixed_deadline`, `model_version`, `pre_commit_revisions`, and `renegotiation_count`.
- **Structured Learning & Outreach (`commitment_revisions`, `suggestion_feedback`, `outreach_check_ins`):** Captures every evaluated draft/renegotiation step, discrete user responses to offered dates/owners/adjustments, and daily-deduplicated Morning Brief and reminder check-ins.

### 2. Privacy Boundary & Offline Operation
- **Private ledger isolation:** Historical commitment outcomes in `TursoDB` are sent **only** to the local `ModelClient` (`Qwen3.5-4B`).
- **Side-effect-free external lookups:** Open-world SMS questions (*"Find information about IKEA"*, *"What is the capital of Botswana?"*) are routed via `Command::AskWorld` / `gemini-decision-1` to **Tavily** + **Gemini 4** (with local Qwen fallback) without reading ledger history or mutating active commitment drafts.
- **Full offline mode:** Setting `PLEDGE_OFFLINE=true` (`just sim-offline`) disables all external network clients and runs end-to-end on local `Qwen3.5-4B` + embedded `TursoDB`.

---

## Lessons Learned From the Technology Stack

Detailed numbers and run artifacts live in [`model/eval/EVALUATION.md`](model/eval/EVALUATION.md), [`DEMO/CHALLENGES.md`](DEMO/CHALLENGES.md), and [`HISTORY.md`](HISTORY.md):

1. **Zero-output-token decision models and generative SLMs solve opposite halves of the problem:** Across 10 configurations on the frozen 189-row `D5` benchmark, decision models (`jev-1.14.0` `97.1%` clarity recall in `197ms`, `eevo-1.4` `96.1%` in `258ms`, `gemini-decision-1` `85.3%` in `310ms` at `$0.047/1k`) excelled at fast gating while scoring `48.3–52.9%` on risk bands with no text explanation. Generative models (`gemini-4-neon` `85.1%` in-scope at `8.9s`, Distil-tuned `Qwen3.5-4B` `81.6%` locally, base `Qwen3.5-4B` `79.3%` locally) led on risk bands and 3-field advice while plateauing near `39–41%` zero-shot on verbal acceptance gating. Moving acceptance gating to Rust (`AcceptanceEvidence`) + optional decision-model routing let each layer handle its strongest task.
2. **Prompt specification beat weight updates for schema adherence; deterministic Rust beat both on hard constraints:** Clarifying in one sentence that `recommended_adjustments` is always a JSON string array lifted Base `Qwen3.5-4B` valid+correct outputs on `test-v2` (`184` rows) from `111/184` (`60.3%`) to `135/184` (`73.4%`, `184/184` valid JSON). Remaining fixed-deadline extension leaks (`6/29` applicable cases) were eliminated deterministically by `Forecast::enforce_fixed_deadline_constraints`.
3. **Full-depth SFT on small synthetic sets memorizes unbalanced surface cues:** On `v2-label` (`3eaebeec`, `32/32` blocks at `r=64`, `84.93M` trainable params on Distil Cloud), SFT jumped from `0/22` to `22/22` on catching bare duration estimates—because `22/22` training examples containing `Duration:` were `out_of_scope` (`0` in-scope), causing `22/30` valid dated test projects with `Duration:` to be falsely rejected (`107/184` overall vs. `138/184` local base). Removable LoRA adapters and a frozen held-out gate prevented shipping that regression.
4. **Commitment outcomes are statistically censored by your own product's interventions:** If Pledge warns that Friday is high-risk, the user shifts to Monday pre-commit, and Monday succeeds, labeling Friday "on time" corrupts future forecasts. Similarly, post-commit extensions (`EXTEND`) and unanswered `Open` commitments require explicit trajectory states (`SupersededBeforeCommit`, `SupersededByRenegotiation`, `Unanswered`) rather than flat `DONE`/`LATE` overwrite flags.

---

## Quickstart (`Justfile`)

```bash
just explain        # Print subsystem map and available commands
just build          # Build the 5-crate Rust workspace
just test           # Run cargo fmt --check, clippy (-D warnings), and all 74 tests
just release-check  # Run test + cargo-audit/deny + rustdoc + pure-Rust Turso check + coverage
just sim            # Interactive local SMS simulator (uses PLEDGE_MODEL_BACKEND from .env)
just sim-local      # Interactive SMS simulator against local Qwen3.5-4B (127.0.0.1:8080)
just sim-offline    # Strictly offline SMS simulator (PLEDGE_OFFLINE=true, zero cloud calls)
just serve          # Start the Axum server (Vonage webhooks, 2FA, briefs, reminders, dataset API)
just org-brief ID   # Dispatch personalised Morning Briefs to all verified members of ORG-ID
just org-remind ID  # Dispatch due-soon / overdue check-in reminders for ORG-ID
just export-traces  # Export closed outcomes as JSONL learning traces
just bench 189      # Run the frozen 189-row D5 benchmark across configured backends
```

### Example Multi-Turn SMS Flow

```text
# 1. Incomplete hallway message — offers self-ownership, next business day, or org teammate
SMS> Email the external vendor quote to Acme
[Pledge]
Can I put you down to do this by Mon Nov 30? Say yes or change the date. Or name someone else, like Sara.

# 2. One-word date override — keeps self-ownership, forecasts risk, offers numbered adjustment
SMS> tomorrow
[Pledge]
Looks doable, with some risk: Critical path depends on an external vendor or another team.
Want to tighten it up?
1) Confirm external vendor handoff date before committing
Reply 1 to apply, text a tweak, YES to track it as-is, or NO to drop.

# 3. Apply adjustment (marks earlier draft SupersededBeforeCommit) and lock commitment
SMS> 1
SMS> YES
[Pledge]
Tracked as C-A419 (MEDIUM).
When it wraps up, text DONE C-A419, LATE C-A419, or MISSED C-A419.

# 4. Post-commit renegotiation preserves original promise; closure records true sequence
SMS> EXTEND C-A419 in 5 days vendor delayed
[Pledge]
Updated C-A419 target to 2026-12-04 (MEDIUM; original promise preserved for learning). Text DONE C-A419, LATE C-A419, or MISSED C-A419 when complete.
```

### Running Live With Local `Qwen3.5-4B`, `TursoDB` & Vonage
1. Copy `.env.example` to `.env` and configure your local OpenAI-compatible server (`mlx_lm.server`, `llama-server`, Ollama, or vLLM), `PLEDGE_LEDGER_PATH=server/data/pledge.db`, and Vonage credentials (`VONAGE_CHANNEL=sms` on `https://api.nexmo.com` or `VONAGE_CHANNEL=whatsapp` on `https://messages-sandbox.nexmo.com`).
2. Start the server (`just serve`) and expose `/webhooks/vonage/inbound` and `/webhooks/vonage/status` over HTTPS (e.g., `tailscale funnel 3001`).
3. Inspect live learning data at `GET /api/v1/learning-dataset` or `GET /api/v1/traces`, or monitor org state via `just org-watch <ORG-ID>` and `just monitor`.

---

## Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Event & Partner Credits

Built at **BIG BERLIN HACK** in Berlin (November 28–29, 2026), organized by **{Tech: Europe}**, co-hosted by **Google DeepMind**, and hosted at **The Delta Campus** and **CODE** ([event page](https://hackathons.techeurope.io/dashboard/hackathons/big-berlin-hack-350-builders-from-all-over-europe)).

| Event Role | Partners |
|---|---|
| Technology partners | Aikido, ClickHouse, Gradium, Tavily, Vonage |
| Track partners | Almedia, Arbio, Cortea, Distil Labs, F13, Qontext, Reonic |

Pledge integrates **Vonage** (SMS/WhatsApp Messages API + Verify v2 / OTP 2FA), **Distil Labs** (synthetic dataset generation, cloud LoRA experiments, and evaluation against local `Qwen3.5-4B`), **Google DeepMind** (`gemini-decision-1` intent routing + `Gemini 4` synthesis and benchmark baselines), and **Tavily** (side-effect-free web grounding for open-world SMS questions).
