# Why Messaging Instead of a Dashboard — Conversation Architecture

## 1. Overview

Pledge intentionally omits a web app, widget, and custom mobile client.

Workplace commitments rarely originate inside project-management software; they happen in hallways, during client calls, or in quick messages between teammates. Requiring someone to open a dashboard, choose a workspace, and fill out structured fields creates enough friction that promises are made verbally first and logged—if at all—only afterward.

SMS and WhatsApp are already present on every phone, support instant two-way push notifications, and allow Pledge both to respond in the moment and to initiate **Morning Briefs** and **Upcoming / Overdue Check-Ins**. Bringing that interaction model inside a self-hosted perimeter—backed by Vonage 2FA, embedded `TursoDB`, and a local `Qwen3.5-4B` model—keeps internal delivery history private.

---

## 2. Deep-Dive: Engineering a Linear Messaging Stream

In a web application, UI controls manage state on the user's behalf: tabs separate topics, date pickers enforce calendar literals, and modal dialogs prevent stray inputs. In a single linear SMS/WhatsApp stream, the backend session engine has to handle all of those concerns explicitly:

| Messaging Constraint | Backend Mechanism in Pledge | Implementation |
|---|---|---|
| **1. Multiple concurrent topics in one chat stream** | **Multi-thread parking & SQL projection:** Users can start *"Send contract to Oslo Bank"*, switch via `NEW: Migrate warehouse to Atlas`, and resume via `BACK TO Oslo Bank` or by mentioning `"Oslo Bank"`. Up to 5 parked threads per phone are persisted in `Session` and projected into `session_threads` in `TursoDB`. | [`session.rs`](../server/pledge-domain/src/session.rs), [`turso_store.rs`](../server/pledge-store/src/turso_store.rs) |
| **2. Elapsed time & ambiguous pronouns (`"this"`)** | **Recency-aware subject anchoring (`ThreadRecency`):** Replies within `<90s` stay brief without repeating the user's sentence. After `>=90s`, `ThreadRecency::Returning` anchors replies with **`In regards to "<subject>" — ...`** and rewrites internal rubric phrasing into plain English. After `10` minutes idle (`STALE_SESSION_MINUTES`), Pledge checks before merging new text onto an older draft. | [`dialog.rs`](../server/pledge-domain/src/dialog.rs), [`service.rs`](../server/pledge-server/src/service.rs) |
| **3. Turning rough notes into dated undertakings in 1–2 words** | **Calendar- & roster-aware `DraftOffer`s:** When an unattributed action lacks a date (*"Email the quote to Acme"*), Pledge computes a working-day target from `WorkSize` and suggests real teammates from `TursoDB`. Replying `YES` accepts both owner and date; replying `"Thursday"` or `"in 3 days"` overrides the date in one turn via a closed date-token grammar while gating third-party names, hedges, negations, questions, and bare durations. | [`suggestion.rs`](../server/pledge-domain/src/suggestion.rs) |
| **4. Distinguishing promises from requests or nods** | **Default-closed `AcceptanceEvidence` gate:** Bare assignments (*"Owner: Ravi..."*), unanswered questions (*"Can you send..."*), acknowledgements (*"Yes, I received it"*), tentative replies (*"I'll try"*), and negated verbs stay in `SessionState::Clarifying` as conditional draft reads until explicit acceptance is present. | [`acceptance.rs`](../server/pledge-domain/src/acceptance.rs) |
| **5. Side-questions mid-conversation** | **Side-effect-free detours:** Ledger questions (*"What is cooking?"*, `STATUS`, `BRIEF`) read directly from `TursoDB`, and open-world questions (*"Find information about IKEA"*) route through `Command::AskWorld` / `gemini-decision-1` + `Tavily` without altering the active draft. | [`world.rs`](../model/inference/src/world.rs), [`gemini_decision.rs`](../model/inference/src/gemini_decision.rs) |
| **6. Proactive follow-through before deadlines slip** | **Personalised Morning Briefs & Check-Ins:** `POST /api/v1/orgs/{id}/morning-brief` and `/reminders` combine personal overdue/due-soon items, personal parked drafts, and shared team items due today—inviting `ON TRACK <ID>`, `EXTEND <ID> <new date>`, or `DONE <ID>` with daily idempotency in `outreach_check_ins`. | [`collaboration.rs`](../server/pledge-server/src/collaboration.rs) |

---

## 3. Lessons Learned

- **Date parsing in free-text replies must reject bare durations:** Users frequently reply `"2 weeks"` (effort) vs. `"in 2 weeks"` or `"Thursday"` (anchored timing). Keeping `DraftOffer::apply_date_override` and `extract_due_date` strict on anchored offsets prevents unanchored estimates from silently locking false deadlines, while ensuring self-undertaking clauses (*"I will take this on..."*) are never confused with effort phrases (*"will take 3 days"*).
- **Every conversational prompt is also a structured data-collection point:** Because `DraftOffer` and `RiskAdjustmentMenu` store typed state on the thread (`ThreadId`), user replies (`YES`, `"tomorrow"`, `1`, `Sara`, `NO`) map directly to discrete `SuggestionResolution` variants in `suggestion_feedback`—capturing clean training signals from ordinary SMS turns without post-hoc text guessing.
