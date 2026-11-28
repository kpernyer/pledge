use std::sync::Arc;

use chrono::Utc;
use pledge_domain::{
    Adjustment, AdjustmentChoice, ClarificationRound, Command, CommitmentId, CommitmentRecord,
    DialogContext, Forecast, HistoryLimit, LearningTrace, Likelihood, OutcomeStatus, PhoneNumber,
    PrimitiveError, ProposalText, Session, SessionState, SmsBody, TopicLabel, build_model_input,
};
use pledge_inference::{FallbackSmsComposer, InferenceError, ModelClient, SmsComposer};
use pledge_store::{Store, StoreError};
use pledge_transport::{OutboundMessage, Transport, TransportError};
use thiserror::Error;
use tracing::info;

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

    /// Processes an inbound SMS, updates session/ledger state, and sends the reply via `Transport`.
    pub async fn handle_inbound_sms(
        &self,
        from: &PhoneNumber,
        raw_body: &str,
    ) -> Result<SmsBody, ServiceError> {
        let reply = self.process_message(from, raw_body).await?;
        self.transport
            .send(OutboundMessage {
                to: from.clone(),
                body: reply.clone(),
            })
            .await?;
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
                let record = CommitmentRecord {
                    id: id.clone(),
                    owner_phone: from.clone(),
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
        let history = self
            .store
            .list_recent_outcomes(from, HistoryLimit::MAX)
            .await?;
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
        let mut combined_records = self.store.list_open_commitments(from).await?;
        let recent_closed = self
            .store
            .list_recent_outcomes(from, HistoryLimit::MAX)
            .await?;
        combined_records.extend(recent_closed);

        Ok(DialogContext {
            proposal: proposal.clone(),
            forecast: forecast.clone(),
            clarification_round,
            recent_owners: DialogContext::extract_recent_owners(&combined_records, 2),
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
        let open = self.store.list_open_commitments(from).await?;
        let recent = self
            .store
            .list_recent_outcomes(from, HistoryLimit::MAX)
            .await?;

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
        match self.store.record_outcome(from, id, outcome).await {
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
