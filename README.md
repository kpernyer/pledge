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
3. **Closed-loop continuous learning:** Reply `YES` to lock in the original promise (`#C-XXXX`). Later, text `DONE`, `LATE`, or `MISSED`. Every closed commitment feeds both future forecasts *and* `pledge export-traces`—exporting anonymized JSONL traces to continuously calibrate and retrain the local 4B model against real outcomes.

## Why It Matters

- **Zero friction, universal reach:** SMS is the one standard already on every phone—no app install, no onboarding. Messaging sits behind a Rust `Transport` trait so Telegram or Signal can plug in later without touching core logic.
- **Server-side intelligence, local privacy:** Running the 4B model on your own server gives every user shared organizational memory with zero cloud data egress and sub-second inference.
- **Honest science, not hype:** On our frozen **189-row `D5` benchmark** ([`model/eval/EVALUATION.md`](model/eval/EVALUATION.md)), even a frontier cloud LLM (`gemini-3.1-pro-preview`, 8.1s, ~$3.17/1k) scores **56.6%**—slightly below untrained local `Qwen3.5-4B` (**57.7%**, **79.3%** in-scope likelihood, 100% strict 3-field JSON, 0/30 costly mistakes), while specialized cloud decision models (**Jev** 76.2%, **Eevo** 70.4–74.1%) lead on the clarity gate (85–97%) without generating SMS advice. Post-training local `Qwen3.5-4B` on that exact gap—and continuously retraining on real `pledge export-traces` outcomes—gives you task-specific accuracy, full SMS guidance, and zero cloud data egress.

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
| [`interaction/`](interaction/README.md) | **Interaction** | Channel-agnostic `Transport` trait, Vonage Messages API v1 (SMS), stdout sim |
| [`server/`](server/README.md) | **Server** | Strict semantic domain types (`pledge-domain`), ledger (`pledge-store`), Axum webhooks & CLI (`pledge-server`) |
| [`model/`](model/README.md) | **Model** | Local inference (`inference/`), Distil training (`training/`), datasets (`data/train/`, `data/test/`), evaluation (`eval/`) |
| [`docs/PITCH.md`](docs/PITCH.md) | **Storytelling** | 2-minute hackathon pitch & 60-second live demo script |
| [`Justfile`](Justfile) | **Task Runner** | One-word commands (`just explain`, `just build`, `just test`, `just clean`, `just sim`, `just serve`, `just bench`) |
| [`AGENTS.md`](AGENTS.md) | **Standards** | Idiomatic Rust rules (no stringly-typed APIs, no anonymous intervals, mandatory negative & `proptest` suites) |

---

## Quickstart (`Justfile`)

```bash
just explain        # Print system map and available commands
just build          # Build the Rust workspace
just test           # Run cargo fmt --check, clippy (-D warnings), and all 31 tests
just clean          # Clean Cargo build artifacts and temporary eval results
just sim            # Interactive local SMS simulator (no Vonage needed)
just serve          # Start the Axum server (Vonage webhooks + /api/v1/forecast)
just export-traces  # Export closed SMS outcomes as JSONL for continuous learning
just bench 189      # Run the frozen 189-row D5 benchmark across live backends
```

### 1. Run the Interactive SMS Simulator (Zero Setup)

```bash
just sim
# or: cargo run --bin pledge -- sim --from +46701234567
```

#### Example SMS Exchange (Forgiving Dialog → Track Record → Fixed-Deadline Pushback)

```text
# 1. Messy hallway SMS — Pledge keeps the draft and asks for what's missing
SMS> Send the Acme quote
[Pledge]
Almost there (step 1/3):
Specify who owns the deliverable, what counts as done, and the due date
Unclear: Missing identifiable owner, deliverable, or target deadline
Just reply with that detail (or NO to start over).

# 2. Follow-up merges into the draft — honest MEDIUM on zero prior history
SMS> Kenneth owns it, due by Friday
[Pledge]
Pledge check: MEDIUM
Risks:
- Zero prior commitment history increases delivery uncertainty
Next step?
1) Add a short buffer or confirm prerequisites first
Reply 1 to apply & re-check, text your own tweak, YES/KEEP to lock in as-is, or NO to drop.

SMS> YES
[Pledge]
Locked in C-F06F (MEDIUM).
When done, text: DONE C-F06F, LATE C-F06F, or MISSED C-F06F.

# 3. Later, a real-world slip is logged via SMS — updating the team's memory
SMS> LATE C-F06F waited on pricing approval
[Pledge]
Recorded C-F06F as: delivered late (waited on pricing approval). Future forecasts will factor this in.

# 4. Next promise hits a fixed deadline + external vendor — Pledge pulls the recent slip and pushes back
SMS> Platform team will ship the regulatory audit report by Friday (fixed deadline) with external vendor sign-off.
[Pledge]
Pledge check: LOW
Risks:
- Recent history includes late delivery, rework, or missed promises
- Critical path depends on an external vendor or another team
Next step?
1) Confirm external vendor handoff date before committing
2) Keep the fixed deadline; reduce scope or add dedicated resources
Reply 1-2 to apply & re-check, text your own tweak, YES/KEEP to lock in as-is, or NO to drop.

# 5. Over-commitment avoided before saying "yes"
SMS> NO
[Pledge]
Cancelled. No commitment was logged.
```

### 2. Run With Your Local 4B Model & Vonage SMS

1. Copy `.env.example` to `.env` and set your local model URL (`mlx_lm.server`, `llama-server`, Ollama, or vLLM) and Vonage credentials.
2. Start the server:
   ```bash
   cargo run --bin pledge -- serve
   ```
3. Point your Vonage Messages API webhooks to `POST /webhooks/vonage/inbound` and `POST /webhooks/vonage/status`.
4. Export real observed outcomes for continuous retraining:
   ```bash
   cargo run --bin pledge -- export-traces --output server/data/traces.jsonl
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

Two partners contributed tools we used directly. Pledge uses **Vonage** for SMS and **Distil Labs** to generate synthetic commitment examples and train our cloud model.
