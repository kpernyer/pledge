//! An offered owner or date belongs to one draft. Only an explicit reply applies it.
use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::{OwnerName, PrimitiveError, ProposalText, SmsBody};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkSize {
    Quick,
    Standard,
    Project,
}

impl WorkSize {
    #[must_use]
    pub fn estimate(proposal: &ProposalText) -> Self {
        let text = proposal.as_str().to_lowercase();
        if [
            "migration",
            "migrate",
            "rollout",
            "launch",
            "redesign",
            "integrate",
            "build",
        ]
        .iter()
        .any(|s| text.contains(s))
        {
            Self::Project
        } else if ["send", "email", "forward", "share", "call"]
            .iter()
            .any(|s| text.contains(s))
        {
            Self::Quick
        } else {
            Self::Standard
        }
    }

    /// Translate explicitly stated effort into a tentative date assuming work starts today.
    /// Only phrases that actually introduce effort are used, so unrelated numbers stay inert.
    #[must_use]
    pub fn date_for(self, draft: &ProposalText, today: NaiveDate) -> Option<NaiveDate> {
        let text = draft.as_str().to_lowercase();
        for marker in [
            "estimated effort:",
            "duration:",
            "will take ",
            "takes ",
            "estimate of ",
        ] {
            let Some((_, tail)) = text.split_once(marker) else {
                continue;
            };
            let mut words = tail.split_whitespace();
            let Some(count) = words
                .next()
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| *n > 0)
            else {
                continue;
            };
            let Some(unit) = words.next() else { continue };
            let unit = unit.trim_end_matches(|c: char| !c.is_alphabetic());
            let mut due = match unit {
                "day" | "days" => today.checked_add_days(Days::new(u64::from(count)))?,
                "week" | "weeks" => today.checked_add_days(Days::new(u64::from(count) * 7))?,
                "month" | "months" => today.checked_add_months(Months::new(count))?,
                _ => continue,
            };
            while matches!(due.weekday(), Weekday::Sat | Weekday::Sun) {
                due = due.succ_opt()?;
            }
            return Some(due);
        }
        self.suggested_date(today)
    }

    #[must_use]
    pub fn suggested_date(self, today: NaiveDate) -> Option<NaiveDate> {
        let mut remaining = match self {
            Self::Quick => 1,
            Self::Standard => 3,
            Self::Project => 10,
        };
        let mut date = today;
        while remaining > 0 {
            date = date.checked_add_days(Days::new(1))?;
            if !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
                remaining -= 1;
            }
        }
        Some(date)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftOffer {
    Date(NaiveDate),
    SelfAndDate(NaiveDate),
    SelfOwner,
}

impl DraftOffer {
    #[must_use]
    pub fn is_past(&self, today: NaiveDate) -> bool {
        matches!(self, Self::Date(d) | Self::SelfAndDate(d) if *d < today)
    }

    pub fn question(&self, teammates: &[OwnerName]) -> Result<SmsBody, PrimitiveError> {
        let team = teammates.first().map_or(String::new(), |name| {
            format!(" Or name someone else, like {name}.")
        });
        let text = match self {
            Self::Date(date) => format!(
                "If work starts today, would {} work? Say yes or give me a better date.",
                date.format("%a %b %-d")
            ),
            Self::SelfAndDate(date) => format!(
                "Can I put you down to do this by {}? Say yes or change the date.{team}",
                date.format("%a %b %-d")
            ),
            Self::SelfOwner => format!("Are you taking this one on? Say yes if it’s yours.{team}"),
        };
        SmsBody::parse(&text)
    }

    pub fn apply(&self, draft: &ProposalText) -> Result<ProposalText, PrimitiveError> {
        let detail = match self {
            Self::Date(date) => format!("Due by {date}."),
            Self::SelfAndDate(date) => format!("I will take this on and deliver by {date}."),
            Self::SelfOwner => "I will take this on.".into(),
        };
        draft.merge_clarification(&ProposalText::parse(&detail)?)
    }

    /// Applies a pure date-override reply (e.g. `"Thursday"`, `"by Dec 4"`, `"make it Friday"`,
    /// `"in 3 days"`) to a pending `Date` or `SelfAndDate` offer without dropping the offered
    /// self-ownership on `SelfAndDate`.
    ///
    /// Returns `Ok(None)` whenever `followup` names another person, asks a question, hedges,
    /// negates, gives an unanchored duration (`"2 weeks"`), or uses vague timing (`"next week"`).
    pub fn apply_date_override(
        &self,
        draft: &ProposalText,
        followup: &ProposalText,
    ) -> Result<Option<ProposalText>, PrimitiveError> {
        if matches!(self, Self::SelfOwner) {
            return Ok(None);
        }
        let Some(parsed) = parse_date_override(followup.as_str()) else {
            return Ok(None);
        };
        let detail = match (self, parsed) {
            (Self::SelfAndDate(_), ParsedDateOverride::ByPhrase(core)) => {
                format!("I will take this on and deliver by {core}.")
            }
            (Self::SelfAndDate(_), ParsedDateOverride::RelativeWindow(window)) => {
                format!("I will take this on and deliver within {window} from today.")
            }
            (Self::Date(_), ParsedDateOverride::ByPhrase(core)) => {
                format!("Due by {core}.")
            }
            (Self::Date(_), ParsedDateOverride::RelativeWindow(window)) => {
                format!("Due within {window} from today.")
            }
            (Self::SelfOwner, _) => return Ok(None),
        };
        draft
            .merge_clarification(&ProposalText::parse(&detail)?)
            .map(Some)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedDateOverride {
    ByPhrase(String),
    RelativeWindow(String),
}

fn strip_ascii_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| s.get(prefix.len()..))
        .flatten()
}

fn parse_date_override(raw: &str) -> Option<ParsedDateOverride> {
    if raw.contains('?') {
        return None;
    }
    let normalized = raw.replace('\u{2019}', "'");
    let mut rest = normalized.trim().trim_end_matches(['.', '!', ' ']).trim();
    if rest.is_empty() {
        return None;
    }

    for lead in [
        "put me down for ",
        "change the date to ",
        "change date to ",
        "change it to ",
        "move the date to ",
        "move it to ",
        "push it to ",
        "shift it to ",
        "set it to ",
        "make it ",
        "let's do ",
        "lets do ",
        "actually, ",
        "actually ",
        "instead, ",
        "instead ",
    ] {
        if let Some(stripped) = strip_ascii_prefix(rest, lead) {
            rest = stripped.trim();
            break;
        }
    }

    let mut relative_window_prefix = false;
    if let Some(stripped) =
        strip_ascii_prefix(rest, "in ").or_else(|| strip_ascii_prefix(rest, "within "))
    {
        rest = stripped.trim();
        relative_window_prefix = true;
    } else {
        for prep in [
            "deliver by ",
            "delivery by ",
            "due by ",
            "due on ",
            "done by ",
            "done on ",
            "due ",
            "done ",
            "by ",
            "on ",
            "for ",
        ] {
            if let Some(stripped) = strip_ascii_prefix(rest, prep) {
                rest = stripped.trim();
                break;
            }
        }
    }

    if rest.is_empty() {
        return None;
    }

    let tokens: Vec<String> = rest
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();

    if !validate_date_override_tokens(&tokens, relative_window_prefix) {
        return None;
    }

    if relative_window_prefix {
        Some(ParsedDateOverride::RelativeWindow(rest.to_string()))
    } else {
        Some(ParsedDateOverride::ByPhrase(rest.to_string()))
    }
}

fn validate_date_override_tokens(tokens: &[String], relative_window_prefix: bool) -> bool {
    if tokens.is_empty() || tokens.len() > 8 {
        return false;
    }

    let mut has_direct_anchor = false;
    let mut has_number = false;
    let mut has_unit = false;
    let mut has_end = false;
    let mut has_from = false;
    let mut has_today_or_now = false;

    for tok in tokens {
        let s = tok.as_str();
        if is_weekday_or_month(s) || is_named_day_anchor(s) || is_calendar_date_literal(s) {
            has_direct_anchor = true;
            if s == "today" {
                has_today_or_now = true;
            }
        } else if is_duration_unit(s) {
            has_unit = true;
        } else if is_number_or_ordinal(s) {
            has_number = true;
        } else if is_clock_time(s) {
            // Valid time qualifier when paired with a date anchor
        } else if is_date_connector(s) {
            if s == "end" {
                has_end = true;
            } else if s == "from" {
                has_from = true;
            } else if s == "now" {
                has_today_or_now = true;
            }
        } else {
            return false;
        }
    }

    let anchored_offset = has_unit
        && ((relative_window_prefix && has_number)
            || (has_number && has_from && has_today_or_now)
            || has_end);

    has_direct_anchor || anchored_offset
}

fn is_date_connector(s: &str) -> bool {
    matches!(
        s,
        "this"
            | "next"
            | "coming"
            | "end"
            | "of"
            | "the"
            | "at"
            | "by"
            | "before"
            | "until"
            | "from"
            | "now"
            | "morning"
            | "afternoon"
            | "evening"
            | "am"
            | "pm"
    )
}

fn is_weekday_or_month(s: &str) -> bool {
    matches!(
        s,
        "mon"
            | "monday"
            | "tue"
            | "tues"
            | "tuesday"
            | "wed"
            | "wednesday"
            | "thu"
            | "thur"
            | "thurs"
            | "thursday"
            | "fri"
            | "friday"
            | "sat"
            | "saturday"
            | "sun"
            | "sunday"
            | "jan"
            | "january"
            | "feb"
            | "february"
            | "mar"
            | "march"
            | "apr"
            | "april"
            | "may"
            | "jun"
            | "june"
            | "jul"
            | "july"
            | "aug"
            | "august"
            | "sep"
            | "sept"
            | "september"
            | "oct"
            | "october"
            | "nov"
            | "november"
            | "dec"
            | "december"
    )
}

fn is_named_day_anchor(s: &str) -> bool {
    matches!(
        s,
        "today" | "tomorrow" | "tonight" | "eod" | "eow" | "cob" | "noon" | "midnight"
    )
}

fn is_duration_unit(s: &str) -> bool {
    matches!(s, "day" | "days" | "week" | "weeks" | "month" | "months")
}

fn is_calendar_date_literal(s: &str) -> bool {
    if NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() {
        return true;
    }
    if !s.contains('/') {
        return false;
    }
    let parts: Vec<&str> = s.split('/').collect();
    match parts.as_slice() {
        [m, d] => {
            m.parse::<u8>().is_ok_and(|mm| (1..=12).contains(&mm))
                && d.parse::<u8>().is_ok_and(|dd| (1..=31).contains(&dd))
        }
        [m, d, y] => {
            m.parse::<u8>().is_ok_and(|mm| (1..=12).contains(&mm))
                && d.parse::<u8>().is_ok_and(|dd| (1..=31).contains(&dd))
                && y.parse::<u16>()
                    .is_ok_and(|yy| (24..=99).contains(&yy) || (2024..=2099).contains(&yy))
        }
        _ => false,
    }
}

fn is_number_or_ordinal(s: &str) -> bool {
    if let Ok(n) = s.parse::<u16>() {
        return (1..=90).contains(&n) || (2024..=2099).contains(&n);
    }
    for suffix in ["st", "nd", "rd", "th"] {
        if let Some(stem) = s.strip_suffix(suffix) {
            return stem.parse::<u8>().is_ok_and(|d| (1..=31).contains(&d));
        }
    }
    false
}

fn is_clock_time(s: &str) -> bool {
    if let Some(stem) = s.strip_suffix("am").or_else(|| s.strip_suffix("pm")) {
        if let Some((h, m)) = stem.split_once(':') {
            return h.parse::<u8>().is_ok_and(|hh| (1..=12).contains(&hh))
                && m.len() == 2
                && m.parse::<u8>().is_ok_and(|mm| mm < 60);
        }
        return stem.parse::<u8>().is_ok_and(|hh| (1..=12).contains(&hh));
    }
    if let Some((h, m)) = s.split_once(':') {
        return h.parse::<u8>().is_ok_and(|hh| hh < 24)
            && m.len() == 2
            && m.parse::<u8>().is_ok_and(|mm| mm < 60);
    }
    false
}

/// Deterministically resolves the active target/promise `NaiveDate` from `proposal` relative to `today`.
///
/// - Inspects clauses from latest to earliest so user date overrides and promise clauses
///   (such as `"aiming for Tuesday, count on Friday"`) take precedence over earlier targets.
/// - Never fabricates a date from unanchored effort/duration phrases (`"Duration: 3 weeks"`,
///   `"Estimated effort: 2 days"`, `"takes 2 days"`).
#[must_use]
pub fn extract_due_date(proposal: &ProposalText, today: NaiveDate) -> Option<NaiveDate> {
    let normalized = proposal.as_str().replace('\u{2019}', "'");
    for clause in normalized.rsplit(['.', ';', '\n', ',', '|']) {
        let trimmed = clause.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if is_unanchored_effort_clause(&lower) {
            continue;
        }
        if let Some(date) = extract_date_from_clause(&lower, today) {
            return Some(date);
        }
    }
    None
}

fn is_unanchored_effort_clause(lower: &str) -> bool {
    if lower.contains("estimated effort:") || lower.contains("duration:") {
        return true;
    }
    for marker in ["will take ", "takes ", "estimate of "] {
        if let Some((_, tail)) = lower.split_once(marker)
            && tail
                .split_whitespace()
                .next()
                .is_some_and(|tok| tok.parse::<u32>().is_ok())
        {
            return true;
        }
    }
    false
}

fn extract_date_from_clause(lower: &str, today: NaiveDate) -> Option<NaiveDate> {
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '/')
        .filter(|w| !w.is_empty())
        .collect();

    // 1. Explicit ISO YYYY-MM-DD or slash M/D(/Y) literal
    for w in words.iter().rev() {
        if let Ok(iso) = NaiveDate::parse_from_str(w, "%Y-%m-%d") {
            return Some(iso);
        }
        if let Some(slashed) = parse_slash_date(w, today) {
            return Some(slashed);
        }
    }

    // 2. Explicit Month + Day (`Nov 30`, `December 4th`) or Day + Month (`30 Nov`)
    if let Some(md) = parse_month_day_pair(&words, today) {
        return Some(md);
    }

    // 3. Anchored relative offsets (`within 3 days`, `in 2 weeks`, `2 weeks from today/now`)
    if let Some(rel) = parse_anchored_offset(&words, today) {
        return Some(rel);
    }

    // 4. Named day anchors & weekdays (preferring the rightmost mention in the clause)
    for (idx, w) in words.iter().enumerate().rev() {
        match *w {
            "today" | "tonight" | "eod" | "noon" | "midnight" => return Some(today),
            "tomorrow" => return today.checked_add_days(Days::new(1)),
            "eow" => return next_weekday_on_or_after(today, Weekday::Fri, false),
            _ => {
                if let Some(wd) = parse_weekday(w) {
                    let strict_next = idx > 0 && words[idx - 1] == "next";
                    return next_weekday_on_or_after(today, wd, strict_next);
                }
            }
        }
    }

    if lower.contains("end of this week") {
        return next_weekday_on_or_after(today, Weekday::Fri, false);
    }
    None
}

fn parse_slash_date(token: &str, today: NaiveDate) -> Option<NaiveDate> {
    if !token.contains('/') {
        return None;
    }
    let parts: Vec<&str> = token.split('/').collect();
    let (m, d, y) = match parts.as_slice() {
        [m_str, d_str] => (
            m_str.parse::<u32>().ok()?,
            d_str.parse::<u32>().ok()?,
            today.year(),
        ),
        [m_str, d_str, y_str] => {
            let raw_y = y_str.parse::<i32>().ok()?;
            let full_y = if (24..=99).contains(&raw_y) {
                2000 + raw_y
            } else {
                raw_y
            };
            (
                m_str.parse::<u32>().ok()?,
                d_str.parse::<u32>().ok()?,
                full_y,
            )
        }
        _ => return None,
    };
    NaiveDate::from_ymd_opt(y, m, d)
}

fn parse_month_day_pair(words: &[&str], today: NaiveDate) -> Option<NaiveDate> {
    for idx in 0..words.len() {
        if let Some(month) = parse_month(words[idx])
            && let Some(day_tok) = words.get(idx + 1)
            && let Some(day) = parse_day_number(day_tok)
        {
            let explicit_year = words
                .get(idx + 2)
                .and_then(|y| y.parse::<i32>().ok())
                .filter(|y| (2024..=2099).contains(y));
            let year = explicit_year.unwrap_or(today.year());
            let candidate = NaiveDate::from_ymd_opt(year, month, day)?;
            if explicit_year.is_none() && (today - candidate).num_days() > 60 {
                return NaiveDate::from_ymd_opt(year + 1, month, day);
            }
            return Some(candidate);
        }
    }
    None
}

fn parse_anchored_offset(words: &[&str], today: NaiveDate) -> Option<NaiveDate> {
    for idx in 0..words.len() {
        let Some(count) = words[idx]
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=90).contains(n))
        else {
            continue;
        };
        let Some(unit) = words.get(idx + 1) else {
            continue;
        };
        let has_in_prefix = idx > 0 && matches!(words[idx - 1], "in" | "within");
        let has_from_suffix = words.get(idx + 2) == Some(&"from")
            && matches!(words.get(idx + 3).copied(), Some("today" | "now"));
        if !has_in_prefix && !has_from_suffix {
            continue;
        }
        return match *unit {
            "day" | "days" => today.checked_add_days(Days::new(count)),
            "week" | "weeks" => today.checked_add_days(Days::new(count * 7)),
            "month" | "months" => u32::try_from(count)
                .ok()
                .and_then(|m| today.checked_add_months(Months::new(m))),
            _ => None,
        };
    }
    None
}

fn parse_day_number(tok: &str) -> Option<u32> {
    let trimmed = tok
        .strip_suffix("st")
        .or_else(|| tok.strip_suffix("nd"))
        .or_else(|| tok.strip_suffix("rd"))
        .or_else(|| tok.strip_suffix("th"))
        .unwrap_or(tok);
    trimmed.parse::<u32>().ok().filter(|d| (1..=31).contains(d))
}

fn parse_month(s: &str) -> Option<u32> {
    match s {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

fn parse_weekday(s: &str) -> Option<Weekday> {
    match s {
        "mon" | "monday" => Some(Weekday::Mon),
        "tue" | "tues" | "tuesday" => Some(Weekday::Tue),
        "wed" | "wednesday" => Some(Weekday::Wed),
        "thu" | "thur" | "thurs" | "thursday" => Some(Weekday::Thu),
        "fri" | "friday" => Some(Weekday::Fri),
        "sat" | "saturday" => Some(Weekday::Sat),
        "sun" | "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

fn next_weekday_on_or_after(
    today: NaiveDate,
    target: Weekday,
    strict_future: bool,
) -> Option<NaiveDate> {
    let mut cur = if strict_future {
        today.checked_add_days(Days::new(1))?
    } else {
        today
    };
    for _ in 0..7 {
        if cur.weekday() == target {
            return Some(cur);
        }
        cur = cur.checked_add_days(Days::new(1))?;
    }
    None
}

/// Broad evidence of a deadline. The model distinguishes vague cues from dependable ones.
#[must_use]
pub fn has_timing_cue(draft: &ProposalText) -> bool {
    let lower = draft.as_str().to_lowercase();
    let words = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    words.into_iter().any(|w| {
        matches!(
            w,
            "by" | "before"
                | "after"
                | "due"
                | "deadline"
                | "today"
                | "tomorrow"
                | "tonight"
                | "next"
                | "this"
                | "mon"
                | "monday"
                | "tue"
                | "tues"
                | "tuesday"
                | "wed"
                | "wednesday"
                | "thu"
                | "thur"
                | "thursday"
                | "fri"
                | "friday"
                | "sat"
                | "saturday"
                | "sun"
                | "sunday"
                | "january"
                | "february"
                | "march"
                | "april"
                | "may"
                | "june"
                | "july"
                | "august"
                | "september"
                | "october"
                | "november"
                | "december"
                | "eod"
                | "eow"
                | "noon"
                | "midnight"
        ) || (w.len() == 4 && w.starts_with("20") && w.parse::<u16>().is_ok())
    }) || lower.contains('/')
        || lower.contains("from now")
        || lower.contains("within ")
}

/// A first-person default is offered only for an unattributed action.
#[must_use]
pub fn self_offer_fits(draft: &ProposalText) -> bool {
    let s = draft.as_str().to_lowercase();
    let s = s.trim_start_matches("please ");
    [
        "send ",
        "email ",
        "forward ",
        "prepare ",
        "draft ",
        "file ",
        "review ",
        "build ",
        "migrate ",
        "ship ",
        "book ",
        "finish ",
        "call ",
        "share ",
        "submit ",
        "organize ",
        "write ",
    ]
    .iter()
    .any(|v| s.starts_with(v))
        && ![
            "owner:",
            " owns ",
            " will ",
            "i'll ",
            "i’ll ",
            "accepted",
            "agreed",
            "asked ",
            "was assigned",
            "takes this",
        ]
        .iter()
        .any(|v| s.contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn friday_estimates_skip_weekends_and_scale_with_work() {
        let friday = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(WorkSize::Quick.suggested_date(friday).unwrap().day(), 7);
        assert_eq!(WorkSize::Standard.suggested_date(friday).unwrap().day(), 9);
        assert_eq!(WorkSize::Project.suggested_date(friday).unwrap().day(), 18);
        let six_weeks =
            ProposalText::parse("Migrate the warehouse. Estimated effort: 6 weeks.").unwrap();
        assert_eq!(
            WorkSize::Quick.date_for(&six_weeks, friday),
            NaiveDate::from_ymd_opt(2027, 1, 15)
        );
        assert!(WorkSize::Quick.suggested_date(NaiveDate::MAX).is_none());
    }

    #[test]
    fn extract_due_date_handles_self_undertaking_and_rejects_bare_effort() {
        let sun = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let overridden = ProposalText::parse(
            "Email the external vendor quote to Acme. I will take this on and deliver by tomorrow. | Adjustment: Confirm external vendor handoff date before committing",
        )
        .unwrap();
        assert_eq!(
            extract_due_date(&overridden, sun),
            NaiveDate::from_ymd_opt(2026, 11, 30)
        );

        let takes_on = ProposalText::parse("Hans takes this on by Friday.").unwrap();
        assert_eq!(
            extract_due_date(&takes_on, sun),
            NaiveDate::from_ymd_opt(2026, 12, 4)
        );

        for bare_effort in [
            "This will take 3 days.",
            "The quote takes 2 weeks.",
            "Migrate warehouse. Duration: 3 weeks.",
        ] {
            let p = ProposalText::parse(bare_effort).unwrap();
            assert_eq!(extract_due_date(&p, sun), None, "{bare_effort}");
        }

        let dated_with_effort =
            ProposalText::parse("I will ship the report by 2026-12-04. Duration: 2 days.").unwrap();
        assert_eq!(
            extract_due_date(&dated_with_effort, sun),
            NaiveDate::from_ymd_opt(2026, 12, 4)
        );
    }
}
