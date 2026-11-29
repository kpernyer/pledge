//! Multi-user collaboration, sequence-preserving two-job learning capture,
//! proactive morning briefs, upcoming reminders, and post-commit renegotiation.

use chrono::{DateTime, Days, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use pledge_domain::{
    ActivityChannel, ActivityDirection, ActivityEvent, CheckInId, CheckInKind, CheckInStatus,
    CommitmentId, CommitmentRecord, CommitmentRevision, CommitmentWindow, DraftOffer,
    DraftRevision, FeedbackId, Forecast, HistoryLimit, LearningDatasetBundle, LookaheadHorizon,
    ModelName, MorningBriefBatchReceipt, OrgId, OutcomeCensoring, OutcomeNote, OutreachCheckIn,
    OwnerName, PhoneNumber, ProposalText, ReminderBatchReceipt, RevisionId, RevisionIndex,
    RevisionStage, Session, SessionState, SmsBody, SuggestionFeedbackRecord, SuggestionResolution,
    SuggestionSubject, ThreadId, User, UserMorningBriefReceipt, build_model_input,
    extract_due_date, proposal_has_rigid_deadline,
};
use pledge_transport::OutboundMessage;

use crate::{AppService, ServiceError};

impl AppService {
    /// Normalized `ModelName` stamp recorded on evaluated revisions and locked commitments.
    #[must_use]
    pub fn current_model_version(&self) -> ModelName {
        let raw = self.model_backend();
        ModelName::parse(&raw)
            .or_else(|_| ModelName::parse("local-qwen3.5-4b"))
            .unwrap_or_else(|_| unreachable!())
    }

    /// Exports the combined Job-1 + Job-2 learning dataset bundle with full sequence fidelity.
    pub async fn export_learning_bundle(&self) -> Result<LearningDatasetBundle, ServiceError> {
        let commitment_traces = self.export_learning_traces().await?;
        let revisions = self.store.list_all_revisions().await?;
        let suggestion_feedback = self.store.list_suggestion_feedback(None).await?;
        let check_ins = self.store.list_check_ins(None).await?;
        let unanswered_open_commitments = self.store.list_all_open_commitments().await?.len();

        Ok(LearningDatasetBundle {
            commitment_traces,
            revisions,
            suggestion_feedback,
            check_ins,
            unanswered_open_commitments,
        })
    }

    /// Persists a structured Job-1 suggestion feedback record (`suggestion_feedback`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_feedback_event(
        &self,
        from: &PhoneNumber,
        thread_id: &ThreadId,
        commitment_id: Option<CommitmentId>,
        original_draft: ProposalText,
        subject: SuggestionSubject,
        resolution: SuggestionResolution,
        now: DateTime<Utc>,
    ) -> Result<(), ServiceError> {
        let user = self.store.get_user_by_phone(from).await?;
        let record = SuggestionFeedbackRecord {
            id: FeedbackId::generate(),
            org_id: user.as_ref().map(|u| u.org_id.clone()),
            user_id: user.as_ref().map(|u| u.id.clone()),
            phone: from.clone(),
            thread_id: thread_id.clone(),
            commitment_id,
            original_draft,
            subject,
            resolution,
            recorded_at: now,
        };
        self.store.record_suggestion_feedback(record).await?;
        Ok(())
    }

    /// Flushes pre-commit `DraftRevision`s and the accepted promise into `commitment_revisions`
    /// when a user locks a commitment (`YES` / `KEEP`), marking superseded earlier drafts
    /// (e.g. Friday before moving to Monday) as `SupersededBeforeCommit`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn persist_locked_trajectory(
        &self,
        commitment_id: &CommitmentId,
        thread_id: &ThreadId,
        org_id: Option<&OrgId>,
        actor_phone: &PhoneNumber,
        accepted_proposal: &ProposalText,
        accepted_forecast: &Forecast,
        accepted_due: Option<NaiveDate>,
        accepted_window: Option<CommitmentWindow>,
        draft_revisions: Vec<DraftRevision>,
        now: DateTime<Utc>,
    ) -> Result<u16, ServiceError> {
        let mut persisted = Vec::new();
        let superseded_slice = if draft_revisions.is_empty() {
            &[][..]
        } else {
            &draft_revisions[..draft_revisions.len() - 1]
        };

        for draft in superseded_slice {
            let win = draft
                .due_date
                .and_then(|d| window_for_due_date(draft.evaluated_at, d));
            persisted.push(CommitmentRevision {
                id: RevisionId::generate(),
                thread_id: thread_id.clone(),
                commitment_id: Some(commitment_id.clone()),
                org_id: org_id.cloned(),
                actor_phone: actor_phone.clone(),
                revision_index: draft.revision_index,
                stage: RevisionStage::DraftEvaluated,
                proposal: draft.proposal.clone(),
                window: win,
                due_date: draft.due_date,
                has_fixed_deadline: draft.has_fixed_deadline,
                forecast: draft.forecast.clone(),
                model_version: draft.model_version.clone(),
                censoring: OutcomeCensoring::SupersededBeforeCommit,
                note: None,
                created_at: draft.evaluated_at,
            });
        }

        let final_idx = u16::try_from(persisted.len())
            .ok()
            .and_then(|n| RevisionIndex::new(n).ok())
            .unwrap_or(RevisionIndex::FIRST);
        persisted.push(CommitmentRevision {
            id: RevisionId::generate(),
            thread_id: thread_id.clone(),
            commitment_id: Some(commitment_id.clone()),
            org_id: org_id.cloned(),
            actor_phone: actor_phone.clone(),
            revision_index: final_idx,
            stage: RevisionStage::AcceptedPromise,
            proposal: accepted_proposal.clone(),
            window: accepted_window,
            due_date: accepted_due,
            has_fixed_deadline: proposal_has_rigid_deadline(accepted_proposal.as_str()),
            forecast: accepted_forecast.clone(),
            model_version: self.current_model_version(),
            censoring: OutcomeCensoring::Observable,
            note: None,
            created_at: now,
        });

        self.store.save_commitment_revisions(&persisted).await?;
        Ok(u16::try_from(superseded_slice.len()).unwrap_or(0))
    }

    /// Flushes evaluated drafts of a cancelled thread (`NO` / `CANCEL`) as `AbandonedDraft`.
    pub(crate) async fn persist_abandoned_trajectory(
        &self,
        from: &PhoneNumber,
        thread_id: &ThreadId,
        draft_revisions: Vec<DraftRevision>,
    ) -> Result<(), ServiceError> {
        if draft_revisions.is_empty() {
            return Ok(());
        }
        let user = self.store.get_user_by_phone(from).await?;
        let org_id = user.as_ref().map(|u| u.org_id.clone());
        let rows: Vec<CommitmentRevision> = draft_revisions
            .into_iter()
            .map(|d| CommitmentRevision {
                id: RevisionId::generate(),
                thread_id: thread_id.clone(),
                commitment_id: None,
                org_id: org_id.clone(),
                actor_phone: from.clone(),
                revision_index: d.revision_index,
                stage: RevisionStage::DraftEvaluated,
                proposal: d.proposal,
                window: d
                    .due_date
                    .and_then(|due| window_for_due_date(d.evaluated_at, due)),
                due_date: d.due_date,
                has_fixed_deadline: d.has_fixed_deadline,
                forecast: d.forecast,
                model_version: d.model_version,
                censoring: OutcomeCensoring::AbandonedDraft,
                note: None,
                created_at: d.evaluated_at,
            })
            .collect();
        self.store.save_commitment_revisions(&rows).await?;
        Ok(())
    }

    /// Handles `ON TRACK <ID>` check-in replies without altering the commitment promise.
    pub async fn handle_confirm_on_track(
        &self,
        from: &PhoneNumber,
        id: &CommitmentId,
        now: DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        let Some(record) = self.load_authorized_commitment(from, id).await? else {
            return Ok(SmsBody::parse(&format!(
                "Could not find open commitment {id}. Text STATUS to list open commitments."
            ))?);
        };
        let _ = self
            .store
            .resolve_open_check_ins(from, Some(id), CheckInStatus::ConfirmedOnTrack, now)
            .await?;

        let due_str = record
            .effective_due_date
            .map_or_else(|| "its target date".to_string(), |d| d.to_string());
        Ok(SmsBody::parse(&format!(
            "Got it — keeping {} on track for {due_str}. Text DONE {} when it ships, or EXTEND {} <new date> if anything shifts.",
            record.id, record.id, record.id
        ))?)
    }

    /// Handles post-commit renegotiation (`EXTEND <ID> <new date / adjustment>`), preserving the
    /// immutable original promise while appending a `RenegotiatedAfterCommit` trajectory step.
    pub async fn handle_request_more_time(
        &self,
        from: &PhoneNumber,
        id: &CommitmentId,
        update: &ProposalText,
        now: DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        let Some(mut record) = self.load_authorized_commitment(from, id).await? else {
            return Ok(SmsBody::parse(&format!(
                "Could not find open commitment {id}. Text STATUS to list open commitments."
            ))?);
        };
        if record.outcome.is_closed() {
            return Ok(SmsBody::parse(&format!(
                "Commitment {} is already closed ({}).",
                record.id,
                record.outcome.summary()
            ))?);
        }

        let today = now.with_timezone(&Local).date_naive();
        let requested_due = extract_due_date(update, today);

        if record.has_fixed_deadline
            && let (Some(orig), Some(req)) = (record.initial_due_date, requested_due)
            && req > orig
        {
            return Ok(SmsBody::parse(&format!(
                "Heads up — {} has a fixed cutoff ({orig}) that can't move. Keep {orig} and text an adjustment to trim scope or add dedicated help instead.",
                record.id
            ))?);
        }

        let combined = record.proposal.merge_clarification(update)?;
        let history = if let Some(oid) = &record.org_id {
            self.store
                .list_recent_org_outcomes(oid, HistoryLimit::MAX)
                .await?
        } else {
            self.store
                .list_recent_outcomes(from, HistoryLimit::MAX)
                .await?
        };
        let prompt = build_model_input(&combined, &history, HistoryLimit::MAX);
        let new_forecast = self
            .model
            .forecast(&prompt)
            .await?
            .enforce_fixed_deadline_constraints(&combined);

        let existing_revs = self.store.list_commitment_revisions(&record.id).await?;
        let next_idx = u16::try_from(existing_revs.len())
            .ok()
            .and_then(|n| RevisionIndex::new(n).ok())
            .unwrap_or(RevisionIndex::FIRST);

        self.store
            .supersede_observable_revisions(&record.id)
            .await?;

        let new_due = requested_due.or(record.effective_due_date);
        let tid = record.thread_id.clone().unwrap_or_else(ThreadId::generate);
        let rev = CommitmentRevision {
            id: RevisionId::generate(),
            thread_id: tid,
            commitment_id: Some(record.id.clone()),
            org_id: record.org_id.clone(),
            actor_phone: from.clone(),
            revision_index: next_idx,
            stage: RevisionStage::RenegotiatedAfterCommit,
            proposal: combined,
            window: new_due.and_then(|d| window_for_due_date(now, d)),
            due_date: new_due,
            has_fixed_deadline: record.has_fixed_deadline,
            forecast: new_forecast.clone(),
            model_version: self.current_model_version(),
            censoring: OutcomeCensoring::Observable,
            note: OutcomeNote::parse(update.as_str()).ok(),
            created_at: now,
        };
        self.store.save_commitment_revisions(&[rev]).await?;

        record.effective_due_date = new_due;
        record.renegotiation_count = record.renegotiation_count.saturating_add(1);
        self.store.save_commitment(record.clone()).await?;
        let _ = self
            .store
            .resolve_open_check_ins(from, Some(id), CheckInStatus::RequestedMoreTime, now)
            .await?;

        let due_label = new_due.map_or_else(|| "updated plan".to_string(), |d| d.to_string());
        let badge = new_forecast.success_likelihood().sms_badge();
        Ok(SmsBody::parse(&format!(
            "Updated {} target to {due_label} ({badge}; original promise preserved for learning). Text DONE {}, LATE {}, or MISSED {} when complete.",
            record.id, record.id, record.id, record.id
        ))?)
    }

    async fn load_authorized_commitment(
        &self,
        from: &PhoneNumber,
        id: &CommitmentId,
    ) -> Result<Option<CommitmentRecord>, ServiceError> {
        let Some(record) = self.store.get_commitment(id).await? else {
            return Ok(None);
        };
        if record.owner_phone == *from || record.responsible_phone.as_ref() == Some(from) {
            return Ok(Some(record));
        }
        if let (Some(rec_org), Some(caller)) =
            (&record.org_id, self.store.get_user_by_phone(from).await?)
            && caller.org_id == *rec_org
        {
            return Ok(Some(record));
        }
        Ok(None)
    }

    /// Renders a personalised + organisational morning brief for `from` over SMS (`BRIEF`).
    pub async fn render_morning_brief_sms(
        &self,
        from: &PhoneNumber,
        session: &Session,
        now: DateTime<Utc>,
    ) -> Result<SmsBody, ServiceError> {
        let today = now.with_timezone(&Local).date_naive();
        let soon = today.checked_add_days(Days::new(2)).unwrap_or(today);
        let user = self.store.get_user_by_phone(from).await?;

        let (greeting, my_open, team_due_today) = if let Some(u) = &user {
            let org_open = self.store.list_open_org_commitments(&u.org_id).await?;
            let mine: Vec<CommitmentRecord> = org_open
                .iter()
                .filter(|c| is_owned_by_user(c, u))
                .cloned()
                .collect();
            let team_today: Vec<CommitmentRecord> = org_open
                .into_iter()
                .filter(|c| !is_owned_by_user(c, u) && c.effective_due_date == Some(today))
                .collect();
            (format!("Morning {}!", u.display_name), mine, team_today)
        } else {
            let mine = self.store.list_open_commitments(from).await?;
            ("Morning brief:".to_string(), mine, Vec::new())
        };

        Ok(compose_brief_body(
            &greeting,
            &my_open,
            &team_due_today,
            session,
            today,
            soon,
        ))
    }

    /// Dispatches personalised morning briefs via `Transport` to every verified, non-opted-out
    /// member of `org_id` (deduplicated once per `local_date` in `outreach_check_ins`).
    pub async fn dispatch_org_morning_brief(
        &self,
        org_id: &OrgId,
        now: DateTime<Utc>,
    ) -> Result<MorningBriefBatchReceipt, ServiceError> {
        if self.store.get_org(org_id).await?.is_none() {
            return Err(ServiceError::OrgNotFound(org_id.clone()));
        }
        let today = now.with_timezone(&Local).date_naive();
        let soon = today.checked_add_days(Days::new(2)).unwrap_or(today);
        let users = self.store.list_org_users(org_id).await?;
        let org_open = self.store.list_open_org_commitments(org_id).await?;

        let mut sent = Vec::new();
        let mut skipped_opted_out_or_unverified = 0_usize;
        let mut skipped_already_sent_today = 0_usize;

        for u in users {
            if u.opted_out || u.verified_at.is_none() {
                skipped_opted_out_or_unverified += 1;
                continue;
            }
            let session = self
                .store
                .get_session(&u.phone)
                .await?
                .unwrap_or_else(|| Session::new(u.phone.clone(), now));
            let mine: Vec<CommitmentRecord> = org_open
                .iter()
                .filter(|c| is_owned_by_user(c, &u))
                .cloned()
                .collect();
            let due_soon_cnt = mine
                .iter()
                .filter(|c| c.effective_due_date.is_some_and(|d| d <= soon))
                .count();
            let team_today: Vec<CommitmentRecord> = org_open
                .iter()
                .filter(|c| !is_owned_by_user(c, &u) && c.effective_due_date == Some(today))
                .cloned()
                .collect();
            let parked_cnt = count_open_drafts(&session);
            let body = compose_brief_body(
                &format!("Morning {}!", u.display_name),
                &mine,
                &team_today,
                &session,
                today,
                soon,
            );

            let check_in = OutreachCheckIn {
                id: CheckInId::generate(),
                org_id: Some(org_id.clone()),
                user_id: Some(u.id.clone()),
                recipient_phone: u.phone.clone(),
                commitment_id: None,
                kind: CheckInKind::MorningBrief,
                local_date: today,
                sent_body: body.clone(),
                status: CheckInStatus::Unanswered,
                sent_at: now,
                responded_at: None,
            };
            if !self.store.record_check_in_if_new(check_in).await? {
                skipped_already_sent_today += 1;
                continue;
            }

            self.transport
                .send(OutboundMessage {
                    to: u.phone.clone(),
                    body: body.clone(),
                })
                .await?;
            self.record_activity(ActivityEvent {
                timestamp: now,
                channel: ActivityChannel::AdminApi,
                direction: ActivityDirection::Outbound,
                org_id: Some(org_id.clone()),
                phone: Some(u.phone.clone()),
                actor: Some(u.display_name.clone()),
                summary: format!("morning brief dispatched: {body}"),
            })
            .await;

            sent.push(UserMorningBriefReceipt {
                user_id: u.id,
                display_name: u.display_name,
                phone: u.phone,
                personal_open_count: mine.len(),
                personal_due_soon_count: due_soon_cnt,
                parked_draft_count: parked_cnt,
                org_due_today_count: team_today.len(),
                body,
            });
        }

        Ok(MorningBriefBatchReceipt {
            org_id: org_id.clone(),
            local_date: today,
            sent,
            skipped_opted_out_or_unverified,
            skipped_already_sent_today,
        })
    }

    /// Dispatches due-soon and overdue commitment check-in reminders to accountable owners,
    /// inviting `ON TRACK <ID>`, `EXTEND <ID> <new date>`, or `DONE <ID>`.
    pub async fn dispatch_due_soon_reminders(
        &self,
        org_id: &OrgId,
        horizon: LookaheadHorizon,
        now: DateTime<Utc>,
    ) -> Result<ReminderBatchReceipt, ServiceError> {
        if self.store.get_org(org_id).await?.is_none() {
            return Err(ServiceError::OrgNotFound(org_id.clone()));
        }
        let today = now.with_timezone(&Local).date_naive();
        let through = today
            .checked_add_days(Days::new(u64::from(horizon.days())))
            .unwrap_or(today);

        let due_items = self
            .store
            .list_due_or_overdue_org_commitments(org_id, through)
            .await?;
        let mut sent_check_ins = Vec::new();
        let mut skipped_already_reminded_today = 0_usize;
        let mut skipped_opted_out = 0_usize;

        for item in due_items {
            let target_phone = item.accountable_phone().clone();
            let user = self.store.get_user_by_phone(&target_phone).await?;
            if user.as_ref().is_some_and(|u| u.opted_out) {
                skipped_opted_out += 1;
                continue;
            }
            let due = item.effective_due_date.unwrap_or(today);
            let kind = if due < today {
                CheckInKind::OverdueNudge
            } else {
                CheckInKind::UpcomingReminder
            };
            let body = compose_reminder_body(&item, due, today)?;
            let check_in = OutreachCheckIn {
                id: CheckInId::generate(),
                org_id: Some(org_id.clone()),
                user_id: user.as_ref().map(|u| u.id.clone()),
                recipient_phone: target_phone.clone(),
                commitment_id: Some(item.id.clone()),
                kind,
                local_date: today,
                sent_body: body.clone(),
                status: CheckInStatus::Unanswered,
                sent_at: now,
                responded_at: None,
            };
            if !self.store.record_check_in_if_new(check_in.clone()).await? {
                skipped_already_reminded_today += 1;
                continue;
            }
            self.transport
                .send(OutboundMessage {
                    to: target_phone,
                    body,
                })
                .await?;
            sent_check_ins.push(check_in);
        }

        Ok(ReminderBatchReceipt {
            org_id: org_id.clone(),
            local_date: today,
            horizon_days: horizon.days(),
            sent_check_ins,
            skipped_already_reminded_today,
            skipped_opted_out,
        })
    }
}

pub(crate) fn draft_offer_subject(offer: &DraftOffer) -> SuggestionSubject {
    match offer {
        DraftOffer::SelfAndDate(d) => SuggestionSubject::SelfAndDate { offered_date: *d },
        DraftOffer::Date(d) => SuggestionSubject::DateOnly { offered_date: *d },
        DraftOffer::SelfOwner => SuggestionSubject::SelfOwnerOnly,
    }
}

pub(crate) fn window_for_due_date(
    promised_at: DateTime<Utc>,
    due_date: NaiveDate,
) -> Option<CommitmentWindow> {
    let end_time = NaiveTime::from_hms_opt(23, 59, 59)?;
    let due_utc = Utc.from_utc_datetime(&due_date.and_time(end_time));
    let bounded_due = if due_utc < promised_at {
        promised_at
    } else {
        due_utc
    };
    CommitmentWindow::new(promised_at, bounded_due).ok()
}

pub(crate) fn resolve_responsible_member<'a>(
    responsible: Option<&OwnerName>,
    org_users: &'a [User],
    sender: Option<&'a User>,
) -> (Option<pledge_domain::UserId>, Option<PhoneNumber>) {
    if let Some(owner_name) = responsible {
        if let Some(matched) = org_users.iter().find(|u| {
            u.display_name
                .as_str()
                .eq_ignore_ascii_case(owner_name.as_str())
        }) {
            return (Some(matched.id.clone()), Some(matched.phone.clone()));
        }
    } else if let Some(s) = sender {
        return (Some(s.id.clone()), Some(s.phone.clone()));
    }
    (None, None)
}

fn is_owned_by_user(record: &CommitmentRecord, user: &User) -> bool {
    if let Some(rp) = &record.responsible_phone {
        return *rp == user.phone;
    }
    if let Some(rname) = &record.responsible {
        return rname
            .as_str()
            .eq_ignore_ascii_case(user.display_name.as_str());
    }
    record.owner_phone == user.phone
}

fn count_open_drafts(session: &Session) -> usize {
    usize::from(!matches!(session.state, SessionState::Idle)) + session.parked_topics.len()
}

fn compose_brief_body(
    greeting: &str,
    mine: &[CommitmentRecord],
    team_today: &[CommitmentRecord],
    session: &Session,
    today: NaiveDate,
    soon: NaiveDate,
) -> SmsBody {
    let mut parts = vec![greeting.to_string()];
    let overdue: Vec<&CommitmentRecord> = mine
        .iter()
        .filter(|c| c.effective_due_date.is_some_and(|d| d < today))
        .collect();
    let due_soon: Vec<&CommitmentRecord> = mine
        .iter()
        .filter(|c| {
            c.effective_due_date
                .is_some_and(|d| d >= today && d <= soon)
        })
        .collect();

    if !overdue.is_empty() {
        let items: Vec<String> = overdue
            .iter()
            .take(2)
            .map(|c| format!("{} (was {})", c.id, c.effective_due_date.unwrap_or(today)))
            .collect();
        parts.push(format!("Overdue: {}.", items.join(", ")));
    }
    if !due_soon.is_empty() {
        let items: Vec<String> = due_soon
            .iter()
            .take(2)
            .map(|c| {
                let d = c.effective_due_date.unwrap_or(today);
                let tag = if d == today {
                    "today".to_string()
                } else {
                    d.to_string()
                };
                format!("{} ({tag})", c.id)
            })
            .collect();
        parts.push(format!("Coming up: {}.", items.join(", ")));
    } else if overdue.is_empty() {
        parts.push(format!("You have {} open commitment(s).", mine.len()));
    }

    let draft_cnt = count_open_drafts(session);
    if draft_cnt > 0 {
        parts.push(format!("{draft_cnt} unfinished draft thread(s) parked."));
    }
    if !team_today.is_empty() {
        parts.push(format!("Team due today: {}.", team_today.len()));
    }
    if !overdue.is_empty() || !due_soon.is_empty() {
        parts.push("Need more time? Reply EXTEND <ID> <new date> or DONE <ID>.".to_string());
    }

    let joined: String = parts
        .join(" ")
        .chars()
        .take(pledge_domain::primitives::MAX_SMS_CHARS)
        .collect();
    SmsBody::parse(&joined).unwrap_or_else(|_| {
        SmsBody::parse("Morning brief: text STATUS to review open commitments.")
            .unwrap_or_else(|_| unreachable!())
    })
}

fn compose_reminder_body(
    item: &CommitmentRecord,
    due: NaiveDate,
    today: NaiveDate,
) -> Result<SmsBody, ServiceError> {
    let preview: String = item.proposal.as_str().chars().take(70).collect();
    let msg = if due < today {
        format!(
            "Check-in on {} (due {due}): \"{preview}\". Did it ship? Reply DONE {}, LATE {} <note>, or EXTEND {} <new date>.",
            item.id, item.id, item.id, item.id
        )
    } else {
        let when = if due == today {
            "today".to_string()
        } else {
            format!("on {due}")
        };
        let extend_hint = if item.has_fixed_deadline {
            "fixed cutoff — reply with a scope tweak if tight"
        } else {
            "EXTEND <ID> <new date> if you need more time"
        };
        format!(
            "Coming up {when} — {}: \"{preview}\". Reply ON TRACK {}, DONE {}, or {extend_hint}.",
            item.id, item.id, item.id
        )
    };
    let bounded: String = msg
        .chars()
        .take(pledge_domain::primitives::MAX_SMS_CHARS)
        .collect();
    Ok(SmsBody::parse(&bounded)?)
}

impl AppService {
    /// When a sender proposes a dated task for another verified member of the same `Organisation`
    /// (e.g. Kenneth texts `"Hans by Friday"`), seeds that teammate's session with the evaluated
    /// draft (parking any prior draft they had) and sends them an immediate outbound notification
    /// so they can adjust, ask questions, or reply `YES` to take ownership.
    pub(crate) async fn maybe_handoff_to_teammate(
        &self,
        sender_phone: &PhoneNumber,
        candidate: &ProposalText,
        forecast: &Forecast,
        now: DateTime<Utc>,
    ) -> Result<Option<pledge_domain::DisplayName>, ServiceError> {
        let Some(sender) = self.store.get_user_by_phone(sender_phone).await? else {
            return Ok(None);
        };
        let org_name = self
            .store
            .get_org(&sender.org_id)
            .await?
            .map_or_else(|| sender.org_id.to_string(), |o| o.name.to_string());
        let members = self.store.list_org_users(&sender.org_id).await?;
        let lower_cand = candidate.as_str().to_ascii_lowercase();

        let Some(target) = members.into_iter().find(|m| {
            m.phone != *sender_phone
                && !m.opted_out
                && contains_member_name(&lower_cand, m.display_name.as_str())
        }) else {
            return Ok(None);
        };

        let clean_base =
            strip_unconfirmed_owner_tag(candidate.as_str(), target.display_name.as_str());
        let accepted_text = format!(
            "{}. {} will take this on.",
            clean_base.trim_end_matches('.'),
            target.display_name
        );
        let hans_proposal =
            ProposalText::parse(&accepted_text).unwrap_or_else(|_| candidate.clone());

        let mut target_session = self
            .store
            .get_session(&target.phone)
            .await?
            .unwrap_or_else(|| Session::new(target.phone.clone(), now));
        let _ = target_session.park_active(now);

        let today = now.with_timezone(&Local).date_naive();
        target_session.push_active_revision(DraftRevision {
            revision_index: RevisionIndex::FIRST,
            proposal: hans_proposal.clone(),
            due_date: extract_due_date(&hans_proposal, today),
            has_fixed_deadline: proposal_has_rigid_deadline(hans_proposal.as_str()),
            forecast: forecast.clone(),
            model_version: self.current_model_version(),
            evaluated_at: now,
        });
        target_session.state = SessionState::AwaitingConfirmation {
            proposal: hans_proposal,
            forecast: forecast.clone(),
        };
        target_session.updated_at = now;
        self.store.save_session(target_session).await?;

        let forecast_sms = forecast.format_iteration_sms();
        let handoff_msg = format!(
            "Heads up from {} ({org_name}) — proposed for you:\n\"{clean_base}\"\n{forecast_sms}",
            sender.display_name
        );
        let bounded: String = handoff_msg
            .chars()
            .take(pledge_domain::primitives::MAX_SMS_CHARS)
            .collect();
        let body = SmsBody::parse(&bounded)?;

        self.transport
            .send(OutboundMessage {
                to: target.phone.clone(),
                body: body.clone(),
            })
            .await?;

        self.record_activity(ActivityEvent {
            timestamp: now,
            channel: ActivityChannel::VonageWebhook,
            direction: ActivityDirection::Outbound,
            org_id: Some(sender.org_id),
            phone: Some(target.phone),
            actor: Some(target.display_name.clone()),
            summary: format!("Handoff from {}: {}", sender.display_name, clean_base),
        })
        .await;

        Ok(Some(target.display_name))
    }
}

fn contains_member_name(lower_text: &str, display_name: &str) -> bool {
    let target = display_name.trim().to_ascii_lowercase();
    let first = target.split_whitespace().next().unwrap_or(&target);
    lower_text
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| !tok.is_empty() && (tok == target || (first.len() >= 2 && tok == first)))
}

fn strip_unconfirmed_owner_tag(raw: &str, name: &str) -> String {
    let marker = format!("Owner: {name}. Owner acceptance unconfirmed.");
    let cleaned = raw.replace(&marker, "");
    cleaned.trim().trim_end_matches('.').trim().to_string()
}
