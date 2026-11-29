---
type: project
date: 2026-11-28
status: active
tags:
  - project
  - hackathon
  - rust
ai-first: true
timeline:
  - fact: "Bootstrapped Rust 2024 workspace and Obsidian knowledge base"
    from: 2026-11-28
    until: present
    learned: 2026-11-28
    source: "[[2026-11-28]]"
---

# Pledge

> **For future agents:** Pledge is our Macathon hackathon project: a private, locally hosted 4B commitment-forecasting model accessible via plain SMS (Vonage Messages API), built in strict idiomatic Rust.

## Core Narrative
- **Problem:** Over-commitment happens in hallways and after calls; cloud LLMs are sycophantic and leak sensitive internal track records.
- **Solution:** Text a single Vonage SMS number before saying yes. Pledge pulls your last 0–5 commitment outcomes, runs a local 4B model, and replies with likelihood, top risks, and constraint-respecting adjustments.

## Key Decisions
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-002 — SMS as the Single Standard via Vonage]]
- [[ADR-003 — Strict Semantic Types and Property Testing]]

## Architecture & Tracking
- [[Workspace Overview]]
- [[Hackathon Board]]
- Model training & eval: `model/training/`, `model/data/`, `model/eval/EVALUATION.md`
- Demo & challenge hub: `DEMO/README.md`, `DEMO/PITCH.md`, `DEMO/CHALLENGES.md`
