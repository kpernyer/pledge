# Pledge — Spoken Walkthrough & Technical Q&A

## One-Sentence Summary
**Pledge is a self-hosted Rust commitment system over SMS and WhatsApp that pairs multi-threaded team conversation state with a local 4B feasibility model and sequence-preserving outcome learning.**

---

## 2-Minute Walkthrough

### 1. The Problem — *Where Over-Commitment Happens*
Most missed commitments start the moment someone says *"Sure, I'll get that to you by Friday"* in a hallway or at the end of a call. Nobody opens a project tracker in that moment, people forget recent slips and shared-staff bottlenecks, and general cloud chat models default to encouragement while requiring internal delivery history to leave your infrastructure.

### 2. The Product — *Messaging Interface, Private Server Memory*
Pledge has no web dashboard or mobile app to install. Team members text a single organisation number over **SMS or WhatsApp** (backed by **Vonage** + 2FA phone verification):
- **Estimate vs. Commitment:** Saying *"the quote takes two days"* states expected effort, not a date anyone can plan around. Saying *"I'll send it Friday"* is an undertaking.
- **Low-friction intake & multi-threading:** Text *"Email the quote to Acme."* Pledge uses the local calendar and team roster to suggest self-ownership and the next working day, or naming a teammate. Reply `YES`, `"Thursday"`, or switch threads (`NEW:`, `BACK TO`) without losing context.
- **Private local forecast & proactive follow-through:** Local **`Qwen3.5-4B`** scores the commitment against the organisation's recent outcomes in embedded **`TursoDB`**, strips any date-extension advice on fixed cutoffs, sends personalised **Morning Briefs** and due-soon reminders (`ON TRACK` / `EXTEND`), and records real delivery outcomes (`DONE` / `LATE` / `MISSED`).

### 3. What Our Experiments & Benchmarks Taught Us
Before choosing the runtime roles, we evaluated **10 model configurations** on a frozen **189-row `D5` benchmark** and **7 configurations** on a repaired **184-row `v2` / `v2-label` feasibility benchmark**:

| Configuration (`D5`, `189` rows) | 4-Class Acc | In-Scope (`87`) | Clarity Recall (`102`) | 3-Field Advice | Median Latency | Est. $/1k | Execution |
|---|---:|---:|---:|---|---:|---:|---|
| **Heuristic rules (`B0`)** | 33.3% | 41.4% | 26.5% | Yes | <1 ms | $0.000 | Local |
| **Untrained `Qwen3.5-4B` (`B1`)** | 57.7% | 79.3% | 39.2% | Yes (`100%` JSON) | Local | $0.000 | Local |
| **Distil Cloud `Qwen3.5-4B` LoRA (`S2`)** | **59.8%** | **81.6%** | 41.2% | Yes (`96.8%` JSON) | Local-ready | $0.000 | Local |
| **`gemini-3.1-pro-preview` (`B2a`)** | 56.6% | 74.7% | 41.2% | Yes (`100%` JSON) | 8,116 ms | $3.168 | Cloud |
| **`gemini-4-neon` (`B2b`)** | **61.4%** | **85.1%** | 41.2% | Yes (`100%` JSON) | 8,934 ms | $17.274 | Cloud |
| **`gemini-decision-1` (`B2c`)** | 68.3% | 48.3% | **85.3%** | Probabilities only | **310 ms** | **$0.047** | Cloud |
| **`jev-1.14.0` (`B3`)** | **76.2%** | 51.7% | **97.1%** | Probabilities only | **197 ms** | $0.373 | Cloud |
| **`eevo-1.4` SystemOne (`B4a`)** | 74.1% | 48.3% | **96.1%** | Probabilities only | 258 ms | **$0.024** | Cloud |
| **`eevo-1.4` Consequence (`B4b`)** | 70.4% | 52.9% | 85.3% | Probabilities only | 277 ms | $0.041 | Cloud |

1. **Complementary model families:** Zero-output-token decision models (`jev-1.14.0`, `eevo-1.4`, `gemini-decision-1`) catch `85–97%` of ambiguous/unaccepted inputs in `200–310ms`, whereas generative models (`gemini-4-neon` `85.1%`, Distil-tuned `Qwen3.5-4B` `81.6%`, base `Qwen3.5-4B` `79.3%`) lead on in-scope risk bands and 3-field SMS advice.
2. **Catching a synthetic training shortcut:** On our narrower `184`-row `v2-label` task, a full-depth 32-block Distil Cloud LoRA (`3eaebeec`) jumped from `0/22` to `22/22` on catching bare duration estimates—and our held-out benchmark caught that it also rejected `22/30` valid dated commitments containing a `Duration:` header (because `22/22` `Duration:` training examples were `out_of_scope`). That evaluation gate let us keep the unadapted `Qwen3.5-4B` weights + deterministic guardrails in the live server rather than shipping a brittle adapter.
3. **Why real learning needs two narrower jobs:** Synthetic teachers cannot know whether Monday's quote actually shipped on Monday. Pledge's normalized `TursoDB` schema captures **Job 1** (which owner/date/adjustment suggestions users accept or override) and **Job 2** (full draft → promise → renegotiation → outcome sequences with explicit statistical censoring).

---

## Technical Q&A

- **Why no web UI or mobile app?**
  Dashboards are opened *after* a promise has already been made. Putting the interaction in SMS/WhatsApp removes installation and login friction, and enables two-way proactive Morning Briefs and due-soon check-ins. The trade-off is that linear messaging requires explicit backend conversation engineering: multi-topic thread parking (`session_threads`), `<90s` vs. `>=90s` subject anchoring (`ThreadRecency`), 10-minute stale-draft guards, and side-effect-free external detours ([details in `NO_UI_SIDEKICK.md`](NO_UI_SIDEKICK.md)).
- **Why run the 4B model on a server instead of on the phone?**
  A standalone phone client cannot hold shared organisational commitment history and requires installing a native app. Self-hosted server inference keeps delivery history inside the organisation while working from any SMS-capable phone.
- **How do you prevent pre-commit steering or deadline extensions from corrupting training data?**
  `TursoDB` stores an append-only `commitment_revisions` chain alongside immutable `proposal` and `initial_due_date` fields on `commitments`. Pre-commit drafts replaced before `YES` are marked `SupersededBeforeCommit`; post-commit `EXTEND` revisions mark the prior promise `SupersededByRenegotiation` and export `delivered_as_promised: false` + `delivered_after_renegotiation: true`; unanswered `Open` commitments remain excluded from `LearningTrace`.
- **What happens if external APIs or internet connectivity are unavailable?**
  `PLEDGE_OFFLINE=true` (`just sim-offline`) disables `Jev`, `Gemini`, and `Tavily` completely; session management, `AcceptanceEvidence`, `Forecast::enforce_fixed_deadline_constraints`, `TursoDB`, and local `Qwen3.5-4B` run locally with zero external network calls.
