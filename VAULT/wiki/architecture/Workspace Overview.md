---
type: architecture-overview
date: 2026-11-28
tags:
  - architecture
  - rust
ai-first: true
---

# Workspace Overview

> **For future agents:** High-level map of the five Rust crates in Pledge, their trait contracts, and where strict types and tests live.

## Systems Within the System

| System | Path | Responsibility | Core Contract / Trait |
|---|---|---|---|
| **Knowledge Base** | `VAULT/` | Living Obsidian brain (ADRs, boards, logs, benchmarks) | AI-first markdown + `[[wikilinks]]` |
| **Interaction** | `interaction/pledge-transport` | Channel-agnostic outbound messaging + Vonage Messages API v1 webhooks | `Transport::send(OutboundMessage) -> Result<MessageReceipt, TransportError>` |
| **Server (Domain)** | `server/pledge-domain` | Pure semantic types, locked 3-field `Forecast`, forgiving `Session` state machine | Pure functions & validated types (zero I/O) |
| **Server (Store)** | `server/pledge-store` | Session and commitment ledger persistence | `Store` trait + atomic `JsonFileStore` |
| **Server (Runtime)** | `server/pledge-server` | Axum HTTP server, `pledge sim`, `pledge export-traces` | `AppService` + `/health`, `/webhooks/vonage/*`, `/api/v1/forecast` |
| **Model (Inference)** | `model/inference` | Local 4B model HTTP client + deterministic offline mock | `ModelClient::forecast(&ModelPrompt) -> Result<Forecast, InferenceError>` |
| **Model (Training & Data)** | `model/training`, `model/data/train`, `model/data/test`, `model/eval` | Distil scope, synthetic training batches, frozen 189-row `D5` benchmark, honest 6-baseline runner & scorecard | Exact 3-field JSON (`model/training/scope.md`) |

## Related
- [[Pledge]]
- [[ADR-003 — Strict Semantic Types and Property Testing]]
