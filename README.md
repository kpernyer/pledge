# Pledge

> **A private, local-model commitment reality-check over plain SMS.**

---

## Why This System Is Needed

Most missed deadlines don't fail during execution—they fail **the second someone says "yes"** in a hallway, on a call, or at the end of a meeting (*"Sure, we'll get that to you by Friday"*).

In that moment:
- **Dashboards are too far away.** Nobody opens Jira to sanity-check a promise.
- **Humans carry an optimism tax.** We forget our last three slips, shared staff load, and unverified vendor handoffs.
- **Cloud LLMs are the wrong fit.** General chat models are sycophantic (*"You've got this!"*)—and your team's missed deadlines, rework history, and vendor risks are sensitive internal data that shouldn't leave your perimeter.

## What Pledge Does

Pledge is a self-hosted Rust system that turns any phone into a blunt, private commitment check over **SMS** (via the Vonage Messages API):

1. **Forgiving 2–3 turn SMS dialog:** Text a rough promise (*"Send the Acme quote"*). If an owner, deliverable, or deadline is missing, Pledge keeps your draft, advises what's missing, and asks a short follow-up instead of rejecting you.
2. **Private local 4B forecast:** Once complete, the server pulls your last **0–5 closed commitment outcomes**, queries a locally hosted **Qwen3.5-4B** model, and texts back a strict 3-field reality check:
   - `success_likelihood` (`high` | `medium` | `low` | `out_of_scope`)
   - `primary_risks` (up to 3 risk drivers grounded in the input)
   - `recommended_adjustments` (concrete changes that respect fixed constraints like immovable regulatory deadlines)
3. **Mini-organisation with shared, continuously learning memory:** Multiple teammates (`User`s identified by E.164 phone number) join the same `Organisation` (`CREATE <Org Name> | <Your Name>` / `JOIN ORG-XXXX <Your Name>`). Every teammate shares the organisation's commitment history, gets automatic teammate owner suggestions (*"you, Hans, or someone else"*), and can close commitments (`DONE` / `LATE` / `MISSED`) from any member's phone. Every closed outcome updates shared TursoDB memory for future forecasts *and* exports as an anonymized trace (`GET /api/v1/traces` or `pledge export-traces`) to continuously calibrate and retrain the local 4B model.

### Vonage Authentication, 2FA & Security Best Practices

Pledge follows **Vonage Messages API v1** and **Vonage Verify v2** security best practices:
- **Two-Factor Authentication (`Lock It Down with 2FA`):** Enrolling via `just org-join-2fa` (`POST /api/v1/orgs/{id}/2fa/start` → `POST /api/v1/orgs/{id}/2fa/verify` or SMS `VERIFY 123456`) triggers a 6-digit OTP via **Vonage Verify v2** (`/v2/verify`) or **Vonage Messages API v1** (`/v1/messages`), enforces a 5-minute `VerificationWindow` and 3-attempt `OtpAttemptBudget` with constant-time verification, and blocks unverified access with `403 Forbidden` until verified.
- **E.164 phone identity:** Every sender/recipient is parsed and normalized at the system boundary (`PhoneNumber`, pure E.164 digits); inbound webhook receipt proves phone possession when joining an organisation.
- **Webhook authenticity (`VONAGE_SIGNATURE_SECRET`):** Pure-Rust **HS256 JWT** verification (`Authorization: Bearer <jwt>`) with **SHA-256 `payload_hash`** verification over the raw request body (`verify_vonage_webhook_jwt`).
- **Outbound auth:** Supports both Vonage Application **Bearer JWT** (production) and **HTTP Basic** (`VONAGE_API_KEY` + `VONAGE_API_SECRET`) over TLS (`rustls`).
- **Webhook idempotency:** Deduplicates Vonage webhook retries by `message_uuid` in pure-Rust TursoDB (`processed_messages` table) so retries never double-log commitments or double-send replies.
- **Messaging compliance:** Built-in `STOP` / `START` opt-out handling persisted per user (`opted_out` flag) plus graceful handling of Vonage Sandbox join phrases.

## Why It Matters

- **Zero friction, universal reach:** SMS is the one standard already on every phone—no app install, no onboarding. Messaging sits behind a Rust `Transport` trait so Telegram or Signal can plug in later without touching core logic.
- **Server-side intelligence, local privacy:** Running the 4B model on your own server gives every user shared organizational memory with zero cloud data egress and sub-second inference.
- **Honest science, not hype:** On our frozen **189-row `D5` benchmark** ([`model/eval/EVALUATION.md`](model/eval/EVALUATION.md)), we evaluated **10 configurations** across local SLMs, frontier cloud LLMs, and zero-output-token decision models: **Distil-tuned `Qwen3.5-4B`** (**59.8%** overall, **81.6%** in-scope likelihood, 0/30 costly mistakes) beats untrained `Qwen3.5-4B` (**57.7%** / **79.3%**) and `gemini-3.1-pro-preview` (**56.6%** at 8.1s), trails **`gemini-4-neon`** (**61.4%** overall / **85.1%** in-scope at 8.9s & `$17.27/1k`) by just 1.6 points at `$0` local cost, and complements zero-output-token decision models (**`gemini-decision-1`** 68.3% / 85.3% clarity recall in 310ms, **Jev** 76.2% / 97.1%, **Eevo** 70.4–74.1% / 85–96%).
- **Zero-surprise live SMS surface + 100% offline mode:** Open-world SMS questions (*"Find information about IKEA"*, *"What is the capital of Botswana?"*) are routed side-effect-free via **`gemini-decision-1` + Tavily + Gemini 4** (preserving active commitment drafts untouched), while `PLEDGE_OFFLINE=true` (`just sim-offline`) runs **100% locally with no internet** on `Qwen3.5-4B` + pure-Rust `TursoDB`.

- **Local 1-layer LoRA vs. full-depth cloud LoRA:** On Apple Silicon (`model/training/iteration-1/train_local.py`), our fast on-device LoRA adapts only the **final 1 of 32 layers** (`num_layers: 1`, `rank: 16`, 3.7 MB adapter, first 31 layers frozen & cached) for speed and memory safety—acting as a conservative lower bound compared to **full-depth 32-layer LoRA** on Distil cloud GPUs (`model/training/iteration-1/train.yaml`).

---

## Systems Within the System

```mermaid
flowchart LR
    User["User Phone (SMS)"] <-->|"interaction/ (Vonage SMS)"| Server["server/ (Rust / Axum + Ledger)"]
    Server <-->|"model/inference/ (OpenAI-compat)"| Model["Local Qwen3.5-4B"]
    Server -.->|"pledge export-traces"| Train["model/training/ & model/eval/"]
```

| Directory | System | Purpose |
|---|---|---|
| [`VAULT/`](VAULT/index.md) | **Knowledge Base** | Living Obsidian vault (ADRs, architecture, benchmarks, kanban) |
| [`interaction/`](interaction/README.md) | **Interaction** | Channel-agnostic `Transport` trait, Vonage Messages API v1 (`sms` & `whatsapp` sandbox), stdout sim |
| [`server/`](server/README.md) | **Server** | Strict semantic domain types (`pledge-domain`), pure-Rust TursoDB memory (`pledge-store`), Axum webhooks, live traces API & CLI (`pledge-server`) |
| [`model/`](model/README.md) | **Model** | Local inference (`inference/`), Distil training (`training/`), datasets (`data/train/`, `data/test/`), evaluation (`eval/`) |
| [`DEMO/`](DEMO/README.md) | **Presentation & Challenges** | Demo hub, 2-minute pitch (`DEMO/PITCH.md`), partner challenge statements & low-hanging fruit (`DEMO/CHALLENGES.md`) |
| [`Justfile`](Justfile) | **Task Runner** | One-word commands (`just explain`, `just build`, `just test`, `just clean`, `just sim`, `just serve`, `just bench`) |
| [`AGENTS.md`](AGENTS.md) | **Standards** | Idiomatic Rust rules (no stringly-typed APIs, no anonymous intervals, mandatory negative & `proptest` suites) |

---

The opt-in `just serve-sms-iteration` profile sends the active draft to Jev for clarification and effort sizing. Qwen, the team roster, session threads and ledger history stay local. See the [SMS iteration profile](server/README.md#sms-iteration-profile).

## Quickstart (`Justfile`)

```bash
just explain        # Print system map and available commands
just build          # Build the Rust workspace
just test           # Run cargo fmt --check, clippy (-D warnings), and all 46 tests
just clean          # Clean Cargo build artifacts and temporary eval results
just sim            # Interactive local SMS simulator (uses PLEDGE_MODEL_BACKEND from .env)
just sim-local      # Interactive SMS simulator against local Qwen3.5-4B (127.0.0.1:8080)
just serve          # Start the Axum server (Vonage webhooks, /api/v1/forecast, /api/v1/traces)
just export-traces  # Export closed SMS outcomes as JSONL for continuous learning
just bench 189      # Run the frozen 189-row D5 benchmark across live backends
```

### 1. Run the Interactive SMS Simulator (Zero Setup)

```bash
just sim
# or against your live local Qwen3.5-4B server:
just sim-local
```

#### Example Conversational Exchange (Multi-Topic Memory → Propose & Steer → Closed-Loop Learning)

```text
# 1. Messy hallway message — Pledge assumes counterparty OK and suggests concrete owner & dates
SMS> Send a contract for system 47111 to customer Oslo Bank
[Pledge]
Got it (I'll assume it's done once Oslo Bank confirms OK).
Who's taking this on — you or someone else? And is it due Monday (Nov 30), Friday (Dec 4), or another date?

# 2. Ask a natural question anytime — answered from TursoDB without polluting active drafts
SMS> What is cooking?
[Pledge]
In-progress topics:
- Oslo Bank (needs a detail): Send a contract for system 47111 to customer Oslo Bank

# 3. Complete the promise — honest MEDIUM on zero prior history with one-tap adjustment
SMS> Hans will send the Oslo Bank contract by Nov 30
[Pledge]
Looks doable, with some risk: no past track record on file yet.
Want to tighten it up?
1) Check in a day early or add a small buffer before promising
Reply 1 to apply, text a tweak, YES to track it as-is, or NO to drop.

SMS> YES
[Pledge]
Tracked as C-C419 (MEDIUM).
When it wraps up, text DONE C-C419, LATE C-C419, or MISSED C-C419.

# 4. Close it later — updates TursoDB memory for future forecasts and exports as a learning trace
SMS> DONE C-C419
[Pledge]
Recorded C-C419 as: delivered on time, accepted quality. Future forecasts will factor this in.
```

### 2. Run With Your Local 4B Model, TursoDB & Vonage (SMS or Free 2-Way WhatsApp Sandbox)

1. Copy `.env.example` to `.env` and set your local model URL (`mlx_lm.server`, `llama-server`, Ollama, or vLLM), TursoDB path (`PLEDGE_LEDGER_PATH=server/data/pledge.db`), and Vonage credentials.
   - For **production SMS**: set `VONAGE_BASE_URL=https://api.nexmo.com`, `VONAGE_CHANNEL=sms`, and your Vonage number/sender in `VONAGE_FROM_NUMBER`.
   - For **free 2-way mobile testing (Vonage Messages Sandbox)**: set `VONAGE_BASE_URL=https://messages-sandbox.nexmo.com`, `VONAGE_CHANNEL=whatsapp`, and `VONAGE_FROM_NUMBER=14157386102`.
2. Start the server:
   ```bash
   just serve
   ```
3. Expose the server over HTTPS (e.g. `tailscale funnel 3000` or `cloudflared tunnel`) and point Vonage webhooks to `POST /webhooks/vonage/inbound` and `POST /webhooks/vonage/status`.
4. Pull anonymized real observed outcomes for continuous retraining (live while the server is running, or offline via CLI):
   ```bash
   curl -s http://127.0.0.1:3000/api/v1/traces | python3 -m json.tool
   # or offline when `pledge serve` is stopped:
   just export-traces
   ```

---

## Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Hackathon credits

We built Pledge at BIG BERLIN HACK in Berlin on November 28–29, 2026. Thank you to **{Tech: Europe}** for organizing the hackathon, **Google DeepMind** for co-hosting, and **The Delta Campus** and **CODE** for providing the venue. [Official event and partner list](https://hackathons.techeurope.io/dashboard/hackathons/big-berlin-hack-350-builders-from-all-over-europe)

| Event role | Partners |
|---|---|
| Technology partners | Aikido, ClickHouse, Gradium, Tavily, Vonage |
| Track partners | Almedia, Arbio, Cortea, Distil Labs, F13, Qontext, Reonic |

Four event partners power distinct layers of Pledge: **Vonage** (SMS/WhatsApp Messages API + 2FA OTP verification), **Distil Labs** (synthetic counterfactual generation & student fine-tuning for our offline-capable local 4B forecaster), **Google DeepMind** (live `gemini-decision-1` intent routing + `Gemini 4` conversational synthesis & benchmark baselines), and **Tavily** (real-time web grounding for open-world SMS questions).
