---
type: vault-manual
date: 2026-11-28
tags:
  - meta
  - operating-rules
ai-first: true
---

# Pledge Knowledge Base (`_CLAUDE.md`)

> **For future agents:** This vault is the living engineering and storytelling brain for **Pledge** (a private, local-model commitment reality-check over SMS). Read `CRITICAL_FACTS.md` and `index.md` first before making changes.

## Folder Map

- `CRITICAL_FACTS.md` — Always-loaded snapshot of current architecture, stack, and demo status (<150 tokens).
- `index.md` — Complete catalog of vault pages; update whenever a note is created or removed.
- `log.md` — Pointer to per-day operation logs in `Logs/YYYY-MM-DD.md`.
- `Logs/` — Append-only daily operation logs (`**HH:MM** - action | description`).
- `Daily/` — Daily work notes (`YYYY-MM-DD.md`).
- `Boards/` — Kanban boards (`Hackathon Board.md`).
- `Templates/` — Note templates for decisions, dev logs, and daily notes.
- `raw/` — Immutable raw sources (external docs, transcripts, notes). Never edit files in `raw/`.
- `wiki/projects/` — Project overviews (`Pledge.md`).
- `wiki/architecture/` — System and crate architecture notes.
- `wiki/decisions/` — Architecture Decision Records (ADRs).
- `wiki/concepts/` — Synthesized patterns and storytelling angles.

## Operating Rules

1. **AI-first frontmatter** on every note: `type`, `date`, `tags`, `ai-first: true`, plus a 2-sentence `> **For future agents:**` preamble.
2. **Never create in isolation:** New decisions link back to `[[Pledge]]`, `[[index]]`, and today's daily note.
3. **Bi-temporal facts:** Never delete superseded facts; record changes in `timeline:` frontmatter or a `## History` section.
4. **Stay aligned with `AGENTS.md`:** Code rules live in root `AGENTS.md`; architectural rationale lives in `VAULT/wiki/decisions/`.
