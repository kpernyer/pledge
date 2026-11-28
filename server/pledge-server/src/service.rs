use std::collections::VecDeque;
use std::sync::Arc;

use chrono::Utc;
use pledge_domain::{
    ActivityChannel, ActivityDirection, ActivityEvent, Adjustment, AdjustmentChoice,
    ClarificationRound, Command, CommitmentId, CommitmentRecord, DialogContext, DisplayName,
    Forecast, HistoryLimit, LearningTrace, Likelihood, MonitorSnapshot, OrgId, OrgName, OrgStats,
    OrgView, Organisation, OutcomeStatus, OwnerName, PhoneNumber, PrimitiveError, ProposalText,
    ProviderMessageId, Session, SessionState, SmsBody, TopicLabel, User, UserId, build_model_input,
};
use pledge_inference::{FallbackSmsComposer, InferenceError, ModelClient, SmsComposer};
use pledge_store::{Store, StoreError};
use pledge_transport::{OutboundMessage, Transport, TransportError};
use thiserror::Error;
use tokio::sync::RwLock;
use tracing::info;

const MAX_ACTIVITY_EVENTS: usize = 100;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("inference error: {0}")]
    Inference(#[from] InferenceError),
    #[error("transport error: {0}")]
    Transport(#[from] TransportError),
    #[error("invalid reply body: {0}")]
    InvalidReply(#[from] PrimitiveError),
}

/// Core application service connecting SMS sessions, the commitment ledger,
/// the local decision model, and the outbound messaging transport.
#[derive(Clone)]
pub struct AppService {
    model: Arc<dyn ModelClient>,
    composer: Arc<dyn SmsComposer>,
    store: Arc<dyn Store>,
    transport: Arc<dyn Transport>,
    activity: Arc<RwLock<VecDeque<ActivityEvent>>>,
}

impl AppService {
    #[must_use]
    pub fn new(
        model: Arc<dyn ModelClient>,
        store: Arc<dyn Store>,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self::with_composer(model, Arc::new(FallbackSmsComposer), store, transport)
    }

    #[must_use]
    pub fn with_composer(
        model: Arc<dyn ModelClient>,
        composer: Arc<dyn SmsComposer>,
        store: Arc<dyn Store>,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self {
            model,
            composer,
            store,
            transport,
            activity: Arc::new(RwLock::new(VecDeque::with_capacity(MAX_ACTIVITY_EVENTS))),
        }
    }

    /// Appends a live activity event to the bounded server monitor ring buffer.
    pub async fn record_activity(&self, event: ActivityEvent) {
        let mut guard = self.activity.write().await;
        if guard.len() >= MAX_ACTIVITY_EVENTS {
            guard.pop_front();
        }
        guard.push_back(event);
    }

    /// Returns the live server monitor snapshot (most recent events first).
    pub async fn monitor_snapshot(&self) -> MonitorSnapshot {
        let guard = self.activity.read().await;
        let events: Vec<ActivityEvent> = guard.iter().rev().cloned().collect();
        MonitorSnapshot {
            total_events: events.len(),
            events,
        }
    }

    #[must_use]
    pub fn model_backend(&self) -> String {
        self.model.backend_name()
    }

    #[must_use]
    pub fn transport_name(&self) -> &'static str {
        self.transport.transport_name()
    }

    /// Direct forecast API (without creating an SMS session).
    pub async fn forecast_direct(
        &self,
        phone: Option<&PhoneNumber>,
        proposal: &ProposalText,
    ) -> Result<Forecast, ServiceError> {
        let history = match phone {
            Some(p) => {
                self.store
                    .list_recent_outcomes(p, HistoryLimit::MAX)
                    .await?
            }
            None => Vec::new(),
        };
        let prompt = build_model_input(proposal, &history, HistoryLimit::MAX);
        let forecast = self.model.forecast(&prompt).await?;
        Ok(forecast)
    }

    /// Exports anonymized, labeled traces from all closed commitments for continuous learning.
    pub async fn export_learning_traces(&self) -> Result<Vec<LearningTrace>, ServiceError> {
        let closed = self.store.list_all_closed_commitments().await?;
        Ok(closed
            .iter()
            .filter_map(CommitmentRecord::to_learning_trace)
            .collect())
    }

    /// Creates a new `Organisation` in the backing store.
    pub async fn create_organisation(&self, name: OrgName) -> Result<Organisation, ServiceError> {
        let org = Organisation {
            id: OrgId::generate(),
            name,
            created_at: Utc::now(),
        };
        self.store.create_org(org.clone()).await?;
        Ok(org)
    }

    /// Enrolls (or updates) a `User` identified by their E.164 `PhoneNumber` in an `Organisation`.
    pub async fn enroll_user(
        &self,
        org_id: &OrgId,
        phone: PhoneNumber,
        display_name: DisplayName,
        verified: bool,
    ) -> Result<User, ServiceError> {
        if self.store.get_org(org_id).await?.is_none() {
            return Err(ServiceError::Store(StoreError::NotFound(
                CommitmentId::parse("C-ORG").unwrap_or_else(|_| CommitmentId::generate()),
            )));
        }
        let now = Utc::now();
        let existing = self.store.get_user_by_phone(&phone).await?;
        let user = User {
            id: existing.map_or_else(UserId::generate, |u| u.id),
            org_id: org_id.clone(),
            phone,
            display_name,
            verified_at: if verified { Some(now) } else { None },
            opted_out: false,
            created_at: now,
        };
        self.store.upsert_user(user.clone()).await?;
        Ok(user)
    }

    /// Lists all users belonging to an `Organisation`.
    pub async fn list_org_users(&self, org_id: &OrgId) -> Result<Vec<User>, ServiceError> {
        Ok(self.store.list_org_users(org_id).await?)
    }

    /// Builds a live read-only snapshot of an `Organisation` (members, open/closed commitments, stats).
    pub async fn org_view(&self, org_id: &OrgId) -> Result<Option<OrgView>, ServiceError> {
        let Some(org) = self.store.get_org(org_id).await? else {
            return Ok(None);
        };
        let mut users = self.store.list_org_users(org_id).await?;
        users.sort_by(|a, b| a.display_name.as_str().cmp(b.display_name.as_str()));

        let mut open_commitments = self.store.list_open_org_commitments(org_id).await?;
        open_commitments.sort_by_key(|c| std::cmp::Reverse(c.created_at));

        let mut closed: Vec<CommitmentRecord> = self
            .store
            .list_all_closed_commitments()
            .await?
            .into_iter()
            .filter(|c| c.org_id.as_ref() == Some(org_id))
            .collect();
        closed.sort_by_key(|c| std::cmp::Reverse(c.observed_at.unwrap_or(c.created_at)));

        let mut stats = OrgStats {
            open_count: open_commitments.len(),
            closed_count: closed.len(),
            ..OrgStats::default()
        };
        for record in &closed {
            match &record.outcome {
                OutcomeStatus::DeliveredOnTime => stats.on_time_count += 1,
                OutcomeStatus::DeliveredLate { .. } | OutcomeStatus::DeliveredWithRework { .. } => {
                    stats.late_count += 1;
                }
                OutcomeStatus::Missed { .. } => stats.missed_count += 1,
                OutcomeStatus::Open | OutcomeStatus::Cancelled => {}
            }
            if record.to_learning_trace().is_some() {
                stats.learning_trace_count += 1;
            }
        }

        closed.truncate(10);
        let recent_activity: Vec<ActivityEvent> = {
            let guard = self.activity.read().await;
            guard
                .iter()
                .rev()
                .filter(|e| e.org_id.as_ref() == Some(org_id))
                .take(10)
                .cloned()
                .collect()
        };
        Ok(Some(OrgView {
            org,
            users,
            open_commitments,
            recent_closed: closed,
            stats,
            recent_activity,
        }))
    }

    /// Vonage webhook idempotency check: returns `true` if `message_uuid` is new, `false` if duplicate.
    pub async fn record_inbound_message_uuid(
        &self,
        message_uuid: &ProviderMessageId,
    ) -> Result<bool, ServiceError> {
        Ok(self.store.record_message_if_new(message_uuid).await?)
    }

    /// Processes an inbound SMS, updates session/ledger state, and sends the reply via `Transport`.
    /// Respects Vonage `STOP` opt-out compliance: opted-out users receive no outbound messages until `START`.
    pub async fn handle_inbound_sms(
        &self,
        from: &PhoneNumber,
        raw_body: &str,
    ) -> Result<Option<SmsBody>, ServiceError> {
        let cmd = Command::parse(raw_body);
        let pre_user = self.store.get_user_by_phone(from).await?;
        self.record_activity(ActivityEvent {
            timestamp: Utc::now(),
            channel: ActivityChannel::VonageWebhook,
            direction: ActivityDirection::Inbound,
            org_id: pre_user.as_ref().map(|u| u.org_id.clone()),
            phone: Some(from.clone()),
            actor: pre_user.as_ref().map(|u| u.display_name.clone()),
            summary: raw_body.trim().to_string(),
        })
        .await;

        if let Some(user) = pre_user
            && user.opted_out
            && cmd != Command::OptIn
        {
            info!(from = %from, "ignoring inbound message from opted-out user");
            return Ok(None);
        }

        let reply = self.process_message(from, raw_body).await?;
        self.transport
            .send(OutboundMessage {
                to: from.clone(),
                body: reply.clone(),
            })
            .await?;

        let post_user = self.store.get_user_by_phone(from).await?;
        self.record_activity(ActivityEvent {
            timestamp: Utc::now(),
            channel: ActivityChannel::VonageWebhook,
            direction: ActivityDirection::Outbound,
            org_id: post_user.as_ref().map(|u| u.org_id.clone()),
            phone: Some(from.clone()),
            actor: post_user.as_ref().map(|u| u.display_name.clone()),
            summary: reply.as_str().to_string(),
        })
        .await;

        Ok(Some(reply))
    }

    /// Joins the live server session from the CLI (`POST /api/v1/chat`), sharing the exact same
    /// org memory and model backend as Vonage SMS/WhatsApp without sending an outbound SMS.
    pub async fn handle_cli_chat(
        &self,
        from: &PhoneNumber,
        raw_body: &str,
    ) -> Result<SmsBody, ServiceError> {
        let pre_user = self.store.get_user_by_phone(from).await?;
        self.record_activity(ActivityEvent {
            timestamp: Utc::now(),
            channel: ActivityChannel::CliChat,
            direction: ActivityDirection::Inbound,
            org_id: pre_user.as_ref().map(|u| u.org_id.clone()),
            phone: Some(from.clone()),
            actor: pre_user.as_ref().map(|u| u.display_name.clone()),
            summary: raw_body.trim().to_string(),
        })
        .await;

        let reply = self.process_message(from, raw_body).await?;
        let post_user = self.store.get_user_by_phone(from).await?;
        self.record_activity(ActivityEvent {
            timestamp: Utc::now(),
            channel: ActivityChannel::CliChat,
            direction: ActivityDirection::Outbound,
            org_id: post_user.as_ref().map(|u| u.org_id.clone()),
            phone: Some(from.clone()),
            actor: post_user.as_ref().map(|u| u.display_name.clone()),
            summary: reply.as_str().to_string(),
        })
        .await;

        Ok(reply)
    }

    /// Forgiving multi-turn session-handling logic returning the validated SMS reply body.
    pub async fn process_message(
        &self,
        from: &PhoneNumber,
        raw_body: &str,
    ) -> Result<SmsBody, ServiceError> {
        let now = Utc::now();
        let mut session = self
            .store
            .get_session(from)
            .await?
            .unwrap_or_else(|| Session::new(from.clone(), now));

        let command = Command::parse(raw_body);
        info!(from = %from, command = ?command, "handling inbound SMS");

        let reply = match command {
            Command::Empty | Command::Help => SmsBody::parse(help_text())?,
            Command::ProposalTooLong => SmsBody::parse(
                "That message is a bit too long for an SMS check. Try summarizing who, what, and when in under 2000 characters.",
            )?,
            Command::Status => self.render_status(from, &session).await?,
            Command::OptOut => self.handle_opt_out(from, true).await?,
            Command::OptIn => self.handle_opt_out(from, false).await?,
            Command::CreateOrg {
                org_name,
                display_name,
            } => self.handle_create_org(from, org_name, display_name).await?,
            Command::JoinOrg {
                org_id,
                display_name,
            } => self.handle_join_org(from, &org_id, display_name).await?,
            Command::SandboxJoin => SmsBody::parse(
                "Welcome to Pledge! You're connected.\nTo share memory with your team, reply: JOIN ORG-XXXX YourName (or CREATE YourOrg | YourName) — or just text a promise anytime.",
            )?,
            Command::RecordDone { id } => {
                self.record_outcome_reply(from, &id, OutcomeStatus::DeliveredOnTime)
                    .await?
            }
            Command::RecordLate { id, note } => {
                self.record_outcome_reply(from, &id, OutcomeStatus::DeliveredLate { note })
                    .await?
            }
            Command::RecordMissed { id, note } => {
                self.record_outcome_reply(from, &id, OutcomeStatus::Missed { note })
                    .await?
            }
            Command::Cancel => {
                session.state = SessionState::Idle;
                session.updated_at = now;
                self.store.save_session(session).await?;
                SmsBody::parse("Cancelled. No commitment was logged.")?
            }
            Command::Confirm => self.handle_confirm(from, session, now).await?,
            Command::ApplyAdjustment(choice) => {
                self.handle_apply_adjustment(from, session, choice, now)
                    .await?
            }
            Command::Proposal(incoming) => {
                self.handle_proposal_turn(from, session, incoming, now)
                    .await?
            }
        };

        Ok(reply)
    }

    async fn handle_opt_out(
        &self,
        from: &PhoneNumber,
        opt_out: bool,
    ) -> Result<SmsBody, ServiceError> {
        if let Some(mut user) = self.store.get_user_by_phone(from).await? {
            user.opted_out = opt_out;
            self.store.upsert_user(user).await?;
        }
        let msg = if opt_out {
            "You're opted out of Pledge messages. Reply START anytime to re-enable."
        } else {
            "Welcome back! Pledge messages are re-enabled."
        };
        Ok(SmsBody::parse(msg)?)
    }

    async fn handle_create_org(
        &self,
        from: &PhoneNumber,
        org_name: OrgName,
        display_name: DisplayName,
    ) -> Result<SmsBody, ServiceError> {
        let org = self.create_organisation(org_name).await?;
        // Receiving this message via Vonage proves possession of `from`.
        let user = self
            .enroll_user(&org.id, from.clone(), display_name, true)
            .await?;
        Ok(SmsBody::parse(&format!(
            "Created {} ({}) and added {} as verified member.\nTeammates can join by texting: JOIN {} <Your Name>",
            org.name, org.id, user.display_name, org.id
        ))?)
    }

    async fn handle_join_org(
        &self,
        from: &PhoneNumber,
        org_id: &OrgId,
        display_name: DisplayName,
    ) -> Result<SmsBody, ServiceError> {
        let Some(org) = self.store.get_org(org_id).await? else {
            return Ok(SmsBody::parse(&format!(
                "Could not find organisation {org_id}. Check the code or text CREATE <Org Name> | <Your Name>."
            ))?);
        };
        let user = self
            .enroll_user(&org.id, from.clone(), display_name, true)
            .await?;
        Ok(SmsBody::parse(&format!(
            "Welcome {}, you're now verified in {} ({}). Your team's commitment memory is shared here.",
            user.display_name, org.name, org.id
        ))?)
    }

    async fn handle_confirm(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        match std::mem::replace(&mut session.state, SessionState::Idle) {
            SessionState::AwaitingConfirmation { proposal, forecast } => {
                let id = CommitmentId::generate();
                let badge = forecast.success_likelihood().sms_badge();
                let user = self.store.get_user_by_phone(from).await?;
                let org_id = user.as_ref().map(|u| u.org_id.clone());
                let logged_by = user.as_ref().map(|u| u.display_name.clone());
                let org_member_names: Vec<DisplayName> = if let Some(oid) = &org_id {
                    self.store
                        .list_org_users(oid)
                        .await?
                        .into_iter()
                        .map(|u| u.display_name)
                        .collect()
                } else {
                    Vec::new()
                };
                let responsible = DialogContext::extract_responsible(
                    &proposal,
                    &org_member_names,
                    logged_by.as_ref(),
                );
                let counterparty = DialogContext::extract_counterparty(&proposal);
                let record = CommitmentRecord {
                    id: id.clone(),
                    org_id,
                    owner_phone: from.clone(),
                    responsible,
                    counterparty,
                    logged_by,
                    proposal,
                    predicted_likelihood: forecast.success_likelihood(),
                    created_at: now,
                    observed_at: None,
                    outcome: OutcomeStatus::Open,
                };
                self.store.save_commitment(record).await?;
                let parked_note = format_parked_hint(&session);
                session.updated_at = now;
                self.store.save_session(session).await?;

                Ok(SmsBody::parse(&format!(
                    "Tracked as {id} ({badge}).\nWhen it wraps up, text DONE {id}, LATE {id}, or MISSED {id}.{parked_note}"
                ))?)
            }
            SessionState::Clarifying {
                draft,
                round,
                last_forecast,
            } => {
                let ctx = self
                    .build_dialog_context(from, &draft, &last_forecast, Some(round), now, None)
                    .await?;
                let reply = self.composer.compose_reply(&ctx).await;
                session.state = SessionState::Clarifying {
                    draft,
                    round,
                    last_forecast,
                };
                session.updated_at = now;
                self.store.save_session(session).await?;
                Ok(reply)
            }
            SessionState::Idle => Ok(SmsBody::parse(
                "No pending commitment yet. Text a promise (who, what, due date) and I'll check it with you.",
            )?),
        }
    }

    async fn handle_apply_adjustment(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        choice: AdjustmentChoice,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        match std::mem::replace(&mut session.state, SessionState::Idle) {
            SessionState::AwaitingConfirmation { proposal, forecast } => {
                let offered_len = forecast.recommended_adjustments().len().min(usize::from(
                    pledge_domain::primitives::MAX_ADJUSTMENT_CHOICES,
                ));

                if let Some(adjustment) = forecast
                    .recommended_adjustments()
                    .get(choice.as_index())
                    .filter(|_| choice.as_index() < offered_len)
                    .cloned()
                {
                    let updated = proposal.apply_adjustment(&adjustment).unwrap_or(proposal);
                    return self
                        .evaluate_candidate(
                            from,
                            session,
                            updated,
                            Some(ClarificationRound::FIRST),
                            now,
                            Some(&adjustment),
                        )
                        .await;
                }

                session.state = SessionState::AwaitingConfirmation { proposal, forecast };
                session.updated_at = now;
                self.store.save_session(session).await?;

                let msg = if offered_len == 0 {
                    "No suggested adjustment to apply — reply YES/KEEP to lock it in, text a tweak, or NO to drop.".to_string()
                } else if offered_len == 1 {
                    format!(
                        "Option {choice} isn't listed — reply 1 to apply the suggestion, text your own tweak, YES/KEEP to lock in as-is, or NO to drop."
                    )
                } else {
                    format!(
                        "Option {choice} isn't listed — reply 1-{offered_len} to apply a suggestion, text your own tweak, YES/KEEP to lock in as-is, or NO to drop."
                    )
                };
                Ok(SmsBody::parse(&msg)?)
            }
            SessionState::Clarifying {
                draft,
                round,
                last_forecast,
            } => {
                let ctx = self
                    .build_dialog_context(from, &draft, &last_forecast, Some(round), now, None)
                    .await?;
                let reply = self.composer.compose_reply(&ctx).await;
                session.state = SessionState::Clarifying {
                    draft,
                    round,
                    last_forecast,
                };
                session.updated_at = now;
                self.store.save_session(session).await?;
                Ok(reply)
            }
            SessionState::Idle => Ok(SmsBody::parse(
                "No pending commitment to adjust. Text a promise (who, what, due date) and I'll check it with you.",
            )?),
        }
    }

    async fn handle_proposal_turn(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        incoming: ProposalText,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        let mut topic_note: Option<String> = None;

        // 1. If the user mentions a parked topic by name, swap it back in cleanly.
        if let Some(resumed) = session.resume_matching_parked(&incoming, now) {
            topic_note = Some(format!("(Picking back up {resumed}.)"));
        } else if is_distinct_new_topic(&session.state, &incoming) {
            // 2. If the user introduces a clearly different receiving party, park the current topic
            //    so both topics stay live in TursoDB instead of colliding.
            if let Some(parked) = session.park_active(now) {
                topic_note = Some(format!("(Parked {parked} for later.)"));
            }
        } else if session.is_stale_at(now) {
            // 3. If a pending draft/confirmation is from an earlier session (>10 min idle),
            //    acknowledge it explicitly instead of silently merging the new message onto it.
            let reply = match &session.state {
                SessionState::Clarifying { draft, .. } => {
                    let preview = short_preview(draft.as_str(), 100);
                    format!(
                        "Quick heads-up — we still have an unfinished draft from last session: \"{preview}\".\nReply with the missing detail to continue it, or NO to drop it and start fresh."
                    )
                }
                SessionState::AwaitingConfirmation { proposal, .. } => {
                    let preview = short_preview(proposal.as_str(), 100);
                    format!(
                        "Quick heads-up — we still have a pending promise from last session: \"{preview}\".\nReply YES to track it, text a tweak, or NO to drop it and start fresh."
                    )
                }
                SessionState::Idle => unreachable!(),
            };
            session.updated_at = now;
            self.store.save_session(session).await?;
            return Ok(SmsBody::parse(&reply)?);
        }

        let (candidate, next_round) =
            match std::mem::replace(&mut session.state, SessionState::Idle) {
                SessionState::Clarifying { draft, round, .. } => {
                    let merged = draft.merge_clarification(&incoming).unwrap_or(incoming);
                    (merged, round.next())
                }
                SessionState::AwaitingConfirmation { proposal, .. } => {
                    let merged = proposal.merge_clarification(&incoming).unwrap_or(incoming);
                    (merged, Some(ClarificationRound::FIRST))
                }
                SessionState::Idle => (incoming, Some(ClarificationRound::FIRST)),
            };

        let reply = self
            .evaluate_candidate(from, session, candidate, next_round, now, None)
            .await?;

        if let Some(note) = topic_note {
            let combined: String = format!("{note}\n{reply}")
                .chars()
                .take(pledge_domain::primitives::MAX_SMS_CHARS)
                .collect();
            Ok(SmsBody::parse(&combined)?)
        } else {
            Ok(reply)
        }
    }

    async fn evaluate_candidate(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        candidate: ProposalText,
        next_round: Option<ClarificationRound>,
        now: chrono::DateTime<Utc>,
        applied_adjustment: Option<&Adjustment>,
    ) -> Result<SmsBody, ServiceError> {
        let user = self.store.get_user_by_phone(from).await?;
        let history = if let Some(u) = &user {
            self.store
                .list_recent_org_outcomes(&u.org_id, HistoryLimit::MAX)
                .await?
        } else {
            self.store
                .list_recent_outcomes(from, HistoryLimit::MAX)
                .await?
        };
        let model_input = build_model_input(&candidate, &history, HistoryLimit::MAX);
        let forecast = self.model.forecast(&model_input).await?;

        if forecast.success_likelihood() == Likelihood::OutOfScope {
            if let Some(round) = next_round {
                let ctx = self
                    .build_dialog_context(from, &candidate, &forecast, Some(round), now, None)
                    .await?;
                let reply = self.composer.compose_reply(&ctx).await;
                session.state = SessionState::Clarifying {
                    draft: candidate,
                    round,
                    last_forecast: forecast,
                };
                session.updated_at = now;
                self.store.save_session(session).await?;
                return Ok(reply);
            }

            session.state = SessionState::Idle;
            session.updated_at = now;
            self.store.save_session(session).await?;
            return Ok(SmsBody::parse(
                "Let's start fresh — try texting it in one line, like: \"Hans will send the Oslo Bank contract by Nov 30.\"",
            )?);
        }

        let ctx = self
            .build_dialog_context(from, &candidate, &forecast, None, now, applied_adjustment)
            .await?;
        let sms_reply = self.composer.compose_reply(&ctx).await;

        session.state = SessionState::AwaitingConfirmation {
            proposal: candidate,
            forecast,
        };
        session.updated_at = now;
        self.store.save_session(session).await?;
        Ok(sms_reply)
    }

    async fn build_dialog_context(
        &self,
        from: &PhoneNumber,
        proposal: &ProposalText,
        forecast: &Forecast,
        clarification_round: Option<ClarificationRound>,
        now: chrono::DateTime<Utc>,
        applied_adjustment: Option<&Adjustment>,
    ) -> Result<DialogContext, ServiceError> {
        let user = self.store.get_user_by_phone(from).await?;
        let mut recent_owners: Vec<OwnerName> = Vec::new();

        // Prefer real teammates from the user's Organisation first!
        if let Some(u) = &user {
            let teammates = self.store.list_org_users(&u.org_id).await?;
            for member in teammates {
                if member.phone != *from
                    && let Ok(owner) = OwnerName::parse(member.display_name.as_str())
                    && !recent_owners
                        .iter()
                        .any(|o| o.as_str().eq_ignore_ascii_case(owner.as_str()))
                {
                    recent_owners.push(owner);
                }
            }
        }

        let mut combined_records = if let Some(u) = &user {
            let mut open = self.store.list_open_org_commitments(&u.org_id).await?;
            let closed = self
                .store
                .list_recent_org_outcomes(&u.org_id, HistoryLimit::MAX)
                .await?;
            open.extend(closed);
            open
        } else {
            let mut open = self.store.list_open_commitments(from).await?;
            let closed = self
                .store
                .list_recent_outcomes(from, HistoryLimit::MAX)
                .await?;
            open.extend(closed);
            open
        };

        for owner in DialogContext::extract_recent_owners(&combined_records, 2) {
            if recent_owners.len() >= 2 {
                break;
            }
            if !recent_owners
                .iter()
                .any(|o| o.as_str().eq_ignore_ascii_case(owner.as_str()))
            {
                recent_owners.push(owner);
            }
        }
        recent_owners.truncate(2);
        let _ = &mut combined_records;

        Ok(DialogContext {
            proposal: proposal.clone(),
            forecast: forecast.clone(),
            clarification_round,
            recent_owners,
            suggested_dates: DialogContext::suggest_dates(now),
            counterparty: DialogContext::extract_counterparty(proposal),
            applied_adjustment: applied_adjustment.cloned(),
        })
    }

    async fn render_status(
        &self,
        from: &PhoneNumber,
        session: &Session,
    ) -> Result<SmsBody, ServiceError> {
        let user = self.store.get_user_by_phone(from).await?;
        let (org_header, open, recent) = if let Some(u) = &user {
            let org_name = self
                .store
                .get_org(&u.org_id)
                .await?
                .map(|o| format!("{} ({})", o.name, o.id));
            let open = self.store.list_open_org_commitments(&u.org_id).await?;
            let recent = self
                .store
                .list_recent_org_outcomes(&u.org_id, HistoryLimit::MAX)
                .await?;
            (org_name, open, recent)
        } else {
            let open = self.store.list_open_commitments(from).await?;
            let recent = self
                .store
                .list_recent_outcomes(from, HistoryLimit::MAX)
                .await?;
            (None, open, recent)
        };

        let mut drafts: Vec<String> = Vec::new();
        match &session.state {
            SessionState::Clarifying { draft, .. } => {
                let label = TopicLabel::from_proposal(draft);
                drafts.push(format!(
                    "- {label} (needs a detail): {}",
                    short_preview(draft.as_str(), 70)
                ));
            }
            SessionState::AwaitingConfirmation { proposal, forecast } => {
                let label = TopicLabel::from_proposal(proposal);
                drafts.push(format!(
                    "- {label} (ready to track, {}): {}",
                    forecast.success_likelihood().sms_badge(),
                    short_preview(proposal.as_str(), 70)
                ));
            }
            SessionState::Idle => {}
        }
        for parked in &session.parked_topics {
            let preview = match &parked.state {
                SessionState::Clarifying { draft, .. } => short_preview(draft.as_str(), 70),
                SessionState::AwaitingConfirmation { proposal, .. } => {
                    short_preview(proposal.as_str(), 70)
                }
                SessionState::Idle => continue,
            };
            drafts.push(format!("- {} (parked): {preview}", parked.label));
        }

        if open.is_empty() && recent.is_empty() && drafts.is_empty() {
            return Ok(SmsBody::parse(
                "All clear — no open commitments or drafts yet. Text a promise whenever you're ready.",
            )?);
        }

        let mut lines = Vec::new();
        if let Some(header) = org_header {
            lines.push(format!("Org: {header}"));
        }
        if !open.is_empty() {
            lines.push(format!("Open commitments ({}):", open.len()));
            for c in &open {
                lines.push(format!(
                    "- {} [{}]: {}",
                    c.id,
                    c.predicted_likelihood.sms_badge(),
                    c.proposal
                ));
            }
        }
        if !recent.is_empty() {
            lines.push(format!("Recent outcomes ({}):", recent.len()));
            for c in recent.iter().take(3) {
                lines.push(format!(
                    "- {} ({}): {}",
                    c.id,
                    c.outcome.summary(),
                    short_preview(c.proposal.as_str(), 60)
                ));
            }
        }
        if !drafts.is_empty() {
            lines.push("In-progress topics:".to_string());
            lines.extend(drafts);
        }
        if !open.is_empty() {
            lines.push("Close one with: DONE <ID> | LATE <ID> | MISSED <ID>".to_string());
        }

        let joined: String = lines
            .join("\n")
            .chars()
            .take(pledge_domain::primitives::MAX_SMS_CHARS)
            .collect();
        Ok(SmsBody::parse(&joined)?)
    }

    async fn record_outcome_reply(
        &self,
        from: &PhoneNumber,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<SmsBody, ServiceError> {
        let result = if let Some(user) = self.store.get_user_by_phone(from).await? {
            match self
                .store
                .record_org_outcome(&user.org_id, id, outcome.clone())
                .await
            {
                Ok(updated) => Ok(updated),
                Err(StoreError::NotFound(_)) => self.store.record_outcome(from, id, outcome).await,
                Err(err) => Err(err),
            }
        } else {
            self.store.record_outcome(from, id, outcome).await
        };

        match result {
            Ok(updated) => Ok(SmsBody::parse(&format!(
                "Recorded {} as: {}. Future forecasts will factor this in.",
                updated.id,
                updated.outcome.summary()
            ))?),
            Err(StoreError::NotFound(_)) => Ok(SmsBody::parse(&format!(
                "Could not find commitment {id}. Text STATUS to list open commitments."
            ))?),
            Err(err) => Err(ServiceError::Store(err)),
        }
    }
}

fn is_distinct_new_topic(state: &SessionState, incoming: &ProposalText) -> bool {
    let active_proposal = match state {
        SessionState::Clarifying { draft, .. } => draft,
        SessionState::AwaitingConfirmation { proposal, .. } => proposal,
        SessionState::Idle => return false,
    };

    let lower = incoming.as_str().to_ascii_lowercase();
    let explicit_new_topic = [
        "add a commitment",
        "new commitment",
        "another commitment",
        "add a promise",
        "new promise",
        "new topic",
        "separate commitment",
        "different topic",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase));
    if explicit_new_topic {
        return true;
    }

    let Some(active_party) = DialogContext::extract_counterparty(active_proposal) else {
        return false;
    };
    let Some(new_party) = DialogContext::extract_counterparty(incoming) else {
        return false;
    };
    !active_party
        .as_str()
        .eq_ignore_ascii_case(new_party.as_str())
}

fn format_parked_hint(session: &Session) -> String {
    if session.parked_topics.is_empty() {
        return String::new();
    }
    let labels: Vec<&str> = session
        .parked_topics
        .iter()
        .map(|t| t.label.as_str())
        .collect();
    format!(
        "\n(Still parked: {} — mention one anytime to pick back up.)",
        labels.join(", ")
    )
}

fn short_preview(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{truncated}…")
    }
}

const fn help_text() -> &'static str {
    "Pledge — Commitment Reality-Check\n\
     - Text a promise (who, what, due date) — if anything is missing I'll ask\n\
     - Reply 1-3 (or ADJUST) to apply a suggestion, text your own tweak, YES/KEEP to lock in, or NO to drop\n\
     - STATUS: list open commitments\n\
     - DONE <ID> / LATE <ID> / MISSED <ID>: log outcome"
}
