use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use chrono::{Local, Utc};
use pledge_domain::{
    AcceptanceEvidence, ActivityChannel, ActivityDirection, ActivityEvent, Adjustment,
    AdjustmentChoice, ClarificationRound, Command, CommitmentId, CommitmentRecord, DialogContext,
    DisplayName, Forecast, HistoryLimit, LearningTrace, Likelihood, MonitorSnapshot, OrgId,
    OrgName, OrgStats, OrgView, Organisation, OtpAttemptBudget, OtpCode, OutcomeStatus, OwnerName,
    PendingTwoFactorChallenge, PhoneNumber, PrimitiveError, ProposalText, ProviderMessageId,
    SearchQuery, Session, SessionState, SmsBody, ThreadRecency, TopicLabel, TwoFactorChallenge,
    TwoFactorDeliveryMethod, TwoFactorVerifyResult, User, UserId, VerificationWindow,
    VerifyRequestId, build_model_input,
};
use pledge_domain::{DraftOffer, RiskDriver, RiskList, WorkSize, self_offer_fits};
use pledge_inference::jev::{DraftGap, JevReader};
use pledge_inference::{
    FallbackSmsComposer, FallbackWorldKnowledgeClient, GeminiDecisionClient, InferenceError,
    ModelClient, SmsComposer, SmsLiveIntent, WorldKnowledgeClient,
};
use pledge_store::{Store, StoreError};
use pledge_transport::{OutboundMessage, Transport, TransportError, TwoFactorVerifier};
use thiserror::Error;
use tokio::sync::RwLock;
use tracing::{info, warn};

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
    #[error("organisation {0} not found")]
    OrgNotFound(OrgId),
    #[error("2FA verification required for {0} — complete Vonage OTP check first")]
    TwoFactorRequired(PhoneNumber),
}

/// Core application service connecting SMS sessions, the commitment ledger,
/// the local decision model, open-world grounding, and Vonage messaging/2FA.
#[derive(Clone)]
pub struct AppService {
    pub(crate) model: Arc<dyn ModelClient>,
    jev: Option<Arc<JevReader>>,
    gemini_decision: Option<Arc<GeminiDecisionClient>>,
    world: Arc<dyn WorldKnowledgeClient>,
    composer: Arc<dyn SmsComposer>,
    pub(crate) store: Arc<dyn Store>,
    pub(crate) transport: Arc<dyn Transport>,
    two_factor_verifier: Option<Arc<dyn TwoFactorVerifier>>,
    pending_2fa: Arc<RwLock<HashMap<PhoneNumber, PendingTwoFactorChallenge>>>,
    activity: Arc<RwLock<VecDeque<ActivityEvent>>>,
    dialog_locks: Arc<[tokio::sync::Mutex<()>; 64]>,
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
            jev: None,
            gemini_decision: None,
            world: Arc::new(FallbackWorldKnowledgeClient),
            two_factor_verifier: None,
            pending_2fa: Arc::new(RwLock::new(HashMap::new())),
            dialog_locks: Arc::new(std::array::from_fn(|_| tokio::sync::Mutex::new(()))),
            model,
            composer,
            store,
            transport,
            activity: Arc::new(RwLock::new(VecDeque::with_capacity(MAX_ACTIVITY_EVENTS))),
        }
    }

    #[must_use]
    pub fn with_sms_reader(mut self, reader: Option<Arc<JevReader>>) -> Self {
        self.jev = reader;
        self
    }

    #[must_use]
    pub fn with_gemini_decision(mut self, client: Option<Arc<GeminiDecisionClient>>) -> Self {
        self.gemini_decision = client;
        self
    }

    #[must_use]
    pub fn with_world_knowledge(mut self, world: Arc<dyn WorldKnowledgeClient>) -> Self {
        self.world = world;
        self
    }

    #[must_use]
    pub fn with_two_factor_verifier(
        mut self,
        verifier: Option<Arc<dyn TwoFactorVerifier>>,
    ) -> Self {
        self.two_factor_verifier = verifier;
        self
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
        let mut extras = Vec::new();
        if self.jev.is_some() {
            extras.push("Jev".to_string());
        }
        if self.gemini_decision.is_some() {
            extras.push("Gemini-Decision-1".to_string());
        }
        let world_summary = self.world.provider_summary();
        if world_summary != "offline-fallback" {
            extras.push(format!("World:{world_summary}"));
        }
        let base = self.model.backend_name();
        if extras.is_empty() {
            base
        } else {
            format!("{base} + {}", extras.join(" + "))
        }
    }

    #[must_use]
    pub fn transport_name(&self) -> &'static str {
        self.transport.transport_name()
    }

    /// Direct commitment forecast API (without creating an SMS session).
    ///
    /// Requires evidence of owner acceptance before issuing a commitment forecast;
    /// unaccepted assignments, unanswered requests, or silent nods return an `OutOfScope`
    /// clarification prompt. Call `assess_draft_feasibility` for conditional what-if reads.
    pub async fn forecast_direct(
        &self,
        phone: Option<&PhoneNumber>,
        proposal: &ProposalText,
    ) -> Result<Forecast, ServiceError> {
        if let Some(clarify) = AcceptanceEvidence::evaluate(proposal).to_clarification_forecast() {
            return Ok(clarify);
        }
        self.assess_draft_feasibility(phone, proposal).await
    }

    /// Conditional draft feasibility assessment (evaluates the deliverable, deadline, constraints,
    /// and history as a hypothetical draft without assuming or recording an accepted promise).
    pub async fn assess_draft_feasibility(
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
        let forecast = self
            .model
            .forecast(&prompt)
            .await?
            .enforce_fixed_deadline_constraints(proposal);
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

    /// Step 1 & 2 of Vonage 2FA (`Trigger` + `Delivery`): registers the user as pending verification
    /// (`verified_at: None`) and delivers a 2FA code via Vonage Verify v2 or Vonage Messages API v1.
    pub async fn start_two_factor(
        &self,
        org_id: &OrgId,
        phone: PhoneNumber,
        display_name: DisplayName,
    ) -> Result<TwoFactorChallenge, ServiceError> {
        let Some(org) = self.store.get_org(org_id).await? else {
            return Err(ServiceError::OrgNotFound(org_id.clone()));
        };
        let _unverified = self
            .enroll_user(&org.id, phone.clone(), display_name.clone(), false)
            .await?;

        let now = Utc::now();
        let window = VerificationWindow::five_minutes_from(now);

        let (request_id, delivery, expected_local_otp) =
            if let Some(verifier) = &self.two_factor_verifier {
                match verifier.start_verification(&phone).await {
                    Ok(req_id) => (req_id, TwoFactorDeliveryMethod::VonageVerifyV2, None),
                    Err(err) => {
                        warn!(
                            error = %err,
                            "Vonage Verify v2 start failed; falling back to Vonage Messages OTP"
                        );
                        let code = OtpCode::generate();
                        self.deliver_messages_otp(&org, &phone, &code).await?;
                        (
                            VerifyRequestId::generate(),
                            TwoFactorDeliveryMethod::VonageMessagesOtp,
                            Some(code),
                        )
                    }
                }
            } else {
                let code = OtpCode::generate();
                self.deliver_messages_otp(&org, &phone, &code).await?;
                (
                    VerifyRequestId::generate(),
                    TwoFactorDeliveryMethod::VonageMessagesOtp,
                    Some(code),
                )
            };

        let pending = PendingTwoFactorChallenge {
            request_id: request_id.clone(),
            org_id: org.id.clone(),
            phone: phone.clone(),
            display_name: display_name.clone(),
            delivery,
            expected_local_otp,
            window,
            attempts: OtpAttemptBudget::INITIAL,
        };
        self.pending_2fa
            .write()
            .await
            .insert(phone.clone(), pending);

        self.record_activity(ActivityEvent {
            timestamp: now,
            channel: ActivityChannel::AdminApi,
            direction: ActivityDirection::System,
            org_id: Some(org.id.clone()),
            phone: Some(phone.clone()),
            actor: Some(display_name),
            summary: format!("2FA challenge triggered ({delivery:?}, req={request_id})"),
        })
        .await;

        Ok(TwoFactorChallenge {
            request_id,
            org_id: org.id,
            phone,
            delivery,
            expires_at: window.expires_at(),
        })
    }

    async fn deliver_messages_otp(
        &self,
        org: &Organisation,
        phone: &PhoneNumber,
        code: &OtpCode,
    ) -> Result<(), ServiceError> {
        let body = SmsBody::parse(&format!(
            "Pledge 2FA code for {} ({}): {} (expires in 5 min). Enter in CLI or reply VERIFY {}.",
            org.name, org.id, code, code
        ))?;
        self.transport
            .send(OutboundMessage {
                to: phone.clone(),
                body,
            })
            .await?;
        Ok(())
    }

    /// Step 3 & 4 of Vonage 2FA (`Verification` + `Result`): checks the submitted 6-digit code
    /// and either grants access (`verified_at = Some(now)`) or denies access.
    pub async fn verify_two_factor(
        &self,
        expected_org: Option<&OrgId>,
        phone: &PhoneNumber,
        code: &OtpCode,
    ) -> Result<TwoFactorVerifyResult, ServiceError> {
        let now = Utc::now();
        let mut guard = self.pending_2fa.write().await;
        let Some(mut challenge) = guard.remove(phone) else {
            return Ok(TwoFactorVerifyResult {
                access_granted: false,
                reason: "no pending 2FA challenge for this phone".to_string(),
                user: None,
            });
        };

        if let Some(org_id) = expected_org
            && *org_id != challenge.org_id
        {
            guard.insert(phone.clone(), challenge);
            return Ok(TwoFactorVerifyResult {
                access_granted: false,
                reason: "2FA challenge belongs to a different organisation".to_string(),
                user: None,
            });
        }

        if !challenge.window.is_active_at(now) {
            return Ok(TwoFactorVerifyResult {
                access_granted: false,
                reason: "2FA verification code has expired — trigger a new challenge".to_string(),
                user: None,
            });
        }

        if !challenge.attempts.consume_one() {
            return Ok(TwoFactorVerifyResult {
                access_granted: false,
                reason: "maximum 2FA verification attempts exceeded".to_string(),
                user: None,
            });
        }

        drop(guard);

        let matched = match challenge.delivery {
            TwoFactorDeliveryMethod::VonageVerifyV2 => {
                if let Some(verifier) = &self.two_factor_verifier {
                    verifier.check_code(&challenge.request_id, code).await?
                } else {
                    false
                }
            }
            TwoFactorDeliveryMethod::VonageMessagesOtp => challenge
                .expected_local_otp
                .as_ref()
                .is_some_and(|expected| expected.verify_constant_time(code)),
        };

        if matched {
            let user = self
                .enroll_user(
                    &challenge.org_id,
                    challenge.phone.clone(),
                    challenge.display_name.clone(),
                    true,
                )
                .await?;
            self.record_activity(ActivityEvent {
                timestamp: now,
                channel: ActivityChannel::AdminApi,
                direction: ActivityDirection::System,
                org_id: Some(challenge.org_id),
                phone: Some(challenge.phone),
                actor: Some(challenge.display_name),
                summary: "2FA verified — access granted".to_string(),
            })
            .await;
            Ok(TwoFactorVerifyResult {
                access_granted: true,
                reason: "2FA verified — access granted".to_string(),
                user: Some(user),
            })
        } else {
            let remaining = challenge.attempts.remaining();
            let org_id = challenge.org_id.clone();
            let actor = challenge.display_name.clone();
            if !challenge.attempts.is_exhausted() {
                self.pending_2fa
                    .write()
                    .await
                    .insert(phone.clone(), challenge);
            }
            self.record_activity(ActivityEvent {
                timestamp: now,
                channel: ActivityChannel::AdminApi,
                direction: ActivityDirection::System,
                org_id: Some(org_id),
                phone: Some(phone.clone()),
                actor: Some(actor),
                summary: format!("2FA denied — invalid code ({remaining} attempt(s) left)"),
            })
            .await;
            Ok(TwoFactorVerifyResult {
                access_granted: false,
                reason: format!("invalid 2FA code ({remaining} attempt(s) remaining)"),
                user: None,
            })
        }
    }

    /// Enforces that `phone` has completed 2FA verification in `org_id` before viewing protected org data.
    pub async fn verify_member_access(
        &self,
        org_id: &OrgId,
        phone: &PhoneNumber,
    ) -> Result<(), ServiceError> {
        let Some(user) = self.store.get_user_by_phone(phone).await? else {
            return Err(ServiceError::TwoFactorRequired(phone.clone()));
        };
        if user.org_id != *org_id || user.verified_at.is_none() {
            return Err(ServiceError::TwoFactorRequired(phone.clone()));
        }
        Ok(())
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
        if let Some(u) = &pre_user
            && u.verified_at.is_none()
            && !matches!(Command::parse(raw_body), Command::VerifyOtp { .. })
        {
            return Err(ServiceError::TwoFactorRequired(from.clone()));
        }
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
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        from.hash(&mut hasher);
        let bucket = usize::try_from(hasher.finish() % 64).unwrap_or_default();
        let _turn = self.dialog_locks[bucket].lock().await;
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
            Command::VerifyOtp { code } => self.handle_verify_otp_sms(from, &code).await?,
            Command::AskWorld(query) => self.handle_world_query(&session, &query).await?,
            Command::MorningBrief => self.render_morning_brief_sms(from, &session, now).await?,
            Command::ConfirmOnTrack { id } => self.handle_confirm_on_track(from, &id, now).await?,
            Command::RequestMoreTime { id, update } => {
                self.handle_request_more_time(from, &id, &update, now)
                    .await?
            }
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
                self.cancel_active_thread(from, &mut session, now).await?;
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

    async fn handle_verify_otp_sms(
        &self,
        from: &PhoneNumber,
        code: &OtpCode,
    ) -> Result<SmsBody, ServiceError> {
        let outcome = self.verify_two_factor(None, from, code).await?;
        if let Some(user) = outcome.user {
            Ok(SmsBody::parse(&format!(
                "2FA verified! Access granted for {} in {}. Shared commitment memory is now unlocked.",
                user.display_name, user.org_id
            ))?)
        } else {
            Ok(SmsBody::parse(&format!(
                "2FA verification denied: {}.",
                outcome.reason
            ))?)
        }
    }

    async fn handle_world_query(
        &self,
        session: &Session,
        query: &SearchQuery,
    ) -> Result<SmsBody, ServiceError> {
        let answer = self.world.answer_sms(query).await;
        let active_subject = match &session.state {
            SessionState::Clarifying { draft, .. } => Some(DialogContext::concise_subject(draft)),
            SessionState::AwaitingConfirmation { proposal, .. } => {
                Some(DialogContext::concise_subject(proposal))
            }
            SessionState::Idle => None,
        };
        let Some(subject) = active_subject else {
            return Ok(answer);
        };
        let combined: String = format!(
            "{answer}\n(In regards to \"{subject}\" — your commitment draft is still saved; reply anytime to continue it.)"
        )
        .chars()
        .take(pledge_domain::primitives::MAX_SMS_CHARS)
        .collect();
        Ok(SmsBody::parse(&combined)?)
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

    async fn cancel_active_thread(
        &self,
        from: &PhoneNumber,
        session: &mut Session,
        now: chrono::DateTime<Utc>,
    ) -> Result<(), ServiceError> {
        let feedback_subject = match &session.state {
            SessionState::Clarifying {
                offer: Some(offer), ..
            } => Some(crate::collaboration::draft_offer_subject(offer)),
            SessionState::AwaitingConfirmation { forecast, .. }
                if !forecast.recommended_adjustments().is_empty() =>
            {
                Some(pledge_domain::SuggestionSubject::RiskAdjustmentMenu {
                    prior_likelihood: forecast.success_likelihood(),
                    options: forecast.recommended_adjustments().to_vec(),
                })
            }
            _ => None,
        };
        let active_draft = match &session.state {
            SessionState::Clarifying { draft, .. } => Some(draft.clone()),
            SessionState::AwaitingConfirmation { proposal, .. } => Some(proposal.clone()),
            SessionState::Idle => None,
        };
        let (tid, orig, revs) = session.take_active_trajectory();
        if let (Some(subject), Some(orig_msg)) = (feedback_subject, orig.or(active_draft)) {
            self.record_feedback_event(
                from,
                &tid,
                None,
                orig_msg,
                subject,
                pledge_domain::SuggestionResolution::DismissedOrCancelled,
                now,
            )
            .await?;
        }
        self.persist_abandoned_trajectory(from, &tid, revs).await
    }

    async fn handle_confirm(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        match std::mem::replace(&mut session.state, SessionState::Idle) {
            SessionState::AwaitingConfirmation { proposal, forecast } => {
                self.lock_confirmed_commitment(from, session, proposal, forecast, now)
                    .await
            }
            SessionState::Clarifying {
                draft,
                round,
                last_forecast,
                offer,
            } => {
                if let Some(suggestion) = &offer {
                    let prev_at = Some(session.updated_at);
                    if suggestion.is_past(now.with_timezone(&Local).date_naive()) {
                        return self
                            .evaluate_candidate(
                                from,
                                session,
                                draft,
                                Some(ClarificationRound::FIRST),
                                now,
                                prev_at,
                                None,
                            )
                            .await;
                    }
                    let orig = session
                        .active_original_draft
                        .clone()
                        .unwrap_or_else(|| draft.clone());
                    self.record_feedback_event(
                        from,
                        &session.active_thread_id,
                        None,
                        orig,
                        crate::collaboration::draft_offer_subject(suggestion),
                        pledge_domain::SuggestionResolution::AcceptedAsOffered,
                        now,
                    )
                    .await?;
                    let updated = suggestion.apply(&draft)?;
                    return self
                        .evaluate_candidate(
                            from,
                            session,
                            updated,
                            Some(ClarificationRound::FIRST),
                            now,
                            prev_at,
                            None,
                        )
                        .await;
                }
                let ctx = self
                    .build_dialog_context(
                        from,
                        &draft,
                        &last_forecast,
                        Some(round),
                        now,
                        Some(session.updated_at),
                        None,
                    )
                    .await?;
                let reply = self.composer.compose_reply(&ctx).await;
                session.state = SessionState::Clarifying {
                    draft,
                    round,
                    last_forecast,
                    offer,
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

    async fn lock_confirmed_commitment(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        proposal: ProposalText,
        forecast: Forecast,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        let id = CommitmentId::generate();
        let badge = forecast.success_likelihood().sms_badge();
        let user = self.store.get_user_by_phone(from).await?;
        let org_id = user.as_ref().map(|u| u.org_id.clone());
        let logged_by = user.as_ref().map(|u| u.display_name.clone());
        let org_users = if let Some(oid) = &org_id {
            self.store.list_org_users(oid).await?
        } else {
            Vec::new()
        };
        let org_member_names: Vec<DisplayName> =
            org_users.iter().map(|u| u.display_name.clone()).collect();
        let responsible =
            DialogContext::extract_responsible(&proposal, &org_member_names, logged_by.as_ref());
        let (responsible_user_id, responsible_phone) =
            crate::collaboration::resolve_responsible_member(
                responsible.as_ref(),
                &org_users,
                user.as_ref(),
            );
        let counterparty = DialogContext::extract_counterparty(&proposal);
        let today = now.with_timezone(&Local).date_naive();
        let due_date = pledge_domain::extract_due_date(&proposal, today);
        let window = due_date.and_then(|d| crate::collaboration::window_for_due_date(now, d));
        let has_fixed_deadline = pledge_domain::proposal_has_rigid_deadline(proposal.as_str());

        let (thread_id, orig_draft, draft_revs) = session.take_active_trajectory();
        if matches!(
            forecast.success_likelihood(),
            Likelihood::Medium | Likelihood::Low
        ) && !forecast.recommended_adjustments().is_empty()
            && draft_revs.len() <= 1
        {
            self.record_feedback_event(
                from,
                &thread_id,
                Some(id.clone()),
                orig_draft.unwrap_or_else(|| proposal.clone()),
                pledge_domain::SuggestionSubject::RiskAdjustmentMenu {
                    prior_likelihood: forecast.success_likelihood(),
                    options: forecast.recommended_adjustments().to_vec(),
                },
                pledge_domain::SuggestionResolution::KeptAsWrittenDespiteRisk {
                    likelihood: forecast.success_likelihood(),
                },
                now,
            )
            .await?;
        }

        let pre_commit_revisions = self
            .persist_locked_trajectory(
                &id,
                &thread_id,
                org_id.as_ref(),
                from,
                &proposal,
                &forecast,
                due_date,
                window,
                draft_revs,
                now,
            )
            .await?;

        let record = CommitmentRecord {
            id: id.clone(),
            org_id,
            thread_id: Some(thread_id),
            owner_phone: from.clone(),
            responsible_user_id,
            responsible_phone,
            responsible,
            counterparty,
            logged_by,
            proposal,
            initial_due_date: due_date,
            effective_due_date: due_date,
            window,
            has_fixed_deadline,
            predicted_likelihood: forecast.success_likelihood(),
            model_version: Some(self.current_model_version()),
            pre_commit_revisions,
            renegotiation_count: 0,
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
                    let orig = session
                        .active_original_draft
                        .clone()
                        .unwrap_or_else(|| proposal.clone());
                    self.record_feedback_event(
                        from,
                        &session.active_thread_id,
                        None,
                        orig,
                        pledge_domain::SuggestionSubject::RiskAdjustmentMenu {
                            prior_likelihood: forecast.success_likelihood(),
                            options: forecast.recommended_adjustments().to_vec(),
                        },
                        pledge_domain::SuggestionResolution::SelectedAdjustmentOption {
                            choice,
                            adjustment: adjustment.clone(),
                        },
                        now,
                    )
                    .await?;
                    let prev_at = Some(session.updated_at);
                    let updated = proposal.apply_adjustment(&adjustment).unwrap_or(proposal);
                    return self
                        .evaluate_candidate(
                            from,
                            session,
                            updated,
                            Some(ClarificationRound::FIRST),
                            now,
                            prev_at,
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
                offer,
            } => {
                let ctx = self
                    .build_dialog_context(
                        from,
                        &draft,
                        &last_forecast,
                        Some(round),
                        now,
                        Some(session.updated_at),
                        None,
                    )
                    .await?;
                let reply = if let Some(suggestion) = &offer {
                    ctx.recency
                        .anchor_reply(suggestion.question(&ctx.recent_owners)?, &draft)
                } else {
                    self.composer.compose_reply(&ctx).await
                };
                session.state = SessionState::Clarifying {
                    draft,
                    round,
                    last_forecast,
                    offer,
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

    async fn resume_topic(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        label: &str,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        if let Some(resumed) = session.resume_named(label.trim_end_matches(['.', '!']), now) {
            let reply = match &session.state {
                SessionState::Clarifying {
                    offer: Some(offer),
                    draft,
                    last_forecast,
                    round,
                } => {
                    let ctx = self
                        .build_dialog_context(
                            from,
                            draft,
                            last_forecast,
                            Some(*round),
                            now,
                            None,
                            None,
                        )
                        .await?;
                    offer.question(&ctx.recent_owners)?
                }
                SessionState::Clarifying {
                    last_forecast,
                    round,
                    ..
                } => last_forecast.format_clarification_sms(*round),
                SessionState::AwaitingConfirmation { forecast, .. } => forecast.format_sms(),
                SessionState::Idle => return self.render_status(from, &session).await,
            };
            self.store.save_session(session).await?;
            return Ok(SmsBody::parse(&format!("{resumed}: {reply}"))?);
        }
        self.render_status(from, &session).await
    }

    async fn resolve_owner_reply(
        &self,
        from: &PhoneNumber,
        incoming: ProposalText,
    ) -> Result<ProposalText, ServiceError> {
        Ok(
            match incoming
                .as_str()
                .to_lowercase()
                .trim_end_matches(['.', '!'])
                .trim()
            {
                "me" | "mine" | "i will" | "i'll do it" => {
                    ProposalText::parse("I will take this on.")?
                }
                _ => {
                    let trimmed_in = incoming.as_str().trim();
                    let lower_in = trimmed_in.to_ascii_lowercase();
                    let already_explicit = [" will ", " agreed", " confirmed", " accepted"]
                        .iter()
                        .any(|v| lower_in.contains(v));
                    if !already_explicit
                        && let Some(user) = self.store.get_user_by_phone(from).await?
                        && let Some((member, tail)) = self
                            .store
                            .list_org_users(&user.org_id)
                            .await?
                            .into_iter()
                            .find_map(|m| {
                                let name_len = {
                                    let name = m.display_name.as_str().trim();
                                    if trimmed_in.eq_ignore_ascii_case(name) {
                                        return Some((m, ""));
                                    }
                                    if trimmed_in.len() > name.len()
                                        && trimmed_in
                                            .get(..name.len())
                                            .is_some_and(|head| head.eq_ignore_ascii_case(name))
                                        && trimmed_in.get(name.len()..).is_some_and(|rest| {
                                            rest.starts_with(char::is_whitespace)
                                        })
                                    {
                                        name.len()
                                    } else {
                                        return None;
                                    }
                                };
                                Some((m, trimmed_in.get(name_len..).unwrap_or_default().trim()))
                            })
                    {
                        if member.phone == *from {
                            if tail.is_empty() {
                                ProposalText::parse("I will take this on.")?
                            } else {
                                ProposalText::parse(&format!("I will take this on {tail}."))?
                            }
                        } else if tail.is_empty() {
                            ProposalText::parse(&format!(
                                "Owner: {}. Owner acceptance unconfirmed.",
                                member.display_name
                            ))?
                        } else {
                            ProposalText::parse(&format!(
                                "Owner: {}. Owner acceptance unconfirmed. {tail}",
                                member.display_name
                            ))?
                        }
                    } else {
                        incoming
                    }
                }
            },
        )
    }

    async fn handle_proposal_turn(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        incoming: ProposalText,
        now: chrono::DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        let mut topic_note: Option<String> = None;

        let raw = incoming.as_str();
        let lower = raw.to_lowercase();

        // Live `gemini-decision-1` intent router (0 output tokens, ~200-300ms): catches subtle
        // open-world questions that didn't use an explicit `find information about` / `what is` prefix,
        // without touching or corrupting active commitment drafts.
        if let Some(classifier) = &self.gemini_decision
            && raw.split_whitespace().count() >= 3
            && ![
                "will ", "by ", "due ", "deliver", "send ", "ship ", "new:", "back to ", "resume ",
            ]
            .iter()
            .any(|cue| lower.contains(cue))
            && let Some(SmsLiveIntent::WorldQuestion) = classifier.classify_sms_intent(raw).await
            && let Ok(query) = SearchQuery::parse(raw)
        {
            return self.handle_world_query(&session, &query).await;
        }

        let explicit_new = [
            "new:",
            "new task:",
            "new topic:",
            "also:",
            "separately, ",
            "another thing: ",
            "also, i need to ",
            "also i need to ",
        ]
        .iter()
        .find(|p| lower.starts_with(**p));
        let resume = ["back to ", "resume "]
            .iter()
            .find_map(|p| lower.strip_prefix(p));
        if let Some(label) = resume {
            return self.resume_topic(from, session, label, now).await;
        }
        let incoming = if let Some(prefix) = explicit_new {
            let Some(clean) = raw
                .get(prefix.len()..)
                .and_then(|s| ProposalText::parse(s).ok())
            else {
                return Ok(SmsBody::parse(
                    "What’s the new task? Send NEW: followed by the task.",
                )?);
            };
            clean
        } else {
            incoming
        };
        if explicit_new.is_some()
            || is_distinct_new_topic(&session.state, &incoming) && lower.contains("new commitment")
        {
            topic_note = session
                .park_active(now)
                .map(|parked| format!("(Parked {parked} for later.)"));
        } else if let Some(resumed) = session.resume_matching_parked(&incoming, now) {
            topic_note = Some(format!("(Picking back up {resumed}.)"));
        } else if is_distinct_new_topic(&session.state, &incoming) {
            topic_note = session
                .park_active(now)
                .map(|parked| format!("(Parked {parked} for later.)"));
        } else if session.is_stale_at(now)
            && let Some(reply) = stale_session_reply(&session.state)
        {
            session.updated_at = now;
            self.store.save_session(session).await?;
            return Ok(SmsBody::parse(&reply)?);
        }

        let started_new_or_resumed_topic = topic_note.is_some();
        let previous_turn_at = (!matches!(session.state, SessionState::Idle)
            && !started_new_or_resumed_topic)
            .then_some(session.updated_at);
        let prev_state = std::mem::replace(&mut session.state, SessionState::Idle);
        let thread_id = session.active_thread_id.clone();
        let orig_draft = session.active_original_draft.clone();
        let (candidate, next_round) = self
            .advance_session_candidate(from, &thread_id, orig_draft, prev_state, incoming, now)
            .await?;

        let reply = self
            .evaluate_candidate(
                from,
                session,
                candidate,
                next_round,
                now,
                previous_turn_at,
                None,
            )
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

    async fn advance_session_candidate(
        &self,
        from: &PhoneNumber,
        thread_id: &pledge_domain::ThreadId,
        orig_draft: Option<ProposalText>,
        prev_state: SessionState,
        incoming: ProposalText,
        now: chrono::DateTime<Utc>,
    ) -> Result<(ProposalText, Option<ClarificationRound>), ServiceError> {
        let today = now.with_timezone(&Local).date_naive();
        match prev_state {
            SessionState::Clarifying {
                draft,
                round,
                offer,
                ..
            } => {
                let base_orig = orig_draft.unwrap_or_else(|| draft.clone());
                let merged = if let Some(suggestion) = &offer
                    && let Some(overridden) = suggestion.apply_date_override(&draft, &incoming)?
                {
                    self.record_feedback_event(
                        from,
                        thread_id,
                        None,
                        base_orig,
                        crate::collaboration::draft_offer_subject(suggestion),
                        pledge_domain::SuggestionResolution::DateOverridden {
                            phrase: incoming,
                            resolved_due_date: pledge_domain::extract_due_date(&overridden, today),
                        },
                        now,
                    )
                    .await?;
                    overridden
                } else {
                    let resolved = self.resolve_owner_reply(from, incoming.clone()).await?;
                    if let Some(suggestion) = &offer {
                        let delegated = DialogContext::extract_responsible(&resolved, &[], None);
                        let resolution =
                            if delegated.is_some() || resolved.as_str().contains("Owner:") {
                                pledge_domain::SuggestionResolution::OwnerDelegated {
                                    delegated_to: delegated,
                                }
                            } else {
                                pledge_domain::SuggestionResolution::FreeformRefinement {
                                    text: incoming,
                                }
                            };
                        self.record_feedback_event(
                            from,
                            thread_id,
                            None,
                            base_orig,
                            crate::collaboration::draft_offer_subject(suggestion),
                            resolution,
                            now,
                        )
                        .await?;
                    }
                    merge_followup(&draft, &resolved)?
                };
                Ok((merged, round.next()))
            }
            SessionState::AwaitingConfirmation { proposal, forecast } => {
                let merged = merge_followup(&proposal, &incoming)?;
                if !forecast.recommended_adjustments().is_empty() {
                    let new_due = pledge_domain::extract_due_date(&incoming, today);
                    let resolution = if new_due.is_some() {
                        pledge_domain::SuggestionResolution::DateOverridden {
                            phrase: incoming,
                            resolved_due_date: new_due,
                        }
                    } else {
                        pledge_domain::SuggestionResolution::FreeformRefinement { text: incoming }
                    };
                    self.record_feedback_event(
                        from,
                        thread_id,
                        None,
                        orig_draft.unwrap_or(proposal),
                        pledge_domain::SuggestionSubject::RiskAdjustmentMenu {
                            prior_likelihood: forecast.success_likelihood(),
                            options: forecast.recommended_adjustments().to_vec(),
                        },
                        resolution,
                        now,
                    )
                    .await?;
                }
                Ok((merged, Some(ClarificationRound::FIRST)))
            }
            SessionState::Idle => Ok((incoming, Some(ClarificationRound::FIRST))),
        }
    }

    async fn read_sms_draft(
        &self,
        from: &PhoneNumber,
        candidate: &ProposalText,
    ) -> Result<(Forecast, WorkSize), ServiceError> {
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
        let reading = if let Some(reader) = &self.jev {
            let reading = reader.read(candidate).await;
            if reading.is_none() {
                tracing::warn!("SMS clarity reader unavailable; using local forecast");
            }
            reading
        } else {
            None
        };
        let gap = reading.as_ref().and_then(|r| r.gap).or_else(|| {
            ((self_offer_fits(candidate) || AcceptanceEvidence::evaluate(candidate).is_confirmed())
                && !pledge_domain::suggestion::has_timing_cue(candidate))
            .then_some(DraftGap::Timing)
        });
        let size = reading.map_or_else(|| WorkSize::estimate(candidate), |r| r.size);
        let forecast = if let Some(gap) = gap {
            let (risk, question) = match gap {
                DraftGap::Timing => (
                    "No dependable due date yet",
                    "What date can others count on?",
                ),
                DraftGap::Output | DraftGap::Both => (
                    "The result is unclear",
                    "What would you hand over or show when this is done?",
                ),
                DraftGap::Other => (
                    "The workplace outcome is unclear",
                    "What work result are you promising?",
                ),
            };
            Forecast::new(
                Likelihood::OutOfScope,
                RiskList::new(vec![RiskDriver::parse(risk)?]).map_err(InferenceError::from)?,
                vec![Adjustment::parse(question)?],
            )
            .map_err(InferenceError::from)?
        } else {
            let model_input = build_model_input(candidate, &history, HistoryLimit::MAX);
            self.model
                .forecast(&model_input)
                .await?
                .enforce_fixed_deadline_constraints(candidate)
        };
        Ok((forecast, size))
    }

    #[allow(clippy::too_many_arguments)]
    async fn evaluate_candidate(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        candidate: ProposalText,
        next_round: Option<ClarificationRound>,
        now: chrono::DateTime<Utc>,
        previous_turn_at: Option<chrono::DateTime<Utc>>,
        applied_adjustment: Option<&Adjustment>,
    ) -> Result<SmsBody, ServiceError> {
        if session.active_original_draft.is_none() {
            session.active_original_draft = Some(candidate.clone());
        }
        let (forecast, size) = self.read_sms_draft(from, &candidate).await?;
        if forecast.success_likelihood() == Likelihood::OutOfScope {
            return self
                .reply_for_out_of_scope_draft(
                    from,
                    session,
                    candidate,
                    forecast,
                    size,
                    next_round,
                    now,
                    previous_turn_at,
                )
                .await;
        }

        // Gate actual commitment forecasts on evidence of owner acceptance:
        // when the model scores draft feasibility (High/Medium/Low) on an unconfirmed request,
        // bare assignment, or silent nod, keep the session in `Clarifying` and present the read
        // strictly as a conditional draft check rather than a lockable commitment forecast.
        let acceptance = AcceptanceEvidence::evaluate(&candidate);
        if let Some(clarify_forecast) = acceptance.to_clarification_forecast() {
            return self
                .reply_for_unconfirmed_acceptance(
                    from,
                    session,
                    candidate,
                    acceptance,
                    clarify_forecast,
                    forecast,
                    next_round,
                    now,
                    previous_turn_at,
                )
                .await;
        }

        let ctx = self
            .build_dialog_context(
                from,
                &candidate,
                &forecast,
                None,
                now,
                previous_turn_at,
                applied_adjustment,
            )
            .await?;
        let sms_reply = self.composer.compose_reply(&ctx).await;

        let today = now.with_timezone(&Local).date_naive();
        session.push_active_revision(pledge_domain::DraftRevision {
            revision_index: pledge_domain::RevisionIndex::FIRST,
            proposal: candidate.clone(),
            due_date: pledge_domain::extract_due_date(&candidate, today),
            has_fixed_deadline: pledge_domain::proposal_has_rigid_deadline(candidate.as_str()),
            forecast: forecast.clone(),
            model_version: self.current_model_version(),
            evaluated_at: now,
        });

        session.state = SessionState::AwaitingConfirmation {
            proposal: candidate,
            forecast,
        };
        session.updated_at = now;
        self.store.save_session(session).await?;
        Ok(sms_reply)
    }

    #[allow(clippy::too_many_arguments)]
    async fn reply_for_unconfirmed_acceptance(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        candidate: ProposalText,
        acceptance: AcceptanceEvidence,
        clarify_forecast: Forecast,
        draft_forecast: Forecast,
        next_round: Option<ClarificationRound>,
        now: chrono::DateTime<Utc>,
        previous_turn_at: Option<chrono::DateTime<Utc>>,
    ) -> Result<SmsBody, ServiceError> {
        if let Some(round) = next_round {
            let base = acceptance
                .format_conditional_draft_sms(&draft_forecast)
                .unwrap_or_else(|| clarify_forecast.format_clarification_sms(round));
            let handed_off = self
                .maybe_handoff_to_teammate(from, &candidate, &draft_forecast, now)
                .await?;
            let offer = if handed_off.is_some() {
                None
            } else {
                self_offer_fits(&candidate).then_some(DraftOffer::SelfOwner)
            };
            let recency = ThreadRecency::from_previous_turn(previous_turn_at, now, &candidate);
            let raw_reply = if let Some(teammate_name) = handed_off {
                let combined: String = format!(
                    "{base}\n(Sent to {teammate_name} on their phone to review, adjust, or reply YES to accept.)"
                )
                .chars()
                .take(pledge_domain::primitives::MAX_SMS_CHARS)
                .collect();
                SmsBody::parse(&combined).unwrap_or(base)
            } else if let Some(suggestion) = &offer {
                let ctx = self
                    .build_dialog_context(
                        from,
                        &candidate,
                        &clarify_forecast,
                        Some(round),
                        now,
                        previous_turn_at,
                        None,
                    )
                    .await?;
                suggestion.question(&ctx.recent_owners)?
            } else {
                base
            };
            let reply = recency.anchor_reply(raw_reply, &candidate);
            session.state = SessionState::Clarifying {
                draft: candidate,
                round,
                last_forecast: clarify_forecast,
                offer,
            };
            session.updated_at = now;
            self.store.save_session(session).await?;
            return Ok(reply);
        }

        session.state = SessionState::Idle;
        session.updated_at = now;
        self.store.save_session(session).await?;
        Ok(SmsBody::parse(
            "Still waiting on owner confirmation — text back once the owner explicitly agrees to the deliverable and date.",
        )?)
    }

    #[allow(clippy::too_many_arguments)]
    async fn reply_for_out_of_scope_draft(
        &self,
        from: &PhoneNumber,
        mut session: Session,
        candidate: ProposalText,
        forecast: Forecast,
        size: WorkSize,
        next_round: Option<ClarificationRound>,
        now: chrono::DateTime<Utc>,
        previous_turn_at: Option<chrono::DateTime<Utc>>,
    ) -> Result<SmsBody, ServiceError> {
        if let Some(round) = next_round {
            let ctx = self
                .build_dialog_context(
                    from,
                    &candidate,
                    &forecast,
                    Some(round),
                    now,
                    previous_turn_at,
                    None,
                )
                .await?;
            let needs_timing = forecast.primary_risks().iter().any(|risk| {
                let text = risk.as_str().to_lowercase();
                ["date", "deadline", "timing", "when", "due"]
                    .iter()
                    .any(|w| text.contains(w))
            });
            let offer = if needs_timing {
                size.date_for(&candidate, now.with_timezone(&Local).date_naive())
                    .map(|date| {
                        if self_offer_fits(&candidate) {
                            DraftOffer::SelfAndDate(date)
                        } else {
                            DraftOffer::Date(date)
                        }
                    })
            } else {
                None
            };
            let reply = if let Some(suggestion) = &offer {
                ctx.recency
                    .anchor_reply(suggestion.question(&ctx.recent_owners)?, &candidate)
            } else {
                self.composer.compose_reply(&ctx).await
            };
            session.state = SessionState::Clarifying {
                draft: candidate,
                round,
                last_forecast: forecast,
                offer,
            };
            session.updated_at = now;
            self.store.save_session(session).await?;
            return Ok(reply);
        }

        session.state = SessionState::Idle;
        session.updated_at = now;
        self.store.save_session(session).await?;
        Ok(SmsBody::parse(
            "Let's start fresh — try texting it in one line, like: \"Hans will send the Oslo Bank contract by Nov 30.\"",
        )?)
    }

    #[allow(clippy::too_many_arguments)]
    async fn build_dialog_context(
        &self,
        from: &PhoneNumber,
        proposal: &ProposalText,
        forecast: &Forecast,
        clarification_round: Option<ClarificationRound>,
        now: chrono::DateTime<Utc>,
        previous_turn_at: Option<chrono::DateTime<Utc>>,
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
            recency: ThreadRecency::from_previous_turn(previous_turn_at, now, proposal),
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
            Ok(updated) => {
                let _ = self
                    .store
                    .resolve_open_check_ins(
                        from,
                        Some(id),
                        pledge_domain::CheckInStatus::OutcomeRecorded,
                        Utc::now(),
                    )
                    .await?;
                Ok(SmsBody::parse(&format!(
                    "Recorded {} as: {}. Future forecasts will factor this in.",
                    updated.id,
                    updated.outcome.summary()
                ))?)
            }
            Err(StoreError::NotFound(_)) => Ok(SmsBody::parse(&format!(
                "Could not find commitment {id}. Text STATUS to list open commitments."
            ))?),
            Err(err) => Err(ServiceError::Store(err)),
        }
    }
}

fn stale_session_reply(state: &SessionState) -> Option<String> {
    match state {
        SessionState::Clarifying { draft, .. } => {
            let preview = DialogContext::concise_subject(draft);
            Some(format!(
                "In regards to \"{preview}\" from last session — reply with the missing detail to continue it, or NO to drop it and start fresh."
            ))
        }
        SessionState::AwaitingConfirmation { proposal, .. } => {
            let preview = DialogContext::concise_subject(proposal);
            Some(format!(
                "In regards to \"{preview}\" from last session — reply YES to track it, text a tweak, or NO to drop it and start fresh."
            ))
        }
        SessionState::Idle => None,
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

fn merge_followup(
    draft: &ProposalText,
    incoming: &ProposalText,
) -> Result<ProposalText, PrimitiveError> {
    let known = draft.as_str().trim_end_matches('.');
    let next = incoming.as_str().trim_end_matches('.');
    if known.eq_ignore_ascii_case(next)
        || known
            .rsplit(". ")
            .next()
            .is_some_and(|last| last.eq_ignore_ascii_case(next))
    {
        return Ok(draft.clone());
    }
    draft.merge_clarification(incoming)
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
     - NEW: <task> starts another thread. STATUS lists threads. BACK TO <topic> resumes one.\n\
     - DONE <ID> / LATE <ID> / MISSED <ID>: log outcome"
}
