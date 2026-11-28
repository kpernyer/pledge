# Changelog

All notable changes to **Pledge** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Organisations, Users & Vonage Best Practices:**
  - Added `Organisation` (`OrgId`, `OrgName`) and `User` (`UserId`, `DisplayName`, identified by E.164 `PhoneNumber`) backed by pure-Rust TursoDB (`organisations`, `users`, and `processed_messages` tables).
  - Shared organisational commitment memory, cross-user outcome closure, and automatic teammate owner suggestions (`you, <teammate>, or someone else`).
  - Messaging onboarding (`CREATE <Org Name> | <Your Name>`, `JOIN <ORG-ID> <Your Name>`) + Admin HTTP API (`POST /api/v1/orgs`, `POST/GET /api/v1/orgs/{org_id}/users`).
  - Vonage webhook best practices: `message_uuid` retry deduplication in TursoDB, optional HS256 JWT + SHA-256 `payload_hash` verification (`VONAGE_SIGNATURE_SECRET`), and `STOP` / `START` opt-out compliance.
- **Vonage WhatsApp Sandbox channel (`VonageChannel`):** Added `VONAGE_CHANNEL=sms|whatsapp` so free 2-way Vonage Messages Sandbox testing works alongside production SMS.
- **Live trace export API (`GET /api/v1/traces`):** Exposes anonymized closed-commitment learning traces over HTTP while `pledge serve` holds the TursoDB lock.
- **Multi-topic live drafts & natural memory questions:** Users can keep up to 5 live topics persisted in TursoDB (`Session.parked_topics`), switch topics naturally (e.g., Oslo Bank ↔ Nordea), and ask natural questions like *"What is cooking?"* or *"What commitments have I made recently"* without polluting any active draft.
- **Pure-Rust TursoDB persistence (`TursoStore`):** Added `turso` (`0.9.0-pre.6`) SQLite-compatible embedded database (`server/data/pledge.db`) as the default persistence backend for SMS sessions and commitment memory (keeping `JsonFileStore` for `.json` paths and in-memory tests).
- **Stale-session heads-up:** Pending drafts older than 10 minutes (`STALE_SESSION_MINUTES`) are explicitly acknowledged before continuing instead of silently merging unrelated new messages.
- **Conversational SMS voice layer (`SmsComposer`):** Separated judgment (`ModelClient` strict 3-field JSON) from voice (`SmsComposer`, backed by the local OpenAI-compatible LLM with a deterministic fallback).
- **Smart dialog defaults (`DialogContext`):**
  - Suggests concrete owners from recent commitment history (`you, <recent owner>, or someone else`).
  - Proposes calendar-aware upcoming dates (next business day + upcoming Friday) to move timing forward.
  - Assumes by default that "done" means the receiving party confirms OK (e.g., `"I'll assume it's done once Oslo Bank confirms OK"`).

### Fixed
- Prevented natural phrases starting with `done`/`late`/`missed` (e.g., `"done by November 30"`) from being misparsed as outcome commands (`C-BY`) by requiring an explicit commitment ID token (`C-...`, `#...`, or digits).
- Replaced form-like SMS templates (`step 1/3`, `Unclear:`, `Pledge check:`, `deliverable`, `identifiable owner`) with natural, zero-jargon conversational replies.
- Upgraded `HeuristicMockClient` to detect which specific detail is still missing (owner vs. due date) instead of repeating the same generic prompt across turns.

## [0.1.0] - 2026-11-28

Baseline release for the Macathon hackathon — private, local-model commitment reality-check over SMS.

### Added
- **5-crate Rust 2024 workspace** (`pledge-domain`, `pledge-inference`, `pledge-transport`, `pledge-store`, `pledge-server`) with `#![forbid(unsafe_code)]`, strict semantic newtypes (`PhoneNumber`, `CommitmentId`, `ProposalText`, `RiskList`, `AdjustmentChoice`, `CommitmentWindow`, `HistoryLimit`, `RequestTimeout`, `SamplingTemperature`, `ClarificationRound`), and 35 positive, negative, and `proptest` contract tests.
- **Locked 3-field forecast contract** (`success_likelihood`, `primary_risks` ≤ 3, `recommended_adjustments`; planning judgment `decision` intentionally excluded).
- **Fluid propose-and-steer SMS flow** (`ADR-004`):
  - Forgiving 3-turn clarification (`NEEDS CLARIFICATION`) asking the smallest clarifying question.
  - Numbered `Next step?` adjustment choices (`1`–`3` / `ADJUST`) for `LOW` and `MEDIUM` commitments that apply & re-forecast immediately.
  - Free-text follow-up tweaks in `AwaitingConfirmation` merge onto the pending proposal rather than discarding it; `YES` / `KEEP` consciously locks in the promise as-is.
- **Transport & inference adapters:** Vonage Messages API v1 (`api.nexmo.com/v1/messages`) + local `stdout` simulator behind the `Transport` trait; OpenAI-compatible local inference client (`mlx_lm.server`, `llama-server`, Ollama, vLLM) + offline heuristic mock behind `ModelClient`.
- **Continuous learning loop:** Immutable decision-time commitment ledger (`pledge-store`) and `pledge export-traces` JSONL export pairing promises + predictions with real observed outcomes (`DONE` / `LATE` / `MISSED`).
- **Benchmark & training pipeline (`model/`):** Frozen 189-row `D5` benchmark and 6-baseline evaluation harness (`model/eval/run_benchmark.py`) comparing `jev-1.14.0`, `eevo-1.4` (SystemOne & consequence), untrained local `Qwen/Qwen3.5-4B`, `gemini-3.1-pro-preview`, and heuristic baseline.
- **Obsidian knowledge base (`VAULT/`):** Architecture docs, ADRs (`ADR-001` through `ADR-004`), evaluation notes, and daily operation logs.
