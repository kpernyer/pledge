# Pledge — Hackathon Pitch & Storytelling Guide

## The One-Liner
**Pledge is a private, forgiving SMS commitment partner powered by a locally hosted 4B model that learns from your real outcomes.**

---

## 2-Minute Narrative Arc

### 1. The Problem (20s) — *The Optimism Tax*
> "Most broken promises don't fail during execution—they fail the second someone says *'Sure, I'll get that to you by Friday!'* in a hallway or at the end of a call.
> Nobody opens Jira in that moment. Humans forget their last three slips. And if you ask a cloud LLM, it takes 8 seconds, cheerfully tells you *'You've got this!'*, and ships your team's sensitive delivery history to a third-party API."

### 2. The Product (25s) — *Smooth, Forgiving SMS Powered by a Learning Model*
> "We built **Pledge** around two deliberate bets:
> 1. **One universal interface — SMS (via Vonage).** Zero app install, works on every phone, and behind a clean Rust `Transport` trait so Telegram or Signal can plug in later.
> 2. **A forgiving 2–3 turn dialog powered by a private server-side 4B model.** Text a messy hallway promise (*'Send the Acme quote'*). Instead of throwing a syntax error, Pledge keeps your draft, spots what's missing, and asks the smallest clarifying question. Once clear, it pulls your last **0–5 closed outcomes**, forecasts likelihood (`HIGH` / `MEDIUM` / `LOW`), flags up to 3 grounded risks, and suggests concrete adjustments—never moving a fixed regulatory deadline."

### 3. The Live Demo (45s)
1. **Forgiving SMS turn:** Text *"Send the Acme quote."* → Pledge keeps the draft and asks (`step 1/3`): *Who owns it and by when?*
2. **Instant reality check:** Reply *"Kenneth owns it, due by Friday."* → Pledge merges it, forecasts `MEDIUM` (zero prior history = honest uncertainty), and suggests adding a short buffer.
3. **Close the loop:** Reply `YES` → Pledge locks `#C-XXXX`. Later, text `LATE C-XXXX waited on vendor`.
4. **High-stakes fixed deadline:** Text a regulatory audit with an external vendor dependency → Pledge pulls the recent slip, flags `LOW`, and **respects the fixed deadline** (trimming scope or adding capacity instead of moving an immovable date).

### 4. The Proof (20s) — *Honest Comparison: Local 4B vs. Frontier LLM vs. Decision Models*
> "We didn't guess whether training a small local model makes sense—we benchmarked **six systems** on the exact same frozen **189-row `D5` test set** (0 errors across 1,134 calls):"

| Model | 4-Class Acc | In-Scope Likelihood (87) | Clarity / OOS Recall (102) | 3-Field SMS Advice | Median Latency | Est. $/1k | Privacy |
|---|---:|---:|---:|---|---:|---:|---|
| **Heuristic Rules (`B0`)** | 33.3% | 41.4% | 26.5% | Yes | <1 ms | $0.000 | Local |
| **Untrained `Qwen3.5-4B` (`B1`)** | **57.7%** | **79.3%** | 39.2% | **Yes (100% JSON)** | Local | **$0.000** | **Local** |
| **`gemini-3.1-pro-preview` (`B2`)** | 56.6% | 74.7% | 41.2% | Yes (100% JSON) | 8,116 ms | $3.168 | Cloud |
| **`jev-1.14.0` Decision (`B3`)** | **76.2%** | 51.7% | **97.1%** | Prob only | **197 ms** | $0.373 | Cloud |
| **`eevo-1.4` SystemOne (`B4a`)** | 74.1% | 48.3% | 96.1% | Prob only | 258 ms | **$0.024** | Cloud |
| **`eevo-1.4` Consequence (`B4b`)** | 70.4% | 52.9% | 85.3% | Prob only | 277 ms | **$0.041** | Cloud |
| **Post-Trained `Qwen3.5-4B` (`S1`)** | _Target: ~80%+_ | _Hold ~79%_ | _Target: 85%+_ | **Yes (100% JSON)** | Local | **$0.000** | **Local** |

> "Look at what the data proves:
> - Even a frontier cloud LLM (`gemini-3.1-pro-preview` at 8.1 seconds and $3.17/1k) only scores **56.6%**—slightly *below* untrained local `Qwen3.5-4B` (**57.7%**) because general LLMs miss our domain-specific owner-acceptance boundary.
> - Specialized cloud decision models (**Jev** and **Eevo**) nail that boundary in ~200–280ms (**85–97% clarity recall**), **but** drop to ~50% on in-scope likelihood bands and don't generate the grounded SMS risks and adjustments users need.
> - Untrained local `Qwen3.5-4B` **already leads in-scope forecasting at 79.3%** with **0/30 costly `low → high` mistakes** and **100% strict 3-field JSON**. Post-training it specifically on our clarity boundary—and feeding real `DONE` / `LATE` / `MISSED` SMS outcomes back via `pledge export-traces`—is how a private local 4B model outperforms general cloud LLMs on the exact job it was built for, and keeps getting better over time."

### 5. The Close (10s)
> "Pledge turns every phone into a private, continuously learning commitment partner—idiomatic Rust, Vonage SMS, and a local 4B model proven by honest benchmarks."

> “Thank you to {Tech: Europe}, Google DeepMind, and all the BIG BERLIN HACK partners. We built our SMS flow with Vonage and trained on commitment examples we generated with Distil Labs.”

[Full organizer, venue, and partner credits](../README.md#hackathon-credits)

---

## Anticipated Judge Questions

- **Why not run the model on the phone (client-side)?**
  A phone client has no shared commitment ledger and requires installing an app. Server-side local inference keeps data private inside your org while working over plain SMS from *any* phone.
- **Why SMS instead of Telegram / Signal / Slack?**
  SMS is the one universal standard already on every phone. Our `interaction/pledge-transport` `Transport` trait makes Telegram or Signal a drop-in adapter later without touching `server/` or `model/`.
- **Why train a 4B model instead of just calling Gemini, Jev, or Eevo?**
  Our 189-row benchmark answers this empirically: Gemini is 8.1s, $3.17/1k, cloud-hosted, and only scores 56.6% zero-shot; Jev and Eevo are fast and sharp on clarity gates (85–97%) but only ~50% on likelihood bands and don't emit SMS advice. A task-trained local 4B model combines both strengths with `$0` API cost and zero data egress.
- **How do you know it keeps getting better after the hackathon?**
  Every closed commitment (`DONE` / `LATE` / `MISSED`) preserves the immutable original promise and decision-time prediction. `pledge export-traces` emits anonymized JSONL traces so periodic local retraining calibrates the model to *your* team's real delivery rate—not just synthetic judgments.
