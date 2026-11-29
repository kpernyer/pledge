use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use pledge_domain::{
    ActivityChannel, ActivityDirection, ActivityEvent, DisplayName, Forecast,
    LearningDatasetBundle, LearningTrace, LookaheadHorizon, MonitorSnapshot,
    MorningBriefBatchReceipt, OrgId, OrgName, OrgView, Organisation, OtpCode, PhoneNumber,
    ProposalText, ProviderMessageId, ReminderBatchReceipt, TwoFactorChallenge,
    TwoFactorVerifyResult, User,
};
use pledge_transport::{VonageInboundWebhook, VonageStatusWebhook, verify_vonage_webhook_jwt};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;
use tracing::{info, warn};

use crate::{AppService, ServiceError};

#[derive(Clone)]
struct HttpState {
    service: AppService,
    vonage_signature_secret: Option<String>,
}

/// Builds the Axum HTTP router with Vonage webhooks, org/user APIs, and forecast/trace endpoints.
pub fn router(service: AppService) -> Router {
    router_with_webhook_secret(service, None)
}

/// Builds the Axum HTTP router with optional Vonage HS256 webhook JWT signature verification.
pub fn router_with_webhook_secret(
    service: AppService,
    vonage_signature_secret: Option<String>,
) -> Router {
    let state = HttpState {
        service,
        vonage_signature_secret,
    };
    Router::new()
        .route("/health", get(health))
        .route("/webhooks/vonage/inbound", post(vonage_inbound))
        .route("/webhooks/vonage/status", post(vonage_status))
        .route("/api/v1/forecast", post(direct_forecast))
        .route("/api/v1/draft-feasibility", post(draft_feasibility))
        .route("/api/v1/chat", post(cli_chat))
        .route("/api/v1/monitor", get(get_monitor))
        .route("/api/v1/traces", get(export_traces))
        .route("/api/v1/learning-dataset", get(export_learning_dataset))
        .route("/api/v1/orgs", post(create_org))
        .route("/api/v1/orgs/{org_id}/view", get(get_org_view))
        .route(
            "/api/v1/orgs/{org_id}/morning-brief",
            post(dispatch_morning_brief),
        )
        .route("/api/v1/orgs/{org_id}/reminders", post(dispatch_reminders))
        .route("/api/v1/orgs/{org_id}/2fa/start", post(start_org_2fa))
        .route("/api/v1/orgs/{org_id}/2fa/verify", post(verify_org_2fa))
        .route(
            "/api/v1/orgs/{org_id}/users",
            post(enroll_org_user).get(list_org_users),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    model_backend: String,
    transport: &'static str,
    webhook_signature_enforced: bool,
}

async fn health(State(state): State<HttpState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        model_backend: state.service.model_backend(),
        transport: state.service.transport_name(),
        webhook_signature_enforced: state.vonage_signature_secret.is_some(),
    })
}

#[derive(Serialize)]
struct WebhookAck {
    received: bool,
    duplicate: bool,
    reply_preview: Option<String>,
}

async fn vonage_inbound(
    State(state): State<HttpState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Result<Json<WebhookAck>, HttpError> {
    if let Some(secret) = &state.vonage_signature_secret {
        let auth = headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| HttpError::Unauthorized("missing Authorization header".to_string()))?;
        verify_vonage_webhook_jwt(auth, &raw_body, secret)
            .map_err(|e| HttpError::Unauthorized(e.to_string()))?;
    }

    let payload: VonageInboundWebhook = serde_json::from_slice(&raw_body)
        .map_err(|e| HttpError::BadRequest(format!("invalid Vonage webhook payload: {e}")))?;

    // Vonage best practice: deduplicate webhook retries by `message_uuid`.
    if let Ok(uuid) = ProviderMessageId::parse(&payload.message_uuid)
        && !state.service.record_inbound_message_uuid(&uuid).await?
    {
        info!(
            message_uuid = %uuid,
            "ignoring duplicate Vonage inbound webhook retry"
        );
        state
            .service
            .record_activity(ActivityEvent {
                timestamp: Utc::now(),
                channel: ActivityChannel::VonageWebhook,
                direction: ActivityDirection::System,
                org_id: None,
                phone: PhoneNumber::parse(&payload.from).ok(),
                actor: None,
                summary: format!("duplicate webhook retry ignored ({uuid})"),
            })
            .await;
        return Ok(Json(WebhookAck {
            received: true,
            duplicate: true,
            reply_preview: None,
        }));
    }

    let Some(text) = payload.text.as_deref() else {
        warn!(
            message_uuid = %payload.message_uuid,
            "ignoring non-text Vonage inbound message"
        );
        return Ok(Json(WebhookAck {
            received: true,
            duplicate: false,
            reply_preview: None,
        }));
    };

    let from =
        PhoneNumber::parse(&payload.from).map_err(|e| HttpError::BadRequest(e.to_string()))?;

    let reply = state.service.handle_inbound_sms(&from, text).await?;
    Ok(Json(WebhookAck {
        received: true,
        duplicate: false,
        reply_preview: reply.map(|r| r.to_string()),
    }))
}

async fn vonage_status(Json(payload): Json<VonageStatusWebhook>) -> StatusCode {
    info!(
        message_uuid = %payload.message_uuid,
        status = %payload.status,
        to = ?payload.to,
        "received Vonage delivery status"
    );
    StatusCode::OK
}

#[derive(Deserialize)]
struct DirectForecastRequest {
    phone: Option<String>,
    proposal: String,
}

async fn direct_forecast(
    State(state): State<HttpState>,
    Json(req): Json<DirectForecastRequest>,
) -> Result<Json<Forecast>, HttpError> {
    let phone = match req.phone {
        Some(raw) => {
            Some(PhoneNumber::parse(&raw).map_err(|e| HttpError::BadRequest(e.to_string()))?)
        }
        None => None,
    };
    let proposal =
        ProposalText::parse(&req.proposal).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let forecast = state
        .service
        .forecast_direct(phone.as_ref(), &proposal)
        .await?;
    Ok(Json(forecast))
}

async fn draft_feasibility(
    State(state): State<HttpState>,
    Json(req): Json<DirectForecastRequest>,
) -> Result<Json<Forecast>, HttpError> {
    let phone = match req.phone {
        Some(raw) => {
            Some(PhoneNumber::parse(&raw).map_err(|e| HttpError::BadRequest(e.to_string()))?)
        }
        None => None,
    };
    let proposal =
        ProposalText::parse(&req.proposal).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let forecast = state
        .service
        .assess_draft_feasibility(phone.as_ref(), &proposal)
        .await?;
    Ok(Json(forecast))
}

async fn export_traces(
    State(state): State<HttpState>,
) -> Result<Json<Vec<LearningTrace>>, HttpError> {
    let traces = state.service.export_learning_traces().await?;
    Ok(Json(traces))
}

async fn export_learning_dataset(
    State(state): State<HttpState>,
) -> Result<Json<LearningDatasetBundle>, HttpError> {
    let bundle = state.service.export_learning_bundle().await?;
    Ok(Json(bundle))
}

#[derive(Deserialize, Default)]
struct ReminderDispatchRequest {
    horizon_days: Option<u8>,
}

async fn dispatch_morning_brief(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
) -> Result<Json<MorningBriefBatchReceipt>, HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let receipt = state
        .service
        .dispatch_org_morning_brief(&org_id, Utc::now())
        .await?;
    Ok(Json(receipt))
}

async fn dispatch_reminders(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
    body: Option<Json<ReminderDispatchRequest>>,
) -> Result<Json<ReminderBatchReceipt>, HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let horizon = match body.and_then(|b| b.horizon_days) {
        Some(days) => {
            LookaheadHorizon::from_days(days).map_err(|e| HttpError::BadRequest(e.to_string()))?
        }
        None => LookaheadHorizon::TWO_DAYS,
    };
    let receipt = state
        .service
        .dispatch_due_soon_reminders(&org_id, horizon, Utc::now())
        .await?;
    Ok(Json(receipt))
}

#[derive(Deserialize)]
struct CliChatRequest {
    phone: String,
    text: String,
}

#[derive(Serialize)]
struct CliChatResponse {
    reply: String,
}

async fn cli_chat(
    State(state): State<HttpState>,
    Json(req): Json<CliChatRequest>,
) -> Result<Json<CliChatResponse>, HttpError> {
    let phone = PhoneNumber::parse(&req.phone).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    if req.text.trim().is_empty() {
        return Err(HttpError::BadRequest(
            "message text must not be empty".to_string(),
        ));
    }
    let reply = state.service.handle_cli_chat(&phone, &req.text).await?;
    Ok(Json(CliChatResponse {
        reply: reply.as_str().to_string(),
    }))
}

async fn get_monitor(State(state): State<HttpState>) -> Json<MonitorSnapshot> {
    Json(state.service.monitor_snapshot().await)
}

#[derive(Deserialize)]
struct CreateOrgRequest {
    name: String,
}

async fn create_org(
    State(state): State<HttpState>,
    Json(req): Json<CreateOrgRequest>,
) -> Result<(StatusCode, Json<Organisation>), HttpError> {
    let name = OrgName::parse(&req.name).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let org = state.service.create_organisation(name).await?;
    Ok((StatusCode::CREATED, Json(org)))
}

#[derive(Deserialize)]
struct EnrollUserRequest {
    phone: String,
    display_name: String,
    #[serde(default)]
    verified: bool,
}

async fn enroll_org_user(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
    Json(req): Json<EnrollUserRequest>,
) -> Result<(StatusCode, Json<User>), HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let phone = PhoneNumber::parse(&req.phone).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let display_name =
        DisplayName::parse(&req.display_name).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let user = state
        .service
        .enroll_user(&org_id, phone, display_name, req.verified)
        .await?;
    Ok((StatusCode::CREATED, Json(user)))
}

async fn list_org_users(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
) -> Result<Json<Vec<User>>, HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let users = state.service.list_org_users(&org_id).await?;
    Ok(Json(users))
}

#[derive(Deserialize, Default)]
struct OrgViewQuery {
    phone: Option<String>,
}

async fn get_org_view(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
    Query(query): Query<OrgViewQuery>,
) -> Result<Json<OrgView>, HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    if let Some(raw_phone) = query.phone.as_deref() {
        let phone =
            PhoneNumber::parse(raw_phone).map_err(|e| HttpError::BadRequest(e.to_string()))?;
        state.service.verify_member_access(&org_id, &phone).await?;
    }
    let view = state
        .service
        .org_view(&org_id)
        .await?
        .ok_or_else(|| HttpError::NotFound(format!("organisation {org_id} not found")))?;
    Ok(Json(view))
}

#[derive(Deserialize)]
struct TwoFactorStartRequest {
    phone: String,
    display_name: String,
}

async fn start_org_2fa(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
    Json(req): Json<TwoFactorStartRequest>,
) -> Result<(StatusCode, Json<TwoFactorChallenge>), HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let phone = PhoneNumber::parse(&req.phone).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let display_name =
        DisplayName::parse(&req.display_name).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let challenge = state
        .service
        .start_two_factor(&org_id, phone, display_name)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(challenge)))
}

#[derive(Deserialize)]
struct TwoFactorVerifyRequest {
    phone: String,
    code: String,
}

async fn verify_org_2fa(
    State(state): State<HttpState>,
    Path(raw_org_id): Path<String>,
    Json(req): Json<TwoFactorVerifyRequest>,
) -> Result<(StatusCode, Json<TwoFactorVerifyResult>), HttpError> {
    let org_id = OrgId::parse(&raw_org_id).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let phone = PhoneNumber::parse(&req.phone).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let code = OtpCode::parse(&req.code).map_err(|e| HttpError::BadRequest(e.to_string()))?;
    let result = state
        .service
        .verify_two_factor(Some(&org_id), &phone, &code)
        .await?;
    let status = if result.access_granted {
        StatusCode::OK
    } else {
        StatusCode::UNAUTHORIZED
    };
    Ok((status, Json(result)))
}

enum HttpError {
    BadRequest(String),
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    Service(ServiceError),
}

impl From<ServiceError> for HttpError {
    fn from(value: ServiceError) -> Self {
        match value {
            ServiceError::OrgNotFound(id) => Self::NotFound(format!("organisation {id} not found")),
            ServiceError::TwoFactorRequired(phone) => Self::Forbidden(format!(
                "2FA verification required for {phone} — complete Vonage OTP check first"
            )),
            other => Self::Service(other),
        }
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            Self::NotFound(m) => (StatusCode::NOT_FOUND, m),
            Self::Service(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
        };
        (status, Json(serde_json::json!({ "error": msg }))).into_response()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use pledge_domain::{DisplayName, OrgName, OrgView, PhoneNumber};
    use pledge_inference::HeuristicMockClient;
    use pledge_store::JsonFileStore;
    use pledge_transport::StdoutTransport;
    use tower::ServiceExt;

    use super::router;
    use crate::AppService;

    #[tokio::test]
    async fn org_view_endpoint_returns_live_snapshot_and_rejects_unknown_org() {
        let service = AppService::new(
            Arc::new(HeuristicMockClient),
            Arc::new(JsonFileStore::in_memory()),
            Arc::new(StdoutTransport),
        );
        let org = service
            .create_organisation(OrgName::parse("Acme Nordic").expect("org name"))
            .await
            .expect("create org");
        let phone = PhoneNumber::parse("+46701112233").expect("phone");
        service
            .enroll_user(
                &org.id,
                phone.clone(),
                DisplayName::parse("Alice").expect("name"),
                true,
            )
            .await
            .expect("enroll");

        let app = router(service);

        let ok_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/orgs/{}/view", org.id))
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(ok_resp.status(), StatusCode::OK);
        let body = ok_resp
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let view: OrgView = serde_json::from_slice(&body).expect("json");
        assert_eq!(view.org.name.as_str(), "Acme Nordic");
        assert_eq!(view.users.len(), 1);
        assert_eq!(view.users[0].display_name.as_str(), "Alice");

        let missing_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/orgs/ORG-ZZZZ/view")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

        let bad_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/orgs/ORG-BAD!ID/view")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

        // Live CLI chat feeds the server monitor
        let chat_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/chat")
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"phone":"{}","text":"What is cooking?"}}"#,
                        phone.as_str()
                    )))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(chat_resp.status(), StatusCode::OK);

        let mon_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/monitor")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(mon_resp.status(), StatusCode::OK);
        let mon_body = mon_resp
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let snapshot: pledge_domain::MonitorSnapshot =
            serde_json::from_slice(&mon_body).expect("monitor json");
        assert!(snapshot.total_events >= 2);
    }
}
