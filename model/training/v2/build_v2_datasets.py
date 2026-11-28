#!/usr/bin/env python3
"""Deterministic builder for Pledge v2 commitment-centric train & test datasets.

Starts strictly from existing Distil-generated & human-audited v1 sources:
  - Test sources:
      * model/training/synthetic-test/pilot-1-cleaned/test.jsonl (150 audited rows)
      * model/training/benchmark/v1/test.jsonl (189 rows = 150 pilot + 39 reviewed top-up)
      * model/training/synthetic-test/top-up-1/new.jsonl (for D5 row 167's reviewed in-scope forecast)
  - Train sources:
      * model/training/iteration-1/full-source/train.jsonl (164 teacher-authored scenarios)
      * model/training/iteration-1/smoke-seeded-source/train.jsonl (10 teacher-authored scenarios)

Transformations applied for better 4B fine-tuning fit:
  1. Narrows task from 'who accepted in chat?' to 'is the commitment itself well-formed and feasible?'
  2. Strips non-causal features: personal names, job titles, Slack/standup headers, raw $ budgets,
     headcount vanity numbers (preserving capacity contention/allocation), and speech-act chatter.
  3. Restores 36 clear planning-card commitments in test that were only marked out_of_scope for
     unstated owner acceptance, and drops 5 pure speech-act test puzzles (rows 180-184).
  4. Rewrites out_of_scope references to cite ONLY missing/vague deliverable or timing.
  5. Enforces strict target consistency across train & test:
       - exact 3-key JSON (success_likelihood, primary_risks <= 3, recommended_adjustments)
       - recommended_adjustments == [] whenever success_likelihood == 'high'
       - zero deadline-extension suggestions on fixed/immovable deadlines
  6. Adds stratified commitment-ambiguity counterfactuals (duration-only, vague timing,
     non-observable wish) from existing train scenarios, holding out whole scenario families
     between train.jsonl (226 rows) and valid.jsonl (24 rows), with zero overlap against test.jsonl (184 rows).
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
    r"^(?:slack message[^\n]*|planning (?:record|note)[^\n]*|handoff(?: note)?[^\n]*|"
    r"project tracker entry:?|meeting notes[^\n]*|from (?:today's|this week's|the) [^\n]*|"
    r"team channel message:?|ops (?:planning|handoff) note:?|facilities (?:handoff|planning) [^\n]*|"
    r"site kickoff notes:?|evaluate this (?:team )?commitment(?: proposal)?[.:]?|"
    r"respond with json only[^\n]*)\s*$",
    flags=re.I,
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
    # Clean awkward "Have the contributor reconfirm..." or "the contributor to ..."
    s = re.sub(r"^Have the contributor\s+", "", s, flags=re.I)
    s = re.sub(r"^Ask the contributor to\s+", "", s, flags=re.I)
    s = re.sub(r"\bthe contributor\s+(?:is|was)\s+the only\b", "only one", s, flags=re.I)
    s = re.sub(r"\bfor the contributor\b", "on record", s, flags=re.I)
    s = re.sub(r"\s{2,}", " ", s).strip()
    if s and s[0].islower():
        s = s[0].upper() + s[1:]
    return s


def clean_commitment_input(raw_text: str) -> str:
    # Remove wrapper lines
    lines = []
    for line in raw_text.splitlines():
        stripped = line.strip()
        if not stripped:
            lines.append("")
            continue
        if len(stripped) <= 95 and stripped.endswith(":") and HEADER_LINE_RE.match(stripped):
            continue
        # Drop standalone Owner: ... or Team: ... lines
        if re.match(r"^(?:Proposed )?(?:Owner|Team)\s*:\s*[^.\n]+[.]?$", stripped, flags=re.I):
            continue
        lines.append(stripped)
    text = "\n".join(lines).strip()

    # Strip leading prefixes
    text = re.sub(
        r"^(?:Evaluate this (?:team )?commitment(?: proposal)?[.:]\s*|"
        r"Proposed commitment:\s*|Commitment under review:\s*|New commitment:\s*|"
        r"Proposal:\s*(?:Individual|Team(?: project)?) commitment\s*[—\-:]\s*|"
        r"Proposal:\s*Team project\s*[—\-:]\s*|Team commitment:\s*|"
        r"Individual commitment:\s*|Commitment:\s*|Situation:\s*|Input:\s*|Request:\s*)+",
        "",
        text,
        flags=re.I,
    )

    # Remove inline Owner / Team metadata clauses
    text = ROLE_PARENS_RE.sub("", text)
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
    text = re.sub(
        r"(?:Proposed )?Owner\s*:\s*(?:[A-Z][a-zÀ-ÿ]+\s+[A-Z]\.|[^.;\n]+)[.;]?\s*",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"\bTeam\s*:\s*[A-Za-z0-9 &/\-]+(?:team|platform|infra|infrastructure|app|analytics|engineering|growth|marketing|mobile|payments)[.;,]\s*",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(
        r"\bTeam\s*:\s*[^.;,\n]+[.;,]\s*",
        "",
        text,
        flags=re.I,
    )
    text = re.sub(r"\bTeam project[.,]\s*", "", text, flags=re.I)
    text = re.sub(r"\bNo team context given[.;]?\s*", "", text, flags=re.I)

    # Remove raw dollar budget noise ($180k, $480,000, etc.) that adds non-causal variance
    text = re.sub(r"\bBudget\s*:\s*\$[0-9,.]+[kKmM]?[.;,]?\s*", "", text, flags=re.I)
    text = re.sub(r",?\s*budget\s+\$[0-9,.]+[kKmM]?\b", "", text, flags=re.I)
    text = re.sub(r"\s*with a \$[0-9,.]+[kKmM]? budget\b", "", text, flags=re.I)
    text = re.sub(r",?\s*\$[0-9,.]+[kKmM]? budget\b", "", text, flags=re.I)

    # Prune pure vanity headcount when no shared-staff qualification is attached
    text = re.sub(
        r"\bHeadcount\s*:\s*\d+\s*(?:engineers|people|developers|staff|dedicated)?(?:,\s*all dedicated)?[.;]\s*",
        "",
        text,
        flags=re.I,
    )

    # Rewrite speech-act / acceptance lead-ins into direct commitment descriptions
    text = re.sub(
        r"^(?:The\s+[A-Za-z ]+team|Our\s+[A-Za-z ,]+Team[^.]*?|"
        r"A\s+\d+-person\s+[a-z ]+team|[A-Z][a-zÀ-ÿ]+(?:\s+[A-Z][a-z.]+)?(?:,\s*a\s+[a-z ]+,)?)\s+"
        r"(?:has\s+(?:formally\s+)?accepted\s+(?:a\s+request(?:\s+from\s+[a-z ]+)?|the\s+(?:task|commitment))\s+(?:to|of)\s+|"
        r"accepted\s+(?:a\s+request|the\s+commitment)\s+to\s+|"
        r"has\s+agreed\s+to\s+|commits\s+to\s+|will\s+)",
        "Deliverable: ",
        text,
    )
    text = re.sub(
        r"^(?:Action item|Handoff(?: request)?|Task|Deliverable)\s*:\s*"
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
    text = re.sub(
        r"\s*Respond with JSON only[^\n]*$",
        "",
        text,
        flags=re.I,
    )

    # Fix gerund right after "Deliverable: emailing..." -> "Deliverable: Email..."
    def _degerund(m: re.Match[str]) -> str:
        verb = m.group(1)
        mapping = {
            "emailing": "Email", "delivering": "Deliver", "sending": "Send",
            "updating": "Update", "publishing": "Publish", "drafting": "Draft",
            "migrating": "Migrate", "shipping": "Ship", "completing": "Complete",
        }
        return "Deliverable: " + mapping.get(verb.lower(), verb.capitalize())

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

    # Clean minor wording artifacts from de-identification
    text = re.sub(r"^(?:the assignee\s*[:,\-—]\s*)?(?:we need\s+)?", "", text, count=1, flags=re.I)
    text = re.sub(
        r"\n*\s*(?:the assignee\s*[—\-:,]\s*)?(?:can|could|will|would)\s+you\s+[^?\n]+\?\s*",
        " ",
        text,
        flags=re.I,
    )
    text = re.sub(r",\s*the assignee\?", "?", text, flags=re.I)
    text = re.sub(
        r"\s*(?:Can you take this on\?|Could you (?:take this on|handle this)\?|Let me know if (?:that|this) works[.])\s*$",
        "",
        text,
        flags=re.I,
    )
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

    # Normalize whitespace and leading punctuation
    text = text.lstrip(".,;:- \t")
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


IMMOVABLE_INPUT_RE = re.compile(
    r"\bimmovable\b|\bcannot move\b|\bfixed[, ]+(?:regulatory|launch|audit|contractual|deadline|event|app store|cutoff)\b|"
    r"\bwindow closes that day\b|\bcloses for maintenance\b",
    flags=re.I,
)

DEADLINE_MOVE_RE = re.compile(
    r"\bextension\b|\bextend\b|\bmove the (?:release|deadline|checklist|cutoff|launch|date)\b|"
    r"\bnegotiate (?:a |an )?(?:later|new|extended|submission|formal lease extension)\b|"
    r"\blate-filing accommodation\b|\bprovisional filing extension\b|\bpush back\b|\bdelay the\b",
    flags=re.I,
)


def repair_immovable_adjustment(adj: str) -> str | None:
    """Removes or rewrites clauses that suggest moving/extending an immovable deadline."""
    if not DEADLINE_MOVE_RE.search(adj):
        return adj
    # If the adjustment has an "or ..." / "rather than ..." valid half, keep the valid action
    cleaned = re.sub(
        r"\s*,?\s*or\s+(?:request|negotiate|ask whether|move)[^,;.]*(?:extension|later|processing date|submission window|accommodation)[^,;.]*",
        "",
        adj,
        flags=re.I,
    )
    cleaned = re.sub(
        r"^(?:Escalate to move the release cut or\s*|Negotiate (?:either )?an? [^,]+ or\s*)",
        "Agree on ",
        cleaned,
        flags=re.I,
    )
    if not DEADLINE_MOVE_RE.search(cleaned) and len(cleaned.strip()) >= 15:
        s = cleaned.strip(" ,;.")
        return s[0].upper() + s[1:]
    return None


def clean_oos_forecast(user_text: str, raw_forecast: dict[str, Any]) -> dict[str, Any]:
    """Ensures out_of_scope cites ONLY missing/vague deliverable or timing (never owner/acceptance)."""
    low_u = user_text.lower()
    is_personal = any(w in low_u for w in ["water the plants", "birthday message", "errand"])
    has_unanchored_duration = bool(
        re.search(r"\bduration\s*:\s*\d+\s*(?:weeks?|months?|days?)\b|\b\d+[- ]week\b", low_u)
        and not re.search(r"\bdeadline\s*:|\bdue\s*:|\bby\s+(?:friday|monday|tuesday|wednesday|thursday|end of|june|march|april|may|july|august|september|october|november|december)", low_u)
    )
    has_vague_time = any(
        w in low_u
        for w in [
            "sometime next", "roughly", "at some point", "someday", "going forward",
            "this year", "this quarter", "sometime before", "none specified", "no deadline",
            "no specific deadline", "when time permits",
        ]
    )
    has_vague_deliv = is_personal or any(
        w in low_u
        for w in [
            "think about", "look into", "try to", "more data-driven", "more collaborative",
            "more transparent", "more customer-focused", "improve morale", "improve team morale",
            "brand awareness somehow", "make the funnel better", "make the website nicer",
            "making the documentation better", "explore whether", "collaborate better",
        ]
    )

    if is_personal:
        risks = ["Input describes personal errands rather than a trackable work deliverable with a deadline"]
        adjs = ["State a concrete work deliverable and the exact target deadline to evaluate"]
    elif has_unanchored_duration and not has_vague_deliv:
        risks = ["Duration is stated without a start date or target delivery deadline"]
        adjs = ["What specific target delivery date (or start date for the stated duration) applies to this deliverable?"]
    elif has_vague_deliv and has_vague_time:
        risks = [
            "No concrete, observable deliverable or completion criteria defined",
            "No specific target deadline that stakeholders can rely on",
        ]
        adjs = ["What specific, measurable deliverable is being proposed, and what is the exact target deadline?"]
    elif has_vague_deliv:
        risks = ["Deliverable is open-ended and lacks observable completion criteria"]
        adjs = ["What concrete output counts as done, and by what exact date?"]
    else:
        # Missing or vague timing on an otherwise concrete deliverable
        risks = ["Timing is missing or too vague to serve as a dependable deadline"]
        adjs = ["What exact date and time cutoff applies to this deliverable?"]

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
        cr = re.sub(r"\bwith this owner\b", "on record", cr, flags=re.I)
        if cr and cr not in risks:
            risks.append(cr)
    risks = risks[:3]

    if lbl == "high":
        # Strict v2 consistency: high likelihood needs no adjustment
        return {
            "success_likelihood": "high",
            "primary_risks": risks,
            "recommended_adjustments": [],
        }

    is_immovable = bool(IMMOVABLE_INPUT_RE.search(user_text))
    adjs = []
    for a in raw_forecast.get("recommended_adjustments", []):
        ca = strip_names_in_phrase(a)
        if is_immovable:
            repaired = repair_immovable_adjustment(ca)
            if repaired is None:
                continue
            ca = repaired
        if ca and ca not in adjs:
            adjs.append(ca)
    adjs = adjs[:3]

    if not adjs:
        if is_immovable:
            adjs = [
                "Escalate immediately to clear blocking prerequisites ahead of the fixed cutoff or narrow initial scope to mandatory items"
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


def make_oos_counterfactual(clean_user: str, mode: str, rng: random.Random) -> tuple[str, dict[str, Any]]:
    """Creates a commitment-ambiguity counterfactual from an existing cleaned commitment scenario."""
    # Extract the core deliverable statement without calendar dates so timing replacements are unambiguous
    first_chunk = re.split(r"\b(?:Prerequisites?|History|Track record|Capacity|Staffing|Current status)\s*:", clean_user, maxsplit=1)[0]
    core = re.sub(r"(?:Due|Deadline)\s*:\s*[^.\n]+[.]?", "", first_chunk, flags=re.I)
    core = re.sub(
        r"\b(?:by|before)\s+(?:the\s+[a-z ]+\s+on\s+)?(?:end of day\s+)?(?:Monday|Tuesday|Wednesday|Thursday|Friday)?\s*(?:March|April|May|June|July|August|September|October|November|December)\s+\d+(?:,\s*\d+\s*(?:am|pm))?[^.,;\n]*",
        "",
        core,
        flags=re.I,
    )
    core = re.sub(
        r"\bby\s+(?:end of day\s+)?(?:Monday|Tuesday|Wednesday|Thursday|Friday)\b[^.,;\n]*",
        "",
        core,
        flags=re.I,
    )
    core = re.sub(r"\s{2,}", " ", core).strip(" ,;.") + "."

    if mode == "duration_only":
        durations = [
            "Duration: 2 weeks (no start date or target delivery date specified).",
            "Duration: 3 weeks (unscheduled; start and completion dates not set).",
            "Estimated duration: 10 business days, with no target deadline assigned.",
            "Duration: 4 weeks; start date and promised delivery date are still open.",
        ]
        mutated = f"{core} {rng.choice(durations)}"
        return mutated, {
            "success_likelihood": "out_of_scope",
            "primary_risks": ["Duration is stated without a start date or target delivery deadline"],
            "recommended_adjustments": [
                "What exact target delivery date (or anchored start date) applies to this deliverable?"
            ],
        }

    if mode == "vague_timing":
        vague_phrases = [
            "Timing: sometime next month when bandwidth opens up.",
            "Deadline: roughly toward the end of next quarter.",
            "Timing: at some point over the next few weeks, no firm cutoff.",
            "Deadline: as soon as time permits, ideally sometime next month.",
        ]
        mutated = f"{core} {rng.choice(vague_phrases)}"
        return mutated, {
            "success_likelihood": "out_of_scope",
            "primary_risks": ["Timing is too vague to serve as a dependable commitment deadline"],
            "recommended_adjustments": ["What specific target date can stakeholders rely on for delivery?"],
        }

    # mode == "vague_deliverable": extract domain topic and turn into an open-ended wish
    topic_words = re.sub(r"^(?:Deliverable|Task)\s*:\s*", "", core, flags=re.I).rstrip(".")
    nouns = re.sub(
        r"^(?:File|Submit|Draft|Build|Produce|Update|Complete|Run|Prepare|Send|Upload|Coordinate|Reorganize|Compile|Publish|Deliver)\s+(?:the\s+)?",
        "",
        topic_words,
        flags=re.I,
    )
    nouns = nouns.split("—")[0].split(":")[0].strip(" ,;.")
    templates = [
        f"We should look into making {nouns} smoother and more consistent at some point this quarter.",
        f"Explore ways to generally improve how we handle {nouns} going forward.",
        f"It would be good to rethink our process around {nouns} sometime over the coming months.",
        f"Consider finding better ways to streamline {nouns} when bandwidth allows.",
        f"Let's aim to gradually level up quality around {nouns} later this year.",
    ]
    mutated = rng.choice(templates)
    return mutated, {
        "success_likelihood": "out_of_scope",
        "primary_risks": [
            "No concrete, observable deliverable or completion criteria defined",
            "No specific target deadline that stakeholders can rely on",
        ],
        "recommended_adjustments": [
            "What concrete output counts as done, and what is the exact target deadline?"
        ],
    }


def shingles(text: str, k: int = 5) -> set[tuple[str, ...]]:
    words = re.findall(r"\w+", text.casefold())
    if len(words) < k:
        return {tuple(words)} if words else set()
    return set(zip(*(words[i:] for i in range(k))))


def validate_row(row: dict[str, Any], system_prompt: str) -> None:
    msgs = row["messages"]
    assert [m["role"] for m in msgs] == ["system", "user", "assistant"]
    assert msgs[0]["content"] == system_prompt
    user = msgs[1]["content"]
    assert len(user) >= 20, f"User input too short: {user!r}"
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
        if IMMOVABLE_INPUT_RE.search(user):
            for a in adjs:
                assert not DEADLINE_MOVE_RE.search(a), f"Immovable violation in {a!r} for {user!r}"
    else:
        assert 1 <= len(risks) <= 3 and len(adjs) == 1
        joined = " ".join(risks + adjs).lower()
        assert "owner" not in joined and "accepted" not in joined, f"OOS mentions owner/acceptance: {ans}"

    # Verify de-identification (no raw persona names left in user or assistant)
    combined = user + " " + msgs[2]["content"]
    for bad_name in ("Priya", "Marcus", "Dana", "Tomás", "Elena", "Okafor", "Whitfield", "Dr. Osei"):
        assert re.search(rf"\b{re.escape(bad_name)}\b", combined) is None, (
            f"Leaked persona name {bad_name!r} in: {combined[:200]}"
        )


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

        # Drop the 5 pure conversational speech-act rows in top-up (1-based D5 rows 180..184)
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
                clean_a = clean_oos_forecast(clean_u, p1_ans)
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
                    clean_a = clean_oos_forecast(clean_u, d5_ans)
                    test_stats["kept_pilot_unanchored_duration_oos"] += 1
                else:
                    clean_a = clean_in_scope_forecast(clean_u, p1_ans)
                    test_stats["restored_pilot_from_owner_only"] += 1
        else:
            if (i + 1) == 167:
                # Top-up row 19 -> D5 row 167: clear planning card with concrete deadline & buffer
                orig_topup19 = json.loads(topup_new[18]["messages"][2]["content"])
                clean_a = clean_in_scope_forecast(clean_u, orig_topup19)
                test_stats["restored_topup_planning_card"] += 1
            elif d5_lbl != "out_of_scope":
                clean_a = clean_in_scope_forecast(clean_u, d5_ans)
                test_stats["kept_topup_in_scope"] += 1
            else:
                clean_a = clean_oos_forecast(clean_u, d5_ans)
                test_stats["kept_topup_timing_oos"] += 1

        row = {
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": clean_u},
                {"role": "assistant", "content": json.dumps(clean_a, ensure_ascii=False)},
            ]
        }
        validate_row(row, system_prompt)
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
    scenarios: list[tuple[str, dict[str, Any]]] = []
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
                train_stats["repaired_high_non_empty_adjustments"] += 1
            if IMMOVABLE_INPUT_RE.search(clean_u) and any(
                DEADLINE_MOVE_RE.search(a) for a in acc_forecast.get("recommended_adjustments", [])
            ):
                train_stats["repaired_immovable_deadline_adjustments"] += 1

            clean_a = clean_in_scope_forecast(clean_u, acc_forecast)
            scenarios.append((clean_u, clean_a))

    rng = random.Random(20261128)
    # Stratified split of whole scenarios into train_scenarios vs valid_scenarios (16 held-out scenarios)
    by_label: dict[str, list[tuple[str, dict[str, Any]]]] = {"high": [], "medium": [], "low": []}
    for sc in scenarios:
        by_label[sc[1]["success_likelihood"]].append(sc)
    for lbl in by_label:
        rng.shuffle(by_label[lbl])

    valid_counts = {"high": 5, "medium": 5, "low": 6}  # 16 in-scope + 8 OOS = 24 valid rows
    valid_scenarios: list[tuple[str, dict[str, Any]]] = []
    train_scenarios: list[tuple[str, dict[str, Any]]] = []
    for lbl in ("high", "medium", "low"):
        k = valid_counts[lbl]
        valid_scenarios.extend(by_label[lbl][:k])
        train_scenarios.extend(by_label[lbl][k:])

    def expand_split(
        split_scenarios: list[tuple[str, dict[str, Any]]],
        oos_quota: dict[str, int],
    ) -> list[dict[str, Any]]:
        out: list[dict[str, Any]] = []
        for u, a in split_scenarios:
            r = {
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": u},
                    {"role": "assistant", "content": json.dumps(a, ensure_ascii=False)},
                ]
            }
            validate_row(r, system_prompt)
            out.append(r)

        pool = list(split_scenarios)
        rng.shuffle(pool)
        cursor = 0
        for mode, count in oos_quota.items():
            for _ in range(count):
                base_u, _ = pool[cursor % len(pool)]
                cursor += 1
                oos_u, oos_a = make_oos_counterfactual(base_u, mode, rng)
                # Ensure zero high-jaccard collision with test
                sig = shingles(oos_u)
                max_jacc = max((len(sig & ts) / max(1, len(sig | ts)) for ts in test_sigs), default=0.0)
                assert max_jacc <= 0.40, f"OOS counterfactual too close to test ({max_jacc:.2f}): {oos_u}"
                r = {
                    "messages": [
                        {"role": "system", "content": system_prompt},
                        {"role": "user", "content": oos_u},
                        {"role": "assistant", "content": json.dumps(oos_a, ensure_ascii=False)},
                    ]
                }
                validate_row(r, system_prompt)
                out.append(r)

        rng.shuffle(out)
        return out

    train_rows = expand_split(
        train_scenarios,
        {"duration_only": 25, "vague_timing": 23, "vague_deliverable": 22},  # 70 OOS + 156 in-scope = 226
    )
    valid_rows = expand_split(
        valid_scenarios,
        {"duration_only": 3, "vague_timing": 3, "vague_deliverable": 2},    # 8 OOS + 16 in-scope = 24
    )

    # Verify zero exact or near-duplicate leakage across train / valid / test
    train_sigs = [shingles(r["messages"][1]["content"]) for r in train_rows]
    valid_sigs = [shingles(r["messages"][1]["content"]) for r in valid_rows]
    max_train_test_jacc = max(
        len(s1 & s2) / max(1, len(s1 | s2)) for s1 in train_sigs + valid_sigs for s2 in test_sigs
    )
    max_train_valid_jacc = max(
        len(s1 & s2) / max(1, len(s1 | s2)) for s1 in train_sigs for s2 in valid_sigs
    )

    # Write outputs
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
        "schema_version": "v2-commitment-centric",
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
        },
        "cleaning_repairs": dict(train_stats),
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
