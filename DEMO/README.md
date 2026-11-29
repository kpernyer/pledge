# Pledge — Presentation & Demo Hub (`DEMO/`)

This directory is our stage-presentation, judge Q&A, and partner-track submission hub for **BIG BERLIN HACK** (November 28–29, 2026).

## Contents

- **[`PITCH.md`](PITCH.md)** — 2-minute stage narrative arc, 45-second live demo script, benchmark table, and judge Q&A responses.
- **[`NO_UI_SIDEKICK.md`](NO_UI_SIDEKICK.md)** — Why **not** having a Web/Mobile UI or widget is a deliberate product bet (the **Instinct** "chat-friend sidekick" thesis) and the multi-thread, cross-session conversation engineering behind it.
- **[`CHALLENGES.md`](CHALLENGES.md)** — Submission-ready statements for how Pledge addresses the **Vonage**, **Distil Labs**, **Google DeepMind (Gemini)**, and **Tavily** challenges, plus live verification matrix.

---

## 90-Second "All Four Partners" Live Demo Flow

1. **Identity & Security Beat (Vonage 2FA):**
   - Enroll a teammate into a shared organisation (`ORG-DEMO`). Trigger **Vonage 2FA**, deliver the OTP via Vonage API, verify the 6-digit code, and unlock shared organisation commitment memory (`Access Granted` vs. `403` when wrong).
2. **Zero-Surprise Open-World Beat (Tavily + Gemini Live Core Path):**
   - Mid-conversation over SMS, text a curveball question before committing: *"Find information about IKEA supplier sustainability rules"* or *"What is the capital of Botswana?"*
   - Pledge intercepts the open-world query without corrupting the active commitment draft, grounds the lookup via **Tavily**, and synthesizes a crisp SMS reply via **Gemini** on the live core path.
3. **Private Commitment Reality-Check & Offline Beat (Distil Labs Local 4B):**
   - Text a real commitment (*"Hans will deliver the Oslo Bank contract by Friday"*).
   - **Flip Wi-Fi OFF** (or point to local `127.0.0.1:8080`): our **Distil Labs fine-tuned `Qwen3.5-4B`** evaluates the commitment locally against private `TursoDB` history with zero cloud data egress, returning `success_likelihood`, up to 3 grounded risks, and constraint-respecting adjustments—backed by held-out benchmark gains over both untrained base `Qwen3.5-4B` and cloud baselines.
4. **Closed-Loop Learning Beat:**
   - Reply `YES` to lock `#C-XXXX`, then `LATE C-XXXX waited on vendor`, and show `GET /api/v1/traces` (`just export-traces`) emitting anonymized training traces for the next Distil retraining cycle.
