use std::fmt::Write as _;
use std::io::{self, Write as _};

use chrono::{DateTime, Local, Utc};
use pledge_domain::{
    ActivityChannel, ActivityDirection, ActivityEvent, DisplayName, EndpointUrl, Likelihood,
    MonitorSnapshot, OrgId, OrgName, OrgView, Organisation, OtpCode, OutcomeStatus, PhoneNumber,
    PollInterval, RequestTimeout, TwoFactorChallenge, TwoFactorVerifyResult, User,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct HealthInfo {
    pub status: String,
    pub model_backend: String,
    pub transport: String,
    pub webhook_signature_enforced: bool,
}

/// Calls `POST /api/v1/orgs` on a running `pledge serve` instance.
pub async fn create_org_remote(
    server_url: &EndpointUrl,
    name: &OrgName,
) -> Result<Organisation, Box<dyn std::error::Error>> {
    let client = build_http_client()?;
    let url = format!("{}/api/v1/orgs", server_url.as_str());
    let resp = client
        .post(&url)
        .json(&serde_json::json!({ "name": name.as_str() }))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("server returned {status}: {body}").into());
    }
    Ok(resp.json::<Organisation>().await?)
}

/// Calls `POST /api/v1/orgs/{org_id}/users` on a running `pledge serve` instance.
pub async fn join_org_remote(
    server_url: &EndpointUrl,
    org_id: &OrgId,
    phone: &PhoneNumber,
    display_name: &DisplayName,
) -> Result<User, Box<dyn std::error::Error>> {
    let client = build_http_client()?;
    let url = format!("{}/api/v1/orgs/{}/users", server_url.as_str(), org_id);
    let resp = client
        .post(&url)
        .json(&serde_json::json!({
            "phone": phone.as_str(),
            "display_name": display_name.as_str(),
            "verified": true,
        }))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("server returned {status}: {body}").into());
    }
    Ok(resp.json::<User>().await?)
}

/// Triggers a Vonage 2FA OTP challenge (`POST /api/v1/orgs/{org_id}/2fa/start`) and verifies
/// the 6-digit code entered by the user (`POST /api/v1/orgs/{org_id}/2fa/verify`).
pub async fn join_org_with_2fa_remote(
    server_url: &EndpointUrl,
    org_id: &OrgId,
    phone: &PhoneNumber,
    display_name: &DisplayName,
    preset_code: Option<&OtpCode>,
) -> Result<TwoFactorVerifyResult, Box<dyn std::error::Error>> {
    let client = build_http_client()?;
    let start_url = format!("{}/api/v1/orgs/{}/2fa/start", server_url.as_str(), org_id);
    let resp = client
        .post(&start_url)
        .json(&serde_json::json!({
            "phone": phone.as_str(),
            "display_name": display_name.as_str(),
        }))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("2FA trigger failed ({status}): {body}").into());
    }
    let challenge = resp.json::<TwoFactorChallenge>().await?;
    println!(
        "Sent Vonage 2FA challenge ({:?}, req={}) to +{}.",
        challenge.delivery, challenge.request_id, challenge.phone
    );

    let code = if let Some(c) = preset_code {
        c.clone()
    } else {
        print!("Enter 6-digit Vonage 2FA code: ");
        io::stdout().flush()?;
        let mut raw = String::new();
        io::stdin().read_line(&mut raw)?;
        OtpCode::parse(&raw)?
    };

    let verify_url = format!("{}/api/v1/orgs/{}/2fa/verify", server_url.as_str(), org_id);
    let check_resp = client
        .post(&verify_url)
        .json(&serde_json::json!({
            "phone": phone.as_str(),
            "code": code.as_str(),
        }))
        .send()
        .await?;
    let outcome = check_resp.json::<TwoFactorVerifyResult>().await?;
    Ok(outcome)
}

/// Interactive CLI session connected live to a running `pledge serve` (`POST /api/v1/chat`),
/// sharing the exact same org memory and local model as Vonage SMS/WhatsApp participants.
pub async fn chat_remote(
    server_url: &EndpointUrl,
    phone: &PhoneNumber,
) -> Result<(), Box<dyn std::error::Error>> {
    #[derive(Deserialize)]
    struct ChatResp {
        reply: String,
    }

    let client = build_http_client()?;
    let url = format!("{}/api/v1/chat", server_url.as_str());
    println!("Pledge Live Session ({phone}) -> {}", server_url.as_str());
    println!(
        "Type messages just like SMS/WhatsApp (e.g. `JOIN ORG-5347 Alice`, `What is cooking?`, or a promise). Type `quit` to exit.\n"
    );

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("YOU> ");
        io::stdout().flush()?;
        line.clear();
        if stdin.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("quit") || trimmed.eq_ignore_ascii_case("exit") {
            break;
        }
        if trimmed.is_empty() {
            continue;
        }
        let resp = client
            .post(&url)
            .json(&serde_json::json!({
                "phone": phone.as_str(),
                "text": trimmed,
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            println!("\n[Server Error {status}] {body}\n");
            continue;
        }
        let chat = resp.json::<ChatResp>().await?;
        println!("\n[Pledge]\n{}\n", chat.reply);
    }
    Ok(())
}

/// Streams a live server-wide monitor showing ALL incoming & outgoing traffic (`GET /api/v1/monitor`).
pub async fn monitor_remote(
    server_url: &EndpointUrl,
    interval: PollInterval,
    once: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let client = build_http_client()?;
    let mon_url = format!("{}/api/v1/monitor", server_url.as_str());
    let health_url = format!("{}/health", server_url.as_str());

    loop {
        let health_info = match client
            .get(&health_url)
            .send()
            .await
            .ok()
            .filter(|r| r.status().is_success())
        {
            Some(r) => r.json::<HealthInfo>().await.ok(),
            None => None,
        };

        let resp = client.get(&mon_url).send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("server returned {status}: {body}").into());
        }
        let snapshot = resp.json::<MonitorSnapshot>().await?;
        let rendered =
            render_monitor_dashboard(&snapshot, health_info.as_ref(), Utc::now(), interval);

        let mut stdout = io::stdout().lock();
        if !once {
            write!(stdout, "\x1b[2J\x1b[H")?;
        }
        write!(stdout, "{rendered}")?;
        stdout.flush()?;

        if once {
            return Ok(());
        }

        tokio::select! {
            () = tokio::time::sleep(interval.as_duration()) => {}
            _ = tokio::signal::ctrl_c() => {
                return Ok(());
            }
        }
    }
}

/// Renders a crisp ANSI terminal dashboard for the server-wide live traffic monitor.
#[must_use]
pub fn render_monitor_dashboard(
    snapshot: &MonitorSnapshot,
    health: Option<&HealthInfo>,
    refreshed_at: DateTime<Utc>,
    interval: PollInterval,
) -> String {
    let mut out = String::with_capacity(2048);
    let local_time = refreshed_at.with_timezone(&Local).format("%H:%M:%S");

    let _ = writeln!(
        out,
        "\x1b[1;35mPLEDGE LIVE SERVER MONITOR\x1b[0m  \x1b[2m({} events) · Updated {local_time} · every {}s · Ctrl-C to exit\x1b[0m",
        snapshot.total_events,
        interval.as_duration().as_secs()
    );
    if let Some(h) = health {
        let sig_badge = if h.webhook_signature_enforced {
            "\x1b[32mHS256 JWT ENFORCED\x1b[0m"
        } else {
            "\x1b[33mSANDBOX (JWT optional)\x1b[0m"
        };
        let _ = writeln!(
            out,
            "\x1b[2mModel:\x1b[0m {}   \x1b[2mTransport:\x1b[0m {}   \x1b[2mVonage Security:\x1b[0m {sig_badge}",
            short_model_name(&h.model_backend),
            h.transport
        );
    }
    let _ = writeln!(out, "{}", "─".repeat(92));

    if snapshot.events.is_empty() {
        let _ = writeln!(
            out,
            "  \x1b[2m(waiting for incoming Vonage SMS/WhatsApp or CLI chat messages…)\x1b[0m\n"
        );
        return out;
    }

    for ev in snapshot.events.iter().take(25) {
        write_activity_line(&mut out, ev);
    }
    let _ = writeln!(out);
    out
}

/// Streams a live-updating ANSI terminal dashboard for an `Organisation` from a running `pledge serve`.
pub async fn watch_org_remote(
    server_url: &EndpointUrl,
    org_id: &OrgId,
    interval: PollInterval,
    once: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let client = build_http_client()?;
    let view_url = format!("{}/api/v1/orgs/{}/view", server_url.as_str(), org_id);
    let health_url = format!("{}/health", server_url.as_str());

    loop {
        let health_info = match client
            .get(&health_url)
            .send()
            .await
            .ok()
            .filter(|r| r.status().is_success())
        {
            Some(r) => r.json::<HealthInfo>().await.ok(),
            None => None,
        };

        let resp = client.get(&view_url).send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("server returned {status}: {body}").into());
        }
        let view = resp.json::<OrgView>().await?;
        let rendered = render_org_dashboard(&view, health_info.as_ref(), Utc::now(), interval);

        let mut stdout = io::stdout().lock();
        if !once {
            write!(stdout, "\x1b[2J\x1b[H")?;
        }
        write!(stdout, "{rendered}")?;
        stdout.flush()?;

        if once {
            return Ok(());
        }

        tokio::select! {
            () = tokio::time::sleep(interval.as_duration()) => {}
            _ = tokio::signal::ctrl_c() => {
                return Ok(());
            }
        }
    }
}

/// Renders a crisp ANSI terminal view of an `Organisation`'s live shared memory.
#[must_use]
pub fn render_org_dashboard(
    view: &OrgView,
    health: Option<&HealthInfo>,
    refreshed_at: DateTime<Utc>,
    interval: PollInterval,
) -> String {
    let mut out = String::with_capacity(2048);
    let local_time = refreshed_at.with_timezone(&Local).format("%H:%M:%S");

    let _ = writeln!(
        out,
        "\x1b[1;36mPLEDGE LIVE ORG VIEW\x1b[0m  \x1b[1m{}\x1b[0m \x1b[2m({})\x1b[0m   \x1b[2mUpdated {local_time} · every {}s · Ctrl-C to exit\x1b[0m",
        view.org.name,
        view.org.id,
        interval.as_duration().as_secs()
    );

    if let Some(h) = health {
        let sig_badge = if h.webhook_signature_enforced {
            "\x1b[32mHS256 JWT ENFORCED\x1b[0m"
        } else {
            "\x1b[33mSANDBOX (JWT optional)\x1b[0m"
        };
        let _ = writeln!(
            out,
            "\x1b[2mModel:\x1b[0m {}   \x1b[2mTransport:\x1b[0m {}   \x1b[2mVonage Security:\x1b[0m {sig_badge}",
            short_model_name(&h.model_backend),
            h.transport
        );
    }

    let rate = view
        .stats
        .on_time_rate_pct()
        .map_or_else(|| "—".to_string(), |p| format!("{p}%"));
    let _ = writeln!(out, "{}", "─".repeat(84));
    let _ = writeln!(
        out,
        "  \x1b[1mOpen:\x1b[0m {:<4}  \x1b[1mClosed:\x1b[0m {:<4}  \x1b[32mOn-Time:\x1b[0m {:<4}  \x1b[33mLate:\x1b[0m {:<4}  \x1b[31mMissed:\x1b[0m {:<4}  \x1b[1mReliability:\x1b[0m {:<5}  \x1b[35mLearning Traces:\x1b[0m {}",
        view.stats.open_count,
        view.stats.closed_count,
        view.stats.on_time_count,
        view.stats.late_count,
        view.stats.missed_count,
        rate,
        view.stats.learning_trace_count
    );
    let _ = writeln!(out, "{}", "─".repeat(84));

    let _ = writeln!(out, "\n\x1b[1mTEAM MEMBERS ({})\x1b[0m", view.users.len());
    if view.users.is_empty() {
        let _ = writeln!(
            out,
            "  \x1b[2m(no members yet — text JOIN {} <Name> or run `pledge org join`)\x1b[0m",
            view.org.id
        );
    } else {
        for user in &view.users {
            let status = if user.opted_out {
                "\x1b[31mOPTED OUT\x1b[0m"
            } else if user.verified_at.is_some() {
                "\x1b[32mVERIFIED\x1b[0m"
            } else {
                "\x1b[33mPENDING\x1b[0m"
            };
            let _ = writeln!(
                out,
                "  {:<18} {:<16} {}",
                truncate(user.display_name.as_str(), 18),
                user.phone,
                status
            );
        }
    }

    write_commitments_section(&mut out, view);

    let _ = writeln!(out);
    out
}

fn write_commitments_section(out: &mut String, view: &OrgView) {
    let _ = writeln!(
        out,
        "\n\x1b[1mOPEN COMMITMENTS ({})\x1b[0m",
        view.open_commitments.len()
    );
    if view.open_commitments.is_empty() {
        let _ = writeln!(out, "  \x1b[2m(no open commitments right now)\x1b[0m");
    } else {
        for c in &view.open_commitments {
            let badge = likelihood_badge(c.predicted_likelihood);
            let created = c.created_at.with_timezone(&Local).format("%H:%M");
            let meta = format_commitment_meta(c);
            let _ = writeln!(
                out,
                "  \x1b[1m{:<8}\x1b[0m {}  \x1b[2m[{created}]\x1b[0m  {}",
                c.id,
                badge,
                truncate(c.proposal.as_str(), 58)
            );
            if !meta.is_empty() {
                let _ = writeln!(out, "           \x1b[2m{meta}\x1b[0m");
            }
        }
    }

    let _ = writeln!(
        out,
        "\n\x1b[1mRECENT CLOSED OUTCOMES (SHARED MEMORY)\x1b[0m"
    );
    if view.recent_closed.is_empty() {
        let _ = writeln!(
            out,
            "  \x1b[2m(none closed yet — text DONE/LATE/MISSED <ID> to feed org memory)\x1b[0m"
        );
    } else {
        for c in &view.recent_closed {
            let outcome_badge = match &c.outcome {
                OutcomeStatus::DeliveredOnTime => "\x1b[32mDONE  \x1b[0m",
                OutcomeStatus::DeliveredLate { .. } => "\x1b[33mLATE  \x1b[0m",
                OutcomeStatus::DeliveredWithRework { .. } => "\x1b[33mREWORK\x1b[0m",
                OutcomeStatus::Missed { .. } => "\x1b[31mMISSED\x1b[0m",
                OutcomeStatus::Cancelled => "\x1b[2mCANCEL\x1b[0m",
                OutcomeStatus::Open => "\x1b[2mOPEN  \x1b[0m",
            };
            let meta = format_commitment_meta(c);
            let _ = writeln!(
                out,
                "  \x1b[1m{:<8}\x1b[0m {}  {}",
                c.id,
                outcome_badge,
                truncate(c.proposal.as_str(), 64)
            );
            if !meta.is_empty() {
                let _ = writeln!(out, "           \x1b[2m{meta}\x1b[0m");
            }
        }
    }

    if !view.recent_activity.is_empty() {
        let _ = writeln!(out, "\n\x1b[1mLIVE ACTIVITY FEED\x1b[0m");
        for ev in view.recent_activity.iter().take(6) {
            write_activity_line(out, ev);
        }
    }
}

fn write_activity_line(out: &mut String, ev: &ActivityEvent) {
    let ts = ev.timestamp.with_timezone(&Local).format("%H:%M:%S");
    let dir = match ev.direction {
        ActivityDirection::Inbound => "\x1b[36mIN \x1b[0m",
        ActivityDirection::Outbound => "\x1b[32mOUT\x1b[0m",
        ActivityDirection::System => "\x1b[33mSYS\x1b[0m",
    };
    let chan = match ev.channel {
        ActivityChannel::VonageWebhook => "VONAGE",
        ActivityChannel::CliChat => "CLI   ",
        ActivityChannel::AdminApi => "ADMIN ",
    };
    let who = ev.actor.as_ref().map_or_else(
        || {
            ev.phone
                .as_ref()
                .map_or_else(|| "system".to_string(), ToString::to_string)
        },
        ToString::to_string,
    );
    let org_tag = ev
        .org_id
        .as_ref()
        .map_or_else(|| "—".to_string(), ToString::to_string);
    let single_line = ev.summary.replace('\n', " ↵ ");
    let _ = writeln!(
        out,
        "  \x1b[2m{ts}\x1b[0m {dir} \x1b[2m[{chan}]\x1b[0m \x1b[1m{:<10}\x1b[0m \x1b[2m({:<8})\x1b[0m {}",
        truncate(&who, 10),
        org_tag,
        truncate(&single_line, 56)
    );
}

fn format_commitment_meta(c: &pledge_domain::CommitmentRecord) -> String {
    let mut parts = Vec::new();
    if let Some(owner) = &c.responsible {
        parts.push(format!("responsible: {owner}"));
    }
    if let Some(party) = &c.counterparty {
        parts.push(format!("for: {party}"));
    }
    if let Some(by) = &c.logged_by {
        parts.push(format!("logged by: {by}"));
    }
    parts.join(" · ")
}

fn likelihood_badge(likelihood: Likelihood) -> &'static str {
    match likelihood {
        Likelihood::High => "\x1b[32mHIGH  \x1b[0m",
        Likelihood::Medium => "\x1b[33mMEDIUM\x1b[0m",
        Likelihood::Low => "\x1b[31mLOW   \x1b[0m",
        Likelihood::OutOfScope => "\x1b[35mSCOPE \x1b[0m",
    }
}

fn short_model_name(raw: &str) -> &str {
    let before_at = raw.split('@').next().unwrap_or(raw);
    before_at.rsplit('/').next().unwrap_or(before_at)
}

fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let prefix: String = s.chars().take(keep).collect();
    format!("{prefix}…")
}

fn build_http_client() -> Result<reqwest::Client, Box<dyn std::error::Error>> {
    Ok(reqwest::Client::builder()
        .timeout(RequestTimeout::DEFAULT_TRANSPORT.as_duration())
        .build()?)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use pledge_domain::{
        DisplayName, OrgId, OrgName, OrgStats, OrgView, Organisation, PhoneNumber, PollInterval,
        User, UserId,
    };

    use super::{HealthInfo, render_org_dashboard};

    #[test]
    fn dashboard_renders_org_members_and_stats() {
        let org_id = OrgId::parse("ORG-5347").expect("org id");
        let now = Utc::now();
        let view = OrgView {
            org: Organisation {
                id: org_id.clone(),
                name: OrgName::parse("Acme Nordic").expect("name"),
                created_at: now,
            },
            users: vec![User {
                id: UserId::generate(),
                org_id,
                phone: PhoneNumber::parse("+46701112233").expect("phone"),
                display_name: DisplayName::parse("Alice").expect("display"),
                verified_at: Some(now),
                opted_out: false,
                created_at: now,
            }],
            open_commitments: Vec::new(),
            recent_closed: Vec::new(),
            stats: OrgStats {
                open_count: 1,
                closed_count: 2,
                on_time_count: 2,
                late_count: 0,
                missed_count: 0,
                learning_trace_count: 2,
            },
            recent_activity: Vec::new(),
        };
        let health = HealthInfo {
            status: "ok".to_string(),
            model_backend: "openai-compat(/tmp/Qwen3.5-4B)".to_string(),
            transport: "vonage-whatsapp".to_string(),
            webhook_signature_enforced: true,
        };
        let output = render_org_dashboard(&view, Some(&health), now, PollInterval::DEFAULT);
        assert!(output.contains("Acme Nordic"));
        assert!(output.contains("ORG-5347"));
        assert!(output.contains("Alice"));
        assert!(output.contains("100%"));
        assert!(output.contains("HS256 JWT ENFORCED"));
    }
}
