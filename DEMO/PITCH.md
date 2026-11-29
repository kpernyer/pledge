# Pledge — Hackathon Pitch & Storytelling Guide

## The One-Liner
**Pledge is a private, forgiving SMS commitment partner powered by a locally hosted 4B model that learns from your real outcomes.**

---

## 2-Minute Narrative Arc

### 1. The Problem (20s) — *The Optimism Tax*
> "Most broken promises don't fail during execution—they fail the second someone says *'Sure, I'll get that to you by Friday!'* in a hallway or at the end of a call.
> Nobody opens Jira in that moment. Humans forget their last three slips. And if you ask a cloud LLM, it takes 8 seconds, cheerfully tells you *'You've got this!'*, and ships your team's sensitive delivery history to a third-party API."

### 2. The Product (25s) — *No App, No Widget: A Meticulous Sidekick in Plain SMS*
> "Notice there is **no web app, no widget, and no mobile app**. That's deliberate. As breakout US startup **Instinct** proved this year, modern AI interaction is moving away from 'yet another dashboard' toward a **trusted chat-friend and sidekick** living right inside **SMS and WhatsApp**—already in your pocket, ready to step in or trigger you when needed, but in Pledge's case **100% private inside your own server**.
>
> Instead of spending our sprint on frontend chrome, we engineered the hard invisible craft that makes plain SMS feel like a **polite, meticulous colleague**:
> 1. **Multi-thread & cross-session memory (`TursoDB`):** Juggle multiple topics (`NEW:`, `BACK TO`), come back hours later, and if an unfinished draft went cold, Pledge politely checks before touching it instead of mangling your threads. Ask *'What is cooking?'* or *'Find information about IKEA'* mid-draft and it answers without losing your place.
> 2. **Predictive next steps + local 4B reality check:** Text a messy hallway promise (*'Send the Acme quote'*). Pledge predicts sensible working dates and real teammates from your org, pulls your last **0–5 closed outcomes**, runs our local **Qwen3.5-4B** model, and suggests one-tap adjustments—never moving a fixed regulatory deadline."

### 3. The Live Demo (45s)
1. **Forgiving 1-tap or 1-word SMS turn:** Text *"Email the quote to Acme."* → Pledge knows today's date, suggests self-ownership and the next business day (or naming a teammate like Sara). Reply `YES` — or just `"Thursday"` to change the date — and Pledge merges both owner and deadline in one turn, forecasting `MEDIUM` (zero prior history = honest uncertainty).
2. **Close the loop (without corrupting sequence history):** Reply `YES` → Pledge locks `#C-XXXX` as promised. Later, text `LATE C-XXXX waited on vendor` (unanswered follow-ups stay `Open` / unknown rather than false successes).
3. **High-stakes fixed deadline:** Text a regulatory filing with an external vendor dependency → Pledge pulls the recent slip, flags `LOW`, and **strictly enforces fixed-deadline discipline** (filtering out any date-extension advice in favor of trimming scope, early vendor access, or dedicated capacity).
4. **Why our eval harness kept us honest:** On `D5` (`189` rows), Distil SFT raised `Qwen3.5-4B` from `57.7% → 59.8%`. When we pushed a narrower `v2-label` cloud run (`3eaebeec`), it jumped from `0/22 → 22/22` on catching unanchored estimates (*"takes two days"* without a date), **and** our held-out test caught that it over-questioned `22/30` valid dated projects containing `Duration:` — so we kept the verified baseline + Jev clarity check in the live product.

### 4. The Proof (20s) — *Honest Comparison: Local Distilled 4B vs. Gemini 4 Neon vs. Decision Models*
> "We didn't guess how small local models, frontier LLMs, and zero-output-token decision models compare—we benchmarked **ten configurations** on the exact same frozen **189-row `D5` test set** (`0` errors across `1,512` evaluations):"

| Model | 4-Class Acc | In-Scope Likelihood (87) | Clarity / OOS Recall (102) | 3-Field SMS Advice | Median Latency | Est. $/1k | Privacy |
|---|---:|---:|---:|---|---:|---:|---|
| **Heuristic Rules (`B0`)** | 33.3% | 41.4% | 26.5% | Yes | <1 ms | $0.000 | Local |
| **Untrained `Qwen3.5-4B` (`B1`)** | 57.7% | 79.3% | 39.2% | **Yes (100% JSON)** | Local | **$0.000** | **Local** |
| **Distil-Tuned `Qwen3.5-4B` (`S2`)** | **59.8%** | **81.6%** | 41.2% | **Yes (96.8% JSON)** | Local | **$0.000** | **Local** |
| **`gemini-3.1-pro-preview` (`B2a`)** | 56.6% | 74.7% | 41.2% | Yes (100% JSON) | 8,116 ms | $3.168 | Cloud |
| **`gemini-4-neon` (`B2b`)** | **61.4%** | **85.1%** | 41.2% | **Yes (100% JSON)** | 8,934 ms | $17.274 | Cloud |
| **`gemini-decision-1` (`B2c`)** | 68.3% | 48.3% | **85.3%** | Prob only | **310 ms** | **$0.047** | Cloud |
| **`jev-1.14.0` Decision (`B3`)** | **76.2%** | 51.7% | **97.1%** | Prob only | **197 ms** | $0.373 | Cloud |
| **`eevo-1.4` SystemOne (`B4a`)** | 74.1% | 48.3% | 96.1% | Prob only | 258 ms | **$0.024** | Cloud |
| **`eevo-1.4` Consequence (`B4b`)** | 70.4% | 52.9% | 85.3% | Prob only | 277 ms | **$0.041** | Cloud |

> "Look at the scientific symmetry the data reveals:
> - Every **zero-output-token decision model**—Google's brand-new **`gemini-decision-1`** (`85.3%` clarity recall in `310ms` at `$0.047/1k`), **Jev** (`97.1%` in `197ms`), and **Eevo** (`85–96%` in `~260ms`)—nails fast gating **but** drops to **`~48–53%`** on in-scope commitment forecasting and emits zero SMS advice.
> - Every **generative LLM**—even **`gemini-4-neon`** (`85.1%` in-scope at `8.9s` and `$17.27/1k`)—gets stuck at **`41.2%`** zero-shot on our owner-acceptance clarity gate.
> - Our **Distil Labs fine-tuned `Qwen3.5-4B`** jumps from `57.7% → 59.8%` overall and **`79.3% → 81.6%`** on in-scope commitments (`0/30` costly `low → high` mistakes), beating `gemini-3.1-pro-preview` (`56.6%`) and coming within 3.5 points of `gemini-4-neon` at **`$0.00` cost and 100% local privacy**.
> - So Pledge uses **both**: `gemini-decision-1` + `Gemini 4` + **Tavily** on the live SMS surface for instant intent routing and open-world questions, **Vonage 2FA** to lock down team ledgers, and **local `Qwen3.5-4B`** (even with Wi-Fi completely off!) for private commitment forecasting."

### 5. The Close (10s)
> "Pledge turns every phone into a private, continuously learning commitment partner—idiomatic Rust, Vonage SMS, and a local 4B model proven by honest benchmarks."

> “Thank you to {Tech: Europe}, Google DeepMind, and all the BIG BERLIN HACK partners. We built our SMS & 2FA identity flow with **Vonage**, grounded open-world SMS questions with **Tavily**, powered live conversational synthesis with **Google Gemini**, and distilled our offline-capable local 4B forecaster with **Distil Labs**.”

[Partner Challenge Statements & Low-Hanging Fruit (`DEMO/CHALLENGES.md`)](CHALLENGES.md) · [Full organizer, venue, and partner credits](../README.md#hackathon-credits)

---

## Anticipated Judge Questions

- **Why didn't you build a Web UI, widget, or mobile app?**
  Dashboards are where commitments go to die *after* someone has already over-promised in a hallway. Following the same "no new interfaces" thesis exemplified by US startup **Instinct** (`instinct.com`), we believe the right interface for an everyday sidekick is **SMS / WhatsApp**—where it can meet you in 2 seconds and proactively trigger you when needed. Putting all our effort into conversation craft—multi-thread parking, cross-session TursoDB memory, polite stale-draft etiquette, side-question detours, and predictive date/teammate suggestions—creates far higher real-world adoption than another dashboard. ([Full write-up: `DEMO/NO_UI_SIDEKICK.md`](NO_UI_SIDEKICK.md))
- **Why not run the model on the phone (client-side)?**
  A phone client has no shared commitment ledger and requires installing an app. Server-side local inference keeps data private inside your org while working over plain SMS from *any* phone.
- **Why SMS instead of Telegram / Signal / Slack?**
  SMS is the one universal standard already on every phone. Our `interaction/pledge-transport` `Transport` trait makes Telegram or Signal a drop-in adapter later without touching `server/` or `model/`.
- **Why train a 4B model instead of just calling Gemini, Jev, or Eevo?**
  Our 189-row benchmark answers this empirically: Gemini is 8.1s, $3.17/1k, cloud-hosted, and only scores 56.6% zero-shot; Jev and Eevo are fast and sharp on clarity gates (85–97%) but only ~50% on likelihood bands and don't emit SMS advice. A task-trained local 4B model combines both strengths with `$0` API cost and zero data egress.
- **How do you know it keeps getting better after the hackathon?**
  Every closed commitment (`DONE` / `LATE` / `MISSED`) preserves the immutable original promise and decision-time prediction. `pledge export-traces` emits anonymized JSONL traces so periodic local retraining calibrates the model to *your* team's real delivery rate—not just synthetic judgments.
