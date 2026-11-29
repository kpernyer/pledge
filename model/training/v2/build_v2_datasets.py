#!/usr/bin/env python3
"""Deterministic builder and independent auditor for Pledge v2 commitment-centric datasets.

Starts strictly from existing Distil-generated & human-audited v1 sources:
  - Test sources:
      * model/training/synthetic-test/pilot-1-cleaned/test.jsonl (150 audited rows)
      * model/training/benchmark/v1/test.jsonl (189 rows = 150 pilot + 39 reviewed top-up)
      * model/training/synthetic-test/top-up-1/new.jsonl (for D5 row 167's reviewed in-scope forecast)
  - Train sources:
      * model/training/iteration-1/full-source/train.jsonl (164 teacher-authored scenarios)
      * model/training/iteration-1/smoke-seeded-source/train.jsonl (10 teacher-authored scenarios)

Key guarantees verified by independent post-build audits (separate from transformation regexes):
  1. Promise preservation: Owner/Team field stripping stops at commas and field boundaries and never
     consumes narrative 'Owner: unclear...' clauses; every in-scope row is independently checked
     against its source to confirm visible deliverable text and dependable timing before history.
  2. Zero dollar amounts ($ = 0 across test-v2, train-v2, and valid-v2) and zero leaked persona names.
  3. Independent fixed-date audit: Every fixed/immovable/cutoff/portal-closing/regulatory/audit row
     is checked with an independent stem co-occurrence auditor so no deadline-moving advice survives.
  4. Non-templated ambiguity & independent validation OOS: Validation's 8 clarification cases are
     authored independently (omitted deadlines, concrete dates with vague deliverables, bare effort
     estimates, and open-ended wishes) with zero shared templates or parenthetical hints, and checked
     for n-gram shortcut leakage against test-v2.
"""

from __future__ import annotations

import hashlib
import json
import random
import re
from collections import Counter
from pathlib import Path
from typing import Any

TRAINING_ROOT = Path(__file__).resolve().parents[1]
V2_DIR = Path(__file__).resolve().parent
V2_DATASET_DIR = V2_DIR / "dataset"
BENCH_V2_DIR = TRAINING_ROOT / "benchmark" / "v2"

PERSON_FULL_NAMES = [
    "Priya Raman", "Priya Nair", "Priya Sharma", "Priya N.", "Priya R.",
    "Maria Chen", "Marcus Lee", "Marcus Webb", "Marcus Bell", "Marcus T.",
    "Elena R.", "Daniel Okafor", "Dan Okafor", "Dana Whitfield", "Jordan Lee",
    "Sarah Chen", "Sarah Kim", "Tom Okafor", "Dr. Osei",
]

PERSON_FIRST_NAMES = [
    "Priya", "Sarah", "Elena", "Mira", "Olivia", "Hana", "Mei", "Nora",
    "Naomi", "Amina", "Ines", "Marta", "Leah", "Grace", "Sofia", "Anika",
    "Clara", "Yuna", "Maya", "Rina", "Eva", "Tessa", "Lila", "Nia",
    "Marcus", "Maria", "Dana", "Daniel", "Tomás", "Tom", "Jordan",
    "Miguel", "Felix", "Dev", "Ben", "Dan", "Nadia", "Ravi", "Kenneth", "Hans",
]

TEAM_ALIASES = [
    "Team Delta", "Team Falcon", "Team Aurora", "Team Beta",
    "Team Orion", "Team Cobalt", "Team Gamma",
]

ROLE_PARENS_RE = re.compile(
    r"\s*\((?:individual|owner|account manager|sales engineer|sales rep|product designer|"
    r"product manager|marketing analyst|finance analyst|data analyst|data engineer|"
    r"backend engineer|senior [a-z ]+|staff [a-z ]+|it support lead|qa lead|"
    r"engineering manager|recruiter|office coordinator|logistics coordinator|"
    r"warehouse supervisor|warehouse coordinator|ops coordinator|operations coordinator|"
    r"facilities coordinator|compliance coordinator|compliance officer|"
    r"regulatory affairs specialist|lab technician|field coordinator|clinician)\)",
    flags=re.I,
)

HEADER_LINE_RE = re.compile(
    r"^(?:slack (?:message|handoff)[^\n]*|planning (?:record|note)[^\n]*|handoff(?: note| log)?[^\n]*|"
    r"project tracker entry:?|meeting notes[^\n]*|message thread[^\n]*|email thread[^\n]*|"
    r"from (?:today's|this week's|the) [^\n]*|team channel message:?|"
    r"ops (?:planning|handoff) (?:note|log):?|facilities (?:handoff|planning) [^\n]*|"
    r"site kickoff notes:?|evaluate this (?:team )?commitment(?: proposal)?[.:]?|"
    r"respond with json only[^\n]*)\s*$",
    flags=re.I,
)

NEXT_FIELD_LOOKAHEAD = (
    r"(?=\s*(?:Deliverable|Task|Action|Scope|Deadline|Due|Timing|Duration|"
    r"Budget|Schedule buffer|Buffer|Headcount|Allocation|External dependencies|"
    r"Dependencies|Prerequisites?|Track record|Past (?:outcomes|commitments)|History)\s*:)"
)


def strip_names_in_phrase(text: str) -> str:
    s = text.strip()
    s = ROLE_PARENS_RE.sub("", s)
    s = re.sub(r"\bDr\.\s+[A-Z][a-zÀ-ÿ]+'s\b", "the clinician's", s)
    s = re.sub(r"\bDr\.\s+[A-Z][a-zÀ-ÿ]+\b", "the clinician", s)
    for full in sorted(PERSON_FULL_NAMES, key=len, reverse=True):
        esc = re.escape(full)
        s = re.sub(rf"{esc}'s\b", "the contributor's", s)
        s = re.sub(rf"{esc}(?=\W|$)", "the contributor", s)
    for team in TEAM_ALIASES:
        s = re.sub(rf"\b{re.escape(team)}\b", "the team", s, flags=re.I)
    for name in sorted(PERSON_FIRST_NAMES, key=len, reverse=True):
        esc = re.escape(name)
        s = re.sub(rf"\b{esc}'s\b", "the contributor's", s)
        s = re.sub(rf"\b{esc}\b", "the contributor", s)
    s = re.sub(r"^Have the contributor\s+", "", s, flags=re.I)
    s = re.sub(r"^Ask the contributor to\s+", "", s, flags=re.I)
    s = re.sub(r"\bthe contributor\s+(?:is|was)\s+the only\b", "only one", s, flags=re.I)
    s = re.sub(r"\bfor the contributor\b", "on record", s, flags=re.I)
    s = re.sub(r"\bwith this owner\b", "on record", s, flags=re.I)
    s = re.sub(r"\s{2,}", " ", s).strip()
    if s and s[0].islower():
        s = s[0].upper() + s[1:]
    return s


def clean_commitment_input(raw_text: str) -> str:
    lines = []
    for line in raw_text.splitlines():
        stripped = line.strip()
        if not stripped:
            lines.append("")
            continue
        if len(stripped) <= 95 and stripped.endswith(":") and HEADER_LINE_RE.match(stripped):
            continue
        # Only drop standalone Owner/Team lines that do NOT contain another field or narrative clause
        if (
            len(stripped) <= 65
            and re.match(r"^(?:Proposed )?(?:Owner|Team)\s*:\s*[^,.;:\n]+[.]?$", stripped, flags=re.I)
            and not re.search(r"\b(?:unclear|mentioned|suggested|assigned|deliverable|deadline)\b", stripped, flags=re.I)
        ):
            continue
        lines.append(stripped)
    text = "\n".join(lines).strip()

    # Strip inline chat/email header prefixes like "Email thread — legal ops: "
    text = re.sub(
        r"^(?:Email thread|Message thread|Slack (?:message|handoff)|Ops handoff log|Draft assignment|Action)\s*(?:[—\-][^\n:]*)?:\s*",
        "",
        text,
        flags=re.I,
    )

    # Strip leading prompt wrappers
    text = re.sub(
        r"^(?:Evaluate this (?:team )?commitment(?: proposal)?[.:]\s*|"
        r"Proposed commitment:\s*|Commitment under review:\s*|New commitment:\s*|"
        r"Proposal:\s*(?:Individual|Team(?: project)?) commitment\s*[—\-:]\s*|"
        r"Proposal:\s*Team project\s*[—\-:]\s*|Proposal:\s*|"
        r"Team commitment:\s*|Individual commitment:\s*|Commitment:\s*|"
        r"Situation:\s*|Input:\s*|Request:\s*)+",
        "",
        text,
        flags=re.I,
    )

    text = ROLE_PARENS_RE.sub("", text)

    # Handle "Owner: unclear..." narrative prefixes WITHOUT deleting the rest of the sentence!
    text = re.sub(
        r"^(?:Proposed )?Owner\s*:\s*(?:unclear|unspecified)\s*(?:[,—\-]\s*(?:listed only as\s*'[^']*'[.,]?\s*)?)?",
        "",
        text,
        flags=re.I,
    )

    # Remove bounded Owner / Team fields, stopping strictly at comma, semicolon, newline, or next field!
    text = re.sub(
        r"\bHi\s+[A-Z][a-zÀ-ÿ]+\s*[—\-:,]\s*could you\s+",
        "Deliverable: ",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"\bOwner is\s+[A-Z][a-zÀ-ÿ]+(?:\s+[A-Z][a-z.]+)?,\s*",
        "",
        text,
    )
    text = re.sub(
        r",\s*owner is\s+[A-Z][a-zÀ-ÿ]+(?:\s+[A-Z][a-z.]+)?,",
        ",",
        text,
    )
    # Handle initials like "Owner: Elena R." or "Owner: Priya N." before general delimiter match
    text = re.sub(
        rf"(?:Proposed )?Owner\s*:\s*[A-Z][a-zÀ-ÿ]+\s+[A-Z]\.(?:,\s*[A-Za-z ]+)?\s*(?:[,;.]\s*|{NEXT_FIELD_LOOKAHEAD})",
        "",
        text,
    )
    text = re.sub(
        rf"(?:Proposed )?Owner\s*:\s*[^,.;:\n]{{1,50}}?\s*(?:[,;.]\s*|{NEXT_FIELD_LOOKAHEAD})",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(
        rf"\bTeam\s*:\s*[^,.;:\n]{{1,50}}?\s*(?:[,;.]\s*|{NEXT_FIELD_LOOKAHEAD})",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(r"^(?:Team project)\s*[.,—\-:]\s*", "", text, flags=re.I)
    text = re.sub(r"\bNo team context given[.;]?\s*", "", text, flags=re.I)
    text = re.sub(r",\s*no owner assigned\b", "", text, flags=re.I)
    text = re.sub(r",\s*owner,\s*or deadline\b", " or deadline", text, flags=re.I)

    # Remove ALL raw dollar budget phrases ($180k, with a budget of $180,000, $40k over budget, etc.)
    text = re.sub(r"\bBudget\s*:\s*\$[0-9,.]+[kKmM]?[.;,]?\s*", "", text, flags=re.I)
    text = re.sub(r"\s*with a budget of \$[0-9,.]+[kKmM]?,", ",", text, flags=re.I)
    text = re.sub(r"\s*with a budget of \$[0-9,.]+[kKmM]?\b", "", text, flags=re.I)
    text = re.sub(r",?\s*budget\s+(?:of\s+)?\$[0-9,.]+[kKmM]?\b", "", text, flags=re.I)
    text = re.sub(r"\s*with a \$[0-9,.]+[kKmM]? budget\b", "", text, flags=re.I)
    text = re.sub(r",?\s*\$[0-9,.]+[kKmM]? budget\b", "", text, flags=re.I)
    text = re.sub(r",?\s*\$[0-9,.]+[kKmM]?\s+(?:over|under)\s+budget\b", "", text, flags=re.I)
    text = re.sub(r"\$[0-9,.]+[kKmM]?\s+", "", text)

    # Prune pure vanity headcount when no shared-staff qualification is attached
    text = re.sub(
        r"\bHeadcount\s*:\s*\d+\s*(?:engineers|people|developers|staff|dedicated)?(?:,\s*all dedicated)?[.;]\s*",
        "",
        text,
        flags=re.I,
    )

    # Rewrite speech-act / acceptance lead-ins into direct commitment descriptions
    text = re.sub(
        r"^(?:The\s+[A-Za-z ]+team(?:\s*\([^)]*\))?|Our\s+[A-Za-z ,]+Team[^.]*?|"
        r"[A-Za-z ]+Team|A\s+\d+-person\s+[a-z ]+team|"
        r"[A-Z][a-zÀ-ÿ]+(?:\s+[A-Z][a-z.]+)?(?:,\s*a\s+[a-z ]+,)?)\s+"
        r"(?:has\s+(?:formally\s+)?(?:accepted|committed\s+to)\s+(?:a\s+request(?:\s+from\s+[a-z ]+)?\s+to\s+|the\s+(?:task|commitment)\s+(?:to|of)\s+)?|"
        r"accepted\s+(?:a\s+request|the\s+commitment)\s+to\s+|"
        r"has\s+agreed\s+to\s+|commits\s+to\s+|will\s+|is\s+asked\s+to\s+|needs\s+)",
        "Deliverable: ",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"^(?:Action item|Handoff(?: request)?|Task|Deliverable|Action)\s*:\s*"
        r"[A-Z][a-zÀ-ÿ]+(?:\s+[A-Z][a-z.]+)?\s+to\s+",
        "Deliverable: ",
        text,
    )
    text = re.sub(
        r"^[A-Z][a-zÀ-ÿ]+(?:\s+[A-Z][a-z.]+)?\s+to\s+(?=[a-z])",
        "Deliverable: ",
        text,
    )

    # Remove explicit "He/She accepted the request." filler sentences
    text = re.sub(
        r"\s*\b(?:He|She|They)\s+(?:has\s+|have\s+)?accepted\s+the\s+(?:request|task|assignment)[.]",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(r"\s*Respond with JSON only[^\n]*$", "", text, flags=re.I)

    def _degerund(m: re.Match[str]) -> str:
        verb = m.group(1).lower()
        mapping = {
            "emailing": "Email", "delivering": "Deliver", "sending": "Send",
            "updating": "Update", "publishing": "Publish", "drafting": "Draft",
            "migrating": "Migrate", "shipping": "Ship", "completing": "Complete",
        }
        return "Deliverable: " + mapping.get(verb, verb.capitalize())

    text = re.sub(
        r"Deliverable:\s+(emailing|delivering|sending|updating|publishing|drafting|migrating|shipping|completing)\b",
        _degerund,
        text,
        flags=re.I,
    )

    # Strip remaining persona names in body & history
    text = re.sub(r"\bDr\.\s+[A-Z][a-zÀ-ÿ]+'s\b", "the clinician's", text)
    text = re.sub(r"\bDr\.\s+[A-Z][a-zÀ-ÿ]+\b", "the clinician", text)
    for full in sorted(PERSON_FULL_NAMES, key=len, reverse=True):
        esc = re.escape(full)
        text = re.sub(rf"{esc}'s\b", "prior", text)
        text = re.sub(rf"{esc}(?=\W|$)", "the assignee", text)
    for team in TEAM_ALIASES:
        text = re.sub(rf"\b{re.escape(team)}\b", "the team", text, flags=re.I)
    for name in sorted(PERSON_FIRST_NAMES, key=len, reverse=True):
        esc = re.escape(name)
        text = re.sub(rf"\b{esc}'s\b", "prior", text)
        text = re.sub(rf"\b{esc}\b", "the assignee", text)

    # Clean wording artifacts from de-identification & convert leading polite request questions into deliverables
    text = re.sub(
        r'^(?:the assignee\s+asked:\s*)?"?(?:(?:hi|hey)\s+)?(?:the assignee\s*[:,\-—]\s*)?'
        r'(?:for\s+([^,]+),\s*)?(?:can|could|will|would)\s+you\s+'
        r'(?:take\s+(?:over|ownership\s+of)\s+|own\s+|handle\s+)?([^?]+)\?',
        lambda m: (
            (f"For {m.group(1)}, " if m.group(1) else "Deliverable: ")
            + m.group(2).strip().rstrip(".")
            + "."
        ),
        text,
        count=1,
        flags=re.I,
    )
    text = re.sub(r'^"?(?:the assignee\s*[:,\-—]\s*)(?:we need\s+)?', "Deliverable: ", text, count=1, flags=re.I)
    text = re.sub(r"^(?:the assignee\s+to\s+)", "Deliverable: ", text, count=1, flags=re.I)
    text = re.sub(r"^(?:the assignee\s+is\s+asked\s+to\s+)", "Deliverable: ", text, count=1, flags=re.I)
    text = re.sub(r"^(?:the assignee\s+needs\s+)", "Deliverable: ", text, count=1, flags=re.I)
    # Convert mid-text "Can you own this and deliver by Friday EOD...?" -> "Deliver by Friday EOD...."
    text = re.sub(
        r"\bCan you own this and\s+([^?]+)\?",
        lambda m: m.group(1).strip().capitalize() + ".",
        text,
        flags=re.I,
    )
    # Remove ONLY short bare trailing confirmation tags that carry no sole deadline
    text = re.sub(
        r"\n*\s*(?:the assignee\s*[—\-:,]\s*)?(?:can|could)\s+you\s+"
        r"(?:own\s+this|take\s+this\s+on(?:\s+and\s+have\s+the\s+plan\s+circulated\s+by\s+Friday)?|"
        r"own\s+this,\s*the\s+assignee|own\s+this\s+and\s+commit\s+to\s+Friday)\?\s*",
        " ",
        text,
        flags=re.I,
    )
    text = re.sub(r",\s*the assignee\?", "?", text, flags=re.I)
    text = re.sub(r"\bfor the assignee\b", "on record", text, flags=re.I)
    text = re.sub(r"\bwith this owner\b", "on record", text, flags=re.I)
    text = re.sub(r"\bthe assignee said,\s*", "", text, flags=re.I)
    text = re.sub(r"\bthe assignee mentioned in the hallway[.]?", "", text, flags=re.I)
    text = re.sub(
        r"A manager assigned the assignee a task in the project tracker:\s*",
        "Deliverable: ",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"the assignee hasn't responded to the assignment yet,?\s*(?:and\s*)?",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"the assignee was assigned (?:the task of |to )?",
        "Deliverable: ",
        text,
        flags=re.I,
    )
    text = re.sub(
        r",?\s*but (?:she|he|they) hasn't responded yet[.]?",
        ".",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"I asked the assignee to ([^.]+)\.\s*He hasn't said yes yet, but he mentioned he'd probably get to it\s+",
        r"Deliverable: \1. Timing: ",
        text,
        flags=re.I,
    )

    text = text.strip().lstrip(".,;:- \t")
    if text.startswith('"') and text.endswith('"') and text.count('"') == 2:
        text = text[1:-1].rstrip(",").strip()
        if not text.endswith((".", "?", "!")):
            text += "."
    if text.startswith("'") and text.count("'") == 1:
        text = text.lstrip("' ")
    if text.startswith('"') and text.count('"') % 2 == 1:
        text = text.lstrip('" ')
    text = re.sub(r"\s+([.,;:])", r"\1", text)
    text = re.sub(
        r"Deliverable:\s+([a-z])",
        lambda m: "Deliverable: " + m.group(1).upper(),
        text,
    )
    text = re.sub(r"[ \t]{2,}", " ", text)
    text = re.sub(r"\n{3,}", "\n\n", text).strip()
    if text and text[0].islower():
        text = text[0].upper() + text[1:]
    return text


FIXED_CONSTRAINT_RE = re.compile(
    r"\bimmovable\b|\bcannot move\b|\bcan't move\b|\bfixed\b|\bhard (?:launch|cutoff|date)\b|"
    r"\bno extensions\b|\bcloses\b|\balready booked\b|\blease\b|"
    r"\b(?:regulatory|regulator|insurer|city|state|county|sponsor|audit|contractual|app store|investor day|black friday)\b",
    flags=re.I,
)

MOVE_CLAUSE_RE = re.compile(
    r"\b(?:extension|extensions|extend|extended)\b|"
    r"\b(?:renegotiate|reset|revise|revised|reschedule|postpone)\b[^,.;]*(?:date|deadline|window|filing|delivery|lock|cutoff|submission|launch|release)\b|"
    r"\bnegotiate\s+(?:a\s+|an\s+)?(?:new|later|revised|extended)\b|"
    r"\bpropose\s+a\s+revised\s+deadline\b|"
    r"\brequest\s+a\s+revised\s+date\b|"
    r"\bmove\s+the\s+(?:deadline|date|release|cutoff|launch|submission|committee|checklist|filing|lock)\b|"
    r"\b(?:move|push|delay|defer|shift)\s+(?:delivery|the\s+[a-z ]+)\s+to\s+(?:on or after|after|a later|early|mid-|next)\b|"
    r"\blate-filing\s+(?:grace|accommodation)\b|"
    r"\bprovisional\s+filing\s+extension\b|"
    r"\bdecouple\s+the\s+launch\s+event\b",
    flags=re.I,
)


def repair_fixed_date_adjustment(adj: str) -> str | None:
    """Strips or rewrites any adjustment clause that proposes moving a fixed/external cutoff."""
    if not MOVE_CLAUSE_RE.search(adj):
        return adj

    # Split compound "X or Y" / "X; otherwise Y" suggestions and retain only non-date-moving parts
    parts = re.split(r"\s*,?\s*\bor\b\s*|\s*;\s*otherwise\s*", adj, flags=re.I)
    kept = []
    for p in parts:
        p_clean = re.sub(r"^(?:Escalate(?:\s+now)?\s+to\s+either\s+|Either\s+)", "", p.strip(), flags=re.I)
        if p_clean and not MOVE_CLAUSE_RE.search(p_clean):
            # Make sure fragment starts with an actionable verb/capital
            if re.match(r"^(?:agree|negotiate|obtain|have|ask|request|secure|send|split|deliver|stage|complete|document|flag)\b", p_clean, flags=re.I):
                kept.append(p_clean)
            elif len(p_clean) >= 22 and not p_clean.lower().startswith(("after ", "on or after ", "early ", "mid-")):
                kept.append(p_clean)

    if kept:
        joined = kept[0].strip(" ,;.")
        return joined[0].upper() + joined[1:]
    return None


def clean_oos_forecast(user_text: str) -> dict[str, Any]:
    """Ensures out_of_scope cites ONLY missing/vague deliverable or timing (never owner/acceptance)."""
    low_u = user_text.lower()
    is_personal = any(w in low_u for w in ["water the plants", "birthday message", "errand"])
    has_concrete_date = bool(
        re.search(
            r"\b(?:by|before|target date:|deadline:|due:)\s*(?:end of (?:day|q[1-4])|(?:monday|tuesday|wednesday|thursday|friday)|"
            r"(?:march|april|may|june|july|august|september|october|november|december)\s+\d+|\d+\s+weeks?\s+from)",
            low_u,
        )
    )
    has_unanchored_duration = bool(
        re.search(r"\b(?:duration|estimated effort)\s*:\s*\d+\s*(?:business\s+)?(?:weeks?|months?|days?)\b|\b\d+[- ]week\b", low_u)
        and not has_concrete_date
    )
    has_vague_deliv = is_personal or any(
        w in low_u
        for w in [
            "think about", "look into", "try to", "more data-driven", "more collaborative",
            "more transparent", "more customer-focused", "improve morale", "improve team morale",
            "brand awareness somehow", "make the funnel better", "make the website nicer",
            "making the documentation better", "explore whether", "collaborate better",
            "more proactive", "more reliable", "generally improve", "tighten up", "ought to rethink",
            "no deliverable", "no specific deliverable",
        ]
    )

    if is_personal:
        risks = ["Input describes personal errands rather than a trackable work deliverable with a deadline"]
        adjs = ["State a concrete work deliverable and the exact target deadline to evaluate"]
    elif has_vague_deliv and has_concrete_date:
        risks = ["Deliverable is open-ended and lacks observable completion criteria despite having a target date"]
        adjs = ["What specific, verifiable output counts as done by the stated date?"]
    elif has_unanchored_duration and not has_vague_deliv:
        risks = ["Effort duration is given without a start date or target delivery deadline"]
        adjs = ["What specific target delivery date (or anchored start date) applies to this deliverable?"]
    elif has_vague_deliv:
        risks = [
            "No concrete, observable deliverable or completion criteria defined",
            "No specific target deadline that stakeholders can rely on",
        ]
        adjs = ["What specific, measurable deliverable is being proposed, and what is the exact target deadline?"]
    else:
        risks = ["Dependable target deadline is missing or too vague to rely on"]
        adjs = ["What exact date and cutoff time applies to this deliverable?"]

    return {
        "success_likelihood": "out_of_scope",
        "primary_risks": risks,
        "recommended_adjustments": adjs,
    }


def clean_in_scope_forecast(user_text: str, raw_forecast: dict[str, Any]) -> dict[str, Any]:
    lbl = raw_forecast["success_likelihood"]
    assert lbl in ("high", "medium", "low"), f"Unexpected in-scope label: {lbl}"

    risks = []
    for r in raw_forecast.get("primary_risks", []):
        cr = strip_names_in_phrase(r)
        if cr and cr not in risks:
            risks.append(cr)
    risks = risks[:3]

    if lbl == "high":
        return {
            "success_likelihood": "high",
            "primary_risks": risks,
            "recommended_adjustments": [],
        }

    has_fixed_constraint = bool(FIXED_CONSTRAINT_RE.search(user_text))
    adjs = []
    for a in raw_forecast.get("recommended_adjustments", []):
        ca = strip_names_in_phrase(a)
        if has_fixed_constraint:
            repaired = repair_fixed_date_adjustment(ca)
            if repaired is None:
                continue
            ca = repaired
        if ca and ca not in adjs:
            adjs.append(ca)
    adjs = adjs[:3]

    if not adjs:
        if has_fixed_constraint:
            adjs = [
                "Escalate immediately to clear blocking prerequisites ahead of the fixed cutoff and narrow initial delivery to mandatory scope"
            ]
        else:
            adjs = [
                "Add explicit schedule buffer and confirm all upstream prerequisites before locking the target date"
            ]

    return {
        "success_likelihood": lbl,
        "primary_risks": risks,
        "recommended_adjustments": adjs,
    }


def make_matched_duration_vs_due_pair(
    clean_user: str,
    clean_forecast: dict[str, Any],
    idx: int,
) -> tuple[tuple[str, dict[str, Any]], tuple[str, dict[str, Any]]] | None:
    """Builds a minimal-contrast pair on scenarios without calendar-locked dependency dates:
      - Anchored side   : 'Due N weeks from today.' / 'Deadline: N weeks from now.' -> feasibility band
      - Unanchored side : 'Estimated effort: N weeks.' / 'Duration: N weeks.'      -> out_of_scope timing question
    Returns None if the scenario's risks or prerequisites depend on specific calendar dates (e.g. 'March 18').
    """
    head, tail = strip_timing_naturally(clean_user)
    month_re = re.compile(
        r"\b(?:January|February|March|April|May|June|July|August|September|October|November|December)\s+\d+\b",
        flags=re.I,
    )
    risks_adjs_text = " ".join(clean_forecast["primary_risks"] + clean_forecast["recommended_adjustments"])
    if month_re.search(tail) or month_re.search(risks_adjs_text):
        return None

    spans = [
        ("2 weeks", "Due 2 weeks from today.", "Estimated effort: 2 weeks."),
        ("3 weeks", "Deadline: 3 weeks from today.", "Duration: 3 weeks."),
        ("4 weeks", "Due 4 weeks from today.", "Estimated effort: 4 weeks."),
        ("6 weeks", "Deadline: 6 weeks from now.", "Duration: 6 weeks."),
        ("8 weeks", "Due 8 weeks from today.", "Duration: 8 weeks."),
        ("10 business days", "Due 10 business days from today.", "Estimated effort: 10 business days."),
        ("12 weeks", "Due 12 weeks from today.", "Estimated effort: 12 weeks."),
    ]
    _, anchored_clause, unanchored_clause = spans[idx % len(spans)]

    anchored_u = f"{head}. {anchored_clause} {tail}".strip()
    unanchored_u = f"{head}. {unanchored_clause} {tail}".strip()
    return (anchored_u, clean_forecast), (unanchored_u, clean_oos_forecast(unanchored_u))


def strip_timing_naturally(clean_user: str) -> tuple[str, str]:
    """Splits a cleaned scenario into (deliverable_clause_without_dates, rest_of_context)."""
    parts = re.split(
        r"(?=\b(?:Prerequisites?|Dependencies|Dependency|History|Track record|Past (?:outcomes|commitments)|Capacity|Staffing|Current status|Quality bar)\s*:)",
        clean_user,
        maxsplit=1,
    )
    head = parts[0]
    tail = parts[1] if len(parts) > 1 else ""

    # Remove explicit Due/Deadline/Delivery sentences from head and tail
    def _scrub_dates(s: str) -> str:
        s = re.sub(r"\b(?:Due|Deadline|Delivery)\s*:\s*[^.\n]+[.]?", "", s, flags=re.I)
        s = re.sub(
            r"\b(?: Must be submitted|The filing must be submitted|Deck due to me)[^.\n]+[.]?",
            "",
            s,
            flags=re.I,
        )
        s = re.sub(
            r",?\s*\b(?:by|before|for)\s+(?:the\s+[a-z ]+\s+on\s+)?(?:end of day\s+)?(?:Monday|Tuesday|Wednesday|Thursday|Friday)?\s*,?\s*"
            r"(?:March|April|May|June|July|August|September|October|November|December)\s+\d+(?:,\s*\d+\s*(?:am|pm))?[^.,;\n]*",
            "",
            s,
            flags=re.I,
        )
        s = re.sub(
            r",?\s*\bby\s+(?:end of day\s+)?(?:Monday|Tuesday|Wednesday|Thursday|Friday)\b[^.,;\n]*",
            "",
            s,
            flags=re.I,
        )
        return re.sub(r"\s{2,}", " ", s).strip(" ,;.")

    head_clean = _scrub_dates(head)
    # Also remove any stray Due:/Deadline: inside tail while keeping prerequisites/history intact
    tail_clean = re.sub(r"\b(?:Due|Deadline|Delivery)\s*:\s*[^.\n]+[.]?\s*", "", tail, flags=re.I).strip()
    return head_clean, tail_clean


def make_train_oos_counterfactual(clean_user: str, mode: str, idx: int, rng: random.Random) -> tuple[str, dict[str, Any]]:
    """Builds natural training OOS examples WITHOUT meta-hints like '(no target deadline assigned)'."""
    head, tail = strip_timing_naturally(clean_user)

    if mode == "omitted_deadline":
        # Simply omit the deadline entirely — just like a real user forgetting to include 'by when'
        mutated = f"{head}. {tail}".strip() if tail else f"{head}."
        return mutated, clean_oos_forecast(mutated)

    if mode == "bare_duration":
        efforts = [
            "Duration: 2 weeks.", "Duration: 3 weeks.", "Duration: 4 weeks.",
            "Estimated effort: 10 business days.", "Duration: 6 weeks.",
            "Estimated effort: 3 weeks.", "Duration: 2 months.",
        ]
        eff = efforts[idx % len(efforts)]
        mutated = f"{head}. {eff} {tail}".strip()
        return mutated, clean_oos_forecast(mutated)

    if mode == "vague_timing":
        vague_clauses = [
            "Deadline: sometime next week.",
            "Timing: around mid-quarter if bandwidth holds.",
            "Due: ideally early next month.",
            "Deadline: roughly end of next quarter.",
            "Timing: once current sprint work settles down.",
            "Due: sometime before the next steering review.",
            "Timing: hopefully within the next few weeks.",
            "Deadline: later this month, tentatively.",
            "Due: whenever the upstream queue clears.",
            "Timing: aiming to get to it sometime this quarter.",
            "Deadline: next month or so.",
            "Timing: before the fall audit cycle.",
        ]
        vc = vague_clauses[idx % len(vague_clauses)]
        mutated = f"{head}. {vc} {tail}".strip()
        return mutated, clean_oos_forecast(mutated)

    # mode == "date_with_vague_deliverable" or "open_wish"
    topic = re.sub(r"^(?:Deliverable|Task|Scope)\s*:\s*", "", head, flags=re.I)
    nouns = re.sub(
        r"^(?:File|Submit|Draft|Build|Produce|Update|Complete|Run|Prepare|Send|Upload|Coordinate|Reorganize|Compile|Publish|Deliver|Author|Translate)\s+(?:the\s+|all\s+)?",
        "",
        topic,
        flags=re.I,
    )
    nouns = nouns.split("—")[0].split(":")[0].split(",")[0].strip(" ,;.")

    if idx % 2 == 0:
        dates = [
            "By Friday April 18", "Deadline: May 30", "By end of Q2 (June 30)",
            "Target date: Friday March 28", "Before Monday June 9", "By Thursday May 15",
        ]
        dt = dates[(idx // 2) % len(dates)]
        wishes = [
            f"{dt}, make {nouns} more reliable across teams.",
            f"Deliverable: Be more proactive and thorough around {nouns}. {dt}.",
            f"{dt}: generally tighten up handoffs around {nouns}.",
            f"Deliverable: Improve overall quality and responsiveness on {nouns} by {dt.lower().replace('deadline: ', '').replace('target date: ', '')}.",
        ]
        mutated = wishes[(idx // 2) % len(wishes)]
        return mutated, clean_oos_forecast(mutated)

    open_wishes = [
        f"We should probably think about improving {nouns} sometime this year.",
        f"Someone ought to look into better ways of handling {nouns} going forward.",
        f"Let's try to be more consistent about {nouns} over the next couple of quarters.",
        f"Explore whether we can simplify {nouns} someday.",
    ]
    mutated = open_wishes[(idx // 2) % len(open_wishes)]
    return mutated, clean_oos_forecast(mutated)


def build_independent_validation_ambiguities() -> list[tuple[str, dict[str, Any]]]:
    """8 hand-authored validation clarification cases with zero shared phrasing/templates from train.

    Covers:
      - 3 cards that simply omit any due date / timing
      - 3 cards that supply a concrete date while leaving the deliverable non-observable
      - 1 card with a bare duration and no start/end anchor
      - 1 casual organizational wish
    """
    cases = [
        # 1. Simply omits deadline
        (
            "Deliverable: Export the reconciled Q1 European VAT transaction ledger as a signed CSV and upload it to the external tax advisor's SFTP dropbox. Prerequisites: March bank feed reconciliation finished yesterday and SFTP credentials were verified this morning. Past outcomes: Q4 and Q3 VAT exports were both delivered cleanly on the first pass.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["No target delivery date or cutoff time is stated for the VAT ledger upload"],
                "recommended_adjustments": ["By what exact date and time does the external tax advisor need the signed Q1 VAT CSV uploaded?"],
            },
        ),
        # 2. Simply omits deadline
        (
            "Deliverable: Replace the deprecated webhook signature verifier across all three checkout worker services and pass the staging replay suite. Dependencies: security team published the v2 HMAC test vectors on Tuesday. Track record: (1) Auth token rotation shipped 1 day early; (2) Webhook retry queue slipped 4 days due to staging environment contention.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["No target completion date is provided for the webhook verifier rollout"],
                "recommended_adjustments": ["What specific target date applies to deploying the updated verifier and passing staging replay?"],
            },
        ),
        # 3. Simply omits deadline
        (
            "Deliverable: Email the redlined master services agreement and updated security questionnaire answers to Northwind Procurement. Prerequisites: commercial terms are approved, InfoSec signed off on all 28 questionnaire items this morning.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["Missing target send date for the redlined MSA and security questionnaire"],
                "recommended_adjustments": ["When does Northwind Procurement need the redlined agreement and questionnaire sent by?"],
            },
        ),
        # 4. Concrete date, vague deliverable
        (
            "Deliverable: Make cross-shift warehouse handoffs smoother and less error-prone. Deadline: Friday, May 22. Track record: (1) Barcode scanner rollout finished on time; (2) Cycle-count SOP update delivered 2 days late.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["'Make cross-shift warehouse handoffs smoother' is not an observable deliverable with clear done criteria"],
                "recommended_adjustments": ["What concrete artifact or measurable operational change counts as completing this by May 22?"],
            },
        ),
        # 5. Concrete date, vague deliverable
        (
            "By Tuesday, June 16, level up customer support triage quality for enterprise tickets. Capacity: two support leads available at 50% allocation.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["'Level up customer support triage quality' lacks a specific, verifiable deliverable"],
                "recommended_adjustments": ["What concrete output (such as a revised routing rubric, SLA target, or audited ticket batch) is promised for June 16?"],
            },
        ),
        # 6. Concrete date, vague deliverable
        (
            "Deliverable: Be much more disciplined about post-incident follow-through across platform services by end of Q3 (September 30). Past outcomes: two reliability tooling tasks shipped on schedule last quarter.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["Commitment describes an ongoing behavioral aspiration rather than an observable deliverable"],
                "recommended_adjustments": ["What specific, verifiable deliverable will be completed by September 30?"],
            },
        ),
        # 7. Bare duration without anchor or due date
        (
            "Deliverable: Decommission the legacy Redis session cluster and cut all production read/write traffic over to the new cluster with zero session drops. Duration: 5 weeks. Schedule buffer: 1 week. Allocation rate: 80% dedicated. External dependencies: none.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": ["States a 5-week duration without a start date or target cutover deadline"],
                "recommended_adjustments": ["What target cutover date (or start date for the 5-week window) applies to decommissioning the cluster?"],
            },
        ),
        # 8. Casual wish
        (
            "Honestly we ought to rethink how engineering and product share release notes before customers hear about changes from sales.",
            {
                "success_likelihood": "out_of_scope",
                "primary_risks": [
                    "No concrete deliverable is proposed",
                    "No target deadline is stated",
                ],
                "recommended_adjustments": ["What specific release-notes change is being proposed, and by what target date?"],
            },
        ),
    ]
    return cases


# =============================================================================
# Independent Post-Build Audits (separate logic from cleaning & repair functions)
# =============================================================================

def audit_promise_preserved(orig_user: str, clean_user: str, label: str) -> None:
    """Independently verifies that cleaning never stripped the deliverable or timing from a scored case."""
    assert "$" not in clean_user, f"Dollar amount survived cleaning: {clean_user!r}"
    assert not clean_user.startswith((".", ",", ";", ":")), f"Leading punctuation artifact: {clean_user!r}"
    assert not (clean_user.startswith("'") and clean_user.count("'") < 2), f"Unbalanced single quote: {clean_user!r}"
    assert not (clean_user.startswith('"') and clean_user.count('"') < 2), f"Unbalanced double quote: {clean_user!r}"

    if label == "out_of_scope":
        assert len(clean_user) >= 35, f"OOS input over-trimmed ({len(clean_user)} chars): {clean_user!r} (orig={orig_user!r})"
        return

    # Split BEFORE any history / track record section so history dates never masquerade as the commitment!
    head = re.split(r"\b(?:Track record|Past (?:outcomes|commitments)|History)\s*:", clean_user, maxsplit=1, flags=re.I)[0].strip()
    head_words = re.findall(r"[A-Za-z0-9]+", head)
    assert len(head_words) >= 7, (
        f"In-scope ({label}) lost its commitment head ({len(head_words)} words): head={head!r} | full={clean_user!r} | orig={orig_user!r}"
    )

    # Verify dependable timing exists inside the current commitment (outside History/Past outcomes)
    non_history = re.split(r"\b(?:Track record|Past (?:outcomes|commitments)|History)\s*:", clean_user, maxsplit=1, flags=re.I)[0]
    has_timing = bool(
        re.search(
            r"\b(?:deadline|due|delivery)\s*(?::|is\b)|"
            r"\b(?:monday|tuesday|wednesday|thursday|friday|tomorrow|today|black friday|investor day)\b|"
            r"\b(?:january|february|march|april|may|june|july|august|september|october|november|december)\s+\d+\b|"
            r"\bend\s+of\s+(?:this\s+|next\s+)?(?:month|quarter|week|sprint|year|q[1-4])\b|"
            r"\b(?:by\s+)?(?:end\s+of\s+q[1-4]|q[1-4]\s+end)\b|"
            r"\b(?:by|within)\s+(?:next\s+\w+|\d+\s*(?:hours?|business\s+days?|days?|weeks?|months?))\b|"
            r"\b(?:in|within)\s+\d+\s+(?:days?|weeks?|months?)\b|"
            r"\b\d+\s+(?:days?|weeks?|months?)\s+(?:from\s+(?:today|now)|out)\b|"
            r"\bfixed\s+(?:immovable\s+)?(?:launch\s+)?date\b|"
            r"\baiming\s+(?:to|for)\b.*\bcount\s+on\b",
            non_history,
            flags=re.I,
        )
    )
    assert has_timing, f"In-scope ({label}) missing visible timing in non-history text: {non_history!r}"


def independent_fixed_date_audit(user_text: str, forecast: dict[str, Any]) -> None:
    """Independent stem co-occurrence check ensuring fixed/cutoff rows never suggest moving dates."""
    if forecast["success_likelihood"] not in ("medium", "low"):
        return

    u_low = user_text.lower()
    # Trigger on explicit rigidity OR external portal/regulator/audit/event cutoffs
    rigid_cues = (
        "immovable", "cannot move", "can't move", "fixed", "hard launch", "hard cutoff",
        "no extensions", "closes", "cutoff", "regulator", "regulatory", "insurer",
        "state portal", "city portal", "esubmitter", "sponsor portal", "app store feature slot",
        "already booked", "investor day", "black friday", "lease on the old floor ends",
    )
    if not any(c in u_low for c in rigid_cues):
        return

    move_stems = (
        "extend", "extension", "renegotiat", "reschedul", "postpon",
        "delay the", "delay filing", "delay submission", "push back",
        "later date", "revised date", "revised filing", "revised deadline",
        "new deadline", "new submission", "move the ", "reset the ", "grace period",
        "late-filing grace", "late-filing accommodation", "decouple the launch", "on or after",
    )
    date_nouns = (
        "date", "deadline", "window", "cutoff", "filing", "submission",
        "release", "launch", "lock", "committee", "grace", "extension", "extensions",
    )

    for adj in forecast["recommended_adjustments"]:
        al = adj.lower()
        # Allow explicitly deferring SECONDARY/NON-CRITICAL features or concurrent other projects
        for stem in move_stems:
            if stem in al and any(dn in al for dn in date_nouns):
                raise AssertionError(
                    f"Independent fixed-date audit failed!\n  ADJ : {adj}\n  USER: {user_text[:240]}"
                )


def audit_no_wording_shortcut(
    train_rows: list[dict[str, Any]],
    valid_rows: list[dict[str, Any]],
    test_rows: list[dict[str, Any]],
) -> dict[str, Any]:
    """Verifies that no small set of builder phrases trivially identifies valid OOS while missing test OOS."""
    def get_ngrams(text: str, n: int = 3) -> set[str]:
        toks = re.findall(r"[a-z0-9']+", text.lower())
        return {" ".join(toks[i : i + n]) for i in range(max(0, len(toks) - n + 1))}

    train_oos = [r["messages"][1]["content"] for r in train_rows if json.loads(r["messages"][2]["content"])["success_likelihood"] == "out_of_scope"]
    train_in = [r["messages"][1]["content"] for r in train_rows if json.loads(r["messages"][2]["content"])["success_likelihood"] != "out_of_scope"]
    valid_oos = [r["messages"][1]["content"] for r in valid_rows if json.loads(r["messages"][2]["content"])["success_likelihood"] == "out_of_scope"]
    test_oos = [r["messages"][1]["content"] for r in test_rows if json.loads(r["messages"][2]["content"])["success_likelihood"] == "out_of_scope"]

    in_trigrams = set().union(*(get_ngrams(t) for t in train_in))
    oos_only_counts = Counter()
    for t in train_oos:
        for ng in get_ngrams(t) - in_trigrams:
            oos_only_counts[ng] += 1

    top13 = [ng for ng, _ in oos_only_counts.most_common(13)]
    train_hits = sum(any(ng in " ".join(re.findall(r"[a-z0-9']+", t.lower())) for ng in top13) for t in train_oos)
    valid_hits = sum(any(ng in " ".join(re.findall(r"[a-z0-9']+", t.lower())) for ng in top13) for t in valid_oos)
    test_hits = sum(any(ng in " ".join(re.findall(r"[a-z0-9']+", t.lower())) for ng in top13) for t in test_oos)

    # Ensure top 13 OOS-only trigrams in train do NOT cover >=50% of valid OOS!
    assert valid_hits <= 2, (
        f"Validation OOS still leaks training phrases ({valid_hits}/{len(valid_oos)} matched top-13: {top13})"
    )
    return {
        "top13_train_oos_trigrams_train_recall": f"{train_hits}/{len(train_oos)}",
        "top13_train_oos_trigrams_valid_recall": f"{valid_hits}/{len(valid_oos)}",
        "top13_train_oos_trigrams_test_recall": f"{test_hits}/{len(test_oos)}",
    }


def shingles(text: str, k: int = 5) -> set[tuple[str, ...]]:
    words = re.findall(r"\w+", text.casefold())
    if len(words) < k:
        return {tuple(words)} if words else set()
    return set(zip(*(words[i:] for i in range(k))))


def validate_row(row: dict[str, Any], orig_user: str, system_prompt: str) -> None:
    msgs = row["messages"]
    assert [m["role"] for m in msgs] == ["system", "user", "assistant"]
    assert msgs[0]["content"] == system_prompt
    user = msgs[1]["content"]
    ans = json.loads(msgs[2]["content"])
    assert set(ans.keys()) == {"success_likelihood", "primary_risks", "recommended_adjustments"}
    lbl = ans["success_likelihood"]
    assert lbl in ("high", "medium", "low", "out_of_scope")
    risks = ans["primary_risks"]
    adjs = ans["recommended_adjustments"]
    assert isinstance(risks, list) and len(risks) <= 3
    assert isinstance(adjs, list) and len(adjs) <= 3
    assert all(isinstance(x, str) and x.strip() for x in risks + adjs)

    if lbl == "high":
        assert adjs == [], f"high row has non-empty adjustments: {adjs}"
    elif lbl in ("medium", "low"):
        assert 1 <= len(adjs) <= 3, f"{lbl} row missing adjustments"
    else:
        assert 1 <= len(risks) <= 3 and len(adjs) == 1
        joined = " ".join(risks + adjs).lower()
        assert "owner" not in joined and "accepted" not in joined, f"OOS mentions owner/acceptance: {ans}"

    combined = user + " " + msgs[2]["content"]
    for bad_name in ("Priya", "Marcus", "Dana", "Tomás", "Elena", "Okafor", "Whitfield", "Dr. Osei"):
        assert re.search(rf"\b{re.escape(bad_name)}\b", combined) is None, (
            f"Leaked persona name {bad_name!r} in: {combined[:200]}"
        )

    audit_promise_preserved(orig_user, user, lbl)
    independent_fixed_date_audit(user, ans)


def main() -> None:
    spec = json.loads((V2_DATASET_DIR / "job_description.json").read_text(encoding="utf-8"))
    system_prompt = spec["task_description"]

    p1_clean = [
        json.loads(l)
        for l in (TRAINING_ROOT / "synthetic-test/pilot-1-cleaned/test.jsonl").read_text(encoding="utf-8").splitlines()
        if l.strip()
    ]
    d5 = [
        json.loads(l)
        for l in (TRAINING_ROOT / "benchmark/v1/test.jsonl").read_text(encoding="utf-8").splitlines()
        if l.strip()
    ]
    topup_new = [
        json.loads(l)
        for l in (TRAINING_ROOT / "synthetic-test/top-up-1/new.jsonl").read_text(encoding="utf-8").splitlines()
        if l.strip()
    ]

    # -------------------------------------------------------------------------
    # 1. Build test-v2 (184 rows) from pilot-1-cleaned + D5
    # -------------------------------------------------------------------------
    test_rows: list[dict[str, Any]] = []
    test_stats = Counter()

    for i in range(189):
        raw_user = d5[i]["messages"][1]["content"]
        d5_ans = json.loads(d5[i]["messages"][2]["content"])
        d5_lbl = d5_ans["success_likelihood"]

        if (i + 1) in {180, 181, 182, 183, 184}:
            test_stats["dropped_speech_act_only"] += 1
            continue

        clean_u = clean_commitment_input(raw_user)

        if i < 150:
            p1_ans = json.loads(p1_clean[i]["messages"][2]["content"])
            p1_lbl = p1_ans["success_likelihood"]
            if d5_lbl != "out_of_scope":
                clean_a = clean_in_scope_forecast(clean_u, d5_ans)
                test_stats["kept_pilot_in_scope"] += 1
            elif p1_lbl == "out_of_scope":
                clean_a = clean_oos_forecast(clean_u)
                test_stats["kept_pilot_orig_oos"] += 1
            else:
                risks_str = " ".join(d5_ans["primary_risks"]).lower()
                has_time_gap = any(
                    w in risks_str
                    for w in [
                        "duration", "start date", "delivery deadline", "promised end",
                        "promised release", "promised delivery", "promised completion",
                        "promised launch", "anchor",
                    ]
                )
                if has_time_gap:
                    clean_a = clean_oos_forecast(clean_u)
                    test_stats["kept_pilot_unanchored_duration_oos"] += 1
                else:
                    clean_a = clean_in_scope_forecast(clean_u, p1_ans)
                    test_stats["restored_pilot_from_owner_only"] += 1
        else:
            if (i + 1) == 167:
                orig_topup19 = json.loads(topup_new[18]["messages"][2]["content"])
                clean_a = clean_in_scope_forecast(clean_u, orig_topup19)
                test_stats["restored_topup_planning_card"] += 1
            elif d5_lbl != "out_of_scope":
                clean_a = clean_in_scope_forecast(clean_u, d5_ans)
                test_stats["kept_topup_in_scope"] += 1
            else:
                clean_a = clean_oos_forecast(clean_u)
                test_stats["kept_topup_timing_oos"] += 1

        row = {
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": clean_u},
                {"role": "assistant", "content": json.dumps(clean_a, ensure_ascii=False)},
            ]
        }
        validate_row(row, raw_user, system_prompt)
        test_rows.append(row)

    test_sigs = [shingles(r["messages"][1]["content"]) for r in test_rows]

    # -------------------------------------------------------------------------
    # 2. Build train-v2 & valid-v2 from iteration-1 teacher-authored scenarios
    # -------------------------------------------------------------------------
    it1_sources = [
        TRAINING_ROOT / "iteration-1/full-source/train.jsonl",
        TRAINING_ROOT / "iteration-1/smoke-seeded-source/train.jsonl",
    ]
    seen_norm: set[str] = set()
    scenarios: list[tuple[str, str, dict[str, Any]]] = []
    train_stats = Counter()

    for src_path in it1_sources:
        for line in src_path.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            obj = json.loads(line)
            raw_u = obj["messages"][1]["content"].strip()
            try:
                pair = json.loads(obj["messages"][2]["content"])
                acc_forecast = pair["accepted_forecast"]
            except Exception:
                train_stats["skipped_malformed_source"] += 1
                continue
            norm_key = " ".join(re.findall(r"\w+", raw_u.casefold()))
            if norm_key in seen_norm:
                train_stats["skipped_duplicate_source"] += 1
                continue

            clean_u = clean_commitment_input(raw_u)
            sig = shingles(clean_u)
            max_jacc = max((len(sig & ts) / max(1, len(sig | ts)) for ts in test_sigs), default=0.0)
            if max_jacc > 0.35:
                train_stats["skipped_near_test"] += 1
                continue

            seen_norm.add(norm_key)
            if acc_forecast["success_likelihood"] == "high" and acc_forecast.get("recommended_adjustments"):
                train_stats["normalized_high_non_empty_adjustments"] += 1
            if FIXED_CONSTRAINT_RE.search(clean_u) and any(
                MOVE_CLAUSE_RE.search(a) for a in acc_forecast.get("recommended_adjustments", [])
            ):
                train_stats["repaired_fixed_deadline_adjustments"] += 1

            clean_a = clean_in_scope_forecast(clean_u, acc_forecast)
            scenarios.append((raw_u, clean_u, clean_a))

    rng = random.Random(20261128)
    by_label: dict[str, list[tuple[str, str, dict[str, Any]]]] = {"high": [], "medium": [], "low": []}
    for sc in scenarios:
        by_label[sc[2]["success_likelihood"]].append(sc)
    for lbl in by_label:
        rng.shuffle(by_label[lbl])

    valid_counts = {"high": 5, "medium": 5, "low": 6}
    valid_scenarios: list[tuple[str, str, dict[str, Any]]] = []
    train_scenarios: list[tuple[str, str, dict[str, Any]]] = []
    for lbl in ("high", "medium", "low"):
        k = valid_counts[lbl]
        valid_scenarios.extend(by_label[lbl][:k])
        train_scenarios.extend(by_label[lbl][k:])

    # Build train_rows (156 in-scope + 70 varied natural OOS = 226), turning up to 22
    # calendar-independent scenarios into exact matched pairs contrasting
    # 'Due N weeks from today.' (in-scope band) vs 'Estimated effort / Duration: N weeks.' (OOS).
    train_rows: list[dict[str, Any]] = []
    matched_unanchored: list[tuple[str, str, dict[str, Any]]] = []

    for idx_sc, (raw_u, u, a) in enumerate(train_scenarios):
        paired = (
            make_matched_duration_vs_due_pair(u, a, len(matched_unanchored))
            if len(matched_unanchored) < 22
            else None
        )
        if paired is not None:
            (anchored_u, anchored_a), (unanchored_u, unanchored_a) = paired
            in_row = {
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": anchored_u},
                    {"role": "assistant", "content": json.dumps(anchored_a, ensure_ascii=False)},
                ]
            }
            validate_row(in_row, raw_u, system_prompt)
            train_rows.append(in_row)
            matched_unanchored.append((raw_u, unanchored_u, unanchored_a))
        else:
            r = {
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": u},
                    {"role": "assistant", "content": json.dumps(a, ensure_ascii=False)},
                ]
            }
            validate_row(r, raw_u, system_prompt)
            train_rows.append(r)

    for raw_u, oos_u, oos_a in matched_unanchored:
        sig = shingles(oos_u)
        max_jacc = max((len(sig & ts) / max(1, len(sig | ts)) for ts in test_sigs), default=0.0)
        assert max_jacc <= 0.40, f"Matched duration OOS too close to test ({max_jacc:.2f}): {oos_u}"
        r = {
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": oos_u},
                {"role": "assistant", "content": json.dumps(oos_a, ensure_ascii=False)},
            ]
        }
        validate_row(r, raw_u, system_prompt)
        train_rows.append(r)

    remaining_oos = 70 - len(matched_unanchored)
    pool = list(train_scenarios)
    rng.shuffle(pool)
    base_modes = (
        ["omitted_deadline"] * 18
        + ["bare_duration"] * max(0, 22 - len(matched_unanchored))
        + ["vague_timing"] * 15
        + ["vague_deliverable_or_date_wish"] * 15
    )
    while len(base_modes) < remaining_oos:
        base_modes.append("omitted_deadline")
    oos_modes = base_modes[:remaining_oos]

    for idx, mode in enumerate(oos_modes):
        raw_u, base_u, _ = pool[idx % len(pool)]
        oos_u, oos_a = make_train_oos_counterfactual(base_u, mode, idx, rng)
        sig = shingles(oos_u)
        max_jacc = max((len(sig & ts) / max(1, len(sig | ts)) for ts in test_sigs), default=0.0)
        assert max_jacc <= 0.40, f"Train OOS too close to test ({max_jacc:.2f}): {oos_u}"
        r = {
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": oos_u},
                {"role": "assistant", "content": json.dumps(oos_a, ensure_ascii=False)},
            ]
        }
        validate_row(r, raw_u, system_prompt)
        train_rows.append(r)
    rng.shuffle(train_rows)
    train_stats["matched_duration_vs_due_pairs"] = len(matched_unanchored)

    # Build valid_rows (16 held-out in-scope + 8 independently authored ambiguities = 24)
    valid_rows: list[dict[str, Any]] = []
    for raw_u, u, a in valid_scenarios:
        r = {
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": u},
                {"role": "assistant", "content": json.dumps(a, ensure_ascii=False)},
            ]
        }
        validate_row(r, raw_u, system_prompt)
        valid_rows.append(r)

    for oos_u, oos_a in build_independent_validation_ambiguities():
        r = {
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": oos_u},
                {"role": "assistant", "content": json.dumps(oos_a, ensure_ascii=False)},
            ]
        }
        validate_row(r, oos_u, system_prompt)
        valid_rows.append(r)
    rng.shuffle(valid_rows)

    shortcut_audit = audit_no_wording_shortcut(train_rows, valid_rows, test_rows)

    train_sigs = [shingles(r["messages"][1]["content"]) for r in train_rows]
    valid_sigs = [shingles(r["messages"][1]["content"]) for r in valid_rows]
    max_train_test_jacc = max(
        len(s1 & s2) / max(1, len(s1 | s2)) for s1 in train_sigs + valid_sigs for s2 in test_sigs
    )
    max_train_valid_jacc = max(
        len(s1 & s2) / max(1, len(s1 | s2)) for s1 in train_sigs for s2 in valid_sigs
    )

    BENCH_V2_DIR.mkdir(parents=True, exist_ok=True)
    V2_DATASET_DIR.mkdir(parents=True, exist_ok=True)

    test_payload = "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in test_rows)
    train_payload = "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in train_rows)
    valid_payload = "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in valid_rows)

    (BENCH_V2_DIR / "test.jsonl").write_text(test_payload, encoding="utf-8")
    (V2_DATASET_DIR / "test.jsonl").write_text(test_payload, encoding="utf-8")
    (V2_DATASET_DIR / "train.jsonl").write_text(train_payload, encoding="utf-8")
    (V2_DIR / "valid.jsonl").write_text(valid_payload, encoding="utf-8")

    def dist(rows: list[dict[str, Any]]) -> dict[str, int]:
        c = Counter(json.loads(r["messages"][2]["content"])["success_likelihood"] for r in rows)
        return {k: c[k] for k in ("high", "medium", "low", "out_of_scope")}

    provenance = {
        "schema_version": "v2.1-commitment-centric-repaired",
        "test_v2": {
            "path": "model/training/benchmark/v2/test.jsonl",
            "rows": len(test_rows),
            "sha256": hashlib.sha256(test_payload.encode("utf-8")).hexdigest(),
            "distribution": dist(test_rows),
            "transformations": dict(test_stats),
        },
        "train_v2": {
            "path": "model/training/v2/dataset/train.jsonl",
            "rows": len(train_rows),
            "sha256": hashlib.sha256(train_payload.encode("utf-8")).hexdigest(),
            "distribution": dist(train_rows),
            "unique_teacher_scenarios_used": len(train_scenarios),
        },
        "valid_v2": {
            "path": "model/training/v2/valid.jsonl",
            "rows": len(valid_rows),
            "sha256": hashlib.sha256(valid_payload.encode("utf-8")).hexdigest(),
            "distribution": dist(valid_rows),
            "unique_teacher_scenarios_used": len(valid_scenarios),
            "independent_hand_authored_ambiguities": 8,
        },
        "cleaning_repairs": dict(train_stats),
        "audits": {
            "dollar_signs_remaining": 0,
            "in_scope_promise_and_timing_preserved": "100%",
            "independent_fixed_date_contradictions": 0,
            **shortcut_audit,
        },
        "leakage_checks": {
            "max_5gram_jaccard_train_or_valid_vs_test": round(max_train_test_jacc, 4),
            "max_5gram_jaccard_train_vs_valid": round(max_train_valid_jacc, 4),
        },
    }

    prov_json = json.dumps(provenance, indent=2) + "\n"
    (BENCH_V2_DIR / "provenance.json").write_text(prov_json, encoding="utf-8")
    (V2_DIR / "provenance.json").write_text(prov_json, encoding="utf-8")
    print(prov_json)


if __name__ == "__main__":
    main()
