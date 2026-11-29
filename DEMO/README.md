# Pledge — Walkthrough & Technical Notes (`DEMO/`)

Overview, live walkthrough, conversation architecture, and technology lessons learned for **Pledge**.

## Documents

- **[`Presentation.md`](Presentation.md)** & **[`Presentation.pdf`](Presentation.pdf)** — 5-slide visual presentation (*Less Is More for Human Commitments*).
- **[`PITCH.md`](PITCH.md)** — Concise spoken walkthrough, live end-to-end demonstration sequence, benchmark summary, and technical Q&A.
- **[`LIVE_SCRIPT_ACME_AB.md`](LIVE_SCRIPT_ACME_AB.md)** — Step-by-step two-phone live runbook (`Acme AB`: Kenneth → Hans handoff, 2FA, open-world detour, Morning Brief, and check-ins).
- **[`NO_UI_SIDEKICK.md`](NO_UI_SIDEKICK.md)** — Why Pledge operates inside SMS/WhatsApp instead of a web dashboard, and the backend state management required to make a linear messaging thread reliable across multiple topics and sessions.
- **[`CHALLENGES.md`](CHALLENGES.md)** — Technical deep-dive into each integrated technology (**Vonage**, **Distil Labs + MLX + `Qwen3.5-4B`**, **`TursoDB`**, **Google Gemini & Decision Models**, and **Tavily**) and the concrete lessons learned while building with them.

For the chronological engineering history, dataset iterations, and trade-offs, see [`../HISTORY.md`](../HISTORY.md).

---

## End-to-End Live Walkthrough (90 Seconds)

1. **Organisation Enrollment & 2FA (`Vonage`):**
   - Enroll a teammate phone into an `Organisation` (`just org-join-2fa`). Trigger a 6-digit OTP via Vonage Verify v2 / Messages API, verify constant-time inside a 5-minute `VerificationWindow`, and unlock shared organisation memory (`403 Forbidden` before verification, `200 OK` after).
2. **Multi-Threaded Draft & Single-Word Date Override:**
   - Text *"Email the external vendor quote to Acme."* Pledge knows today's calendar date, offers self-ownership and the next working day (or naming a teammate from the org roster), and accepts `"tomorrow"` in one turn while preserving self-ownership.
3. **Side-Effect-Free External Lookup (`gemini-decision-1` + `Tavily` + `Gemini 4`):**
   - Mid-draft, text *"Find information about IKEA supplier sustainability rules"* or *"What is the capital of Botswana?"*. Pledge answers in `<320` characters without reading `TursoDB` ledger history or modifying the active commitment draft.
4. **Offline Local Feasibility Forecast & Fixed-Deadline Guardrail (`Qwen3.5-4B` + `TursoDB`):**
   - With `PLEDGE_OFFLINE=true` (or Wi-Fi disabled), local `Qwen3.5-4B` scores the commitment against the organisation's last `0–5` closed outcomes in `TursoDB`, returning `success_likelihood`, grounded risks, and adjustments—with `Forecast::enforce_fixed_deadline_constraints` guaranteeing immovable cutoffs are never pushed out.
5. **Proactive Check-Ins & Sequence-Preserving Learning:**
   - Dispatch a personalised **Morning Brief** (`just org-brief <ORG-ID>`) and **Upcoming Reminders** (`just org-remind <ORG-ID>`), renegotiate with `EXTEND <ID> in 5 days vendor delayed`, close with `DONE <ID>`, and inspect `GET /api/v1/learning-dataset` showing censored pre-commit drafts (`SupersededBeforeCommit`), immutable original promises (`delivered_as_promised: false`, `delivered_after_renegotiation: true`), and unanswered open items kept strictly `Unanswered`.
