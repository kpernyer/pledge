use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pledge_domain::{Forecast, LearningTrace, PhoneNumber, ProposalText};
use pledge_transport::{VonageInboundWebhook, VonageStatusWebhook};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;
use tracing::{info, warn};

use crate::{AppService, ServiceError};

/// Builds the Axum HTTP router with Vonage webhooks and JSON forecast endpoints.
pub fn router(service: AppService) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/webhooks/vonage/inbound", post(vonage_inbound))
        .route("/webhooks/vonage/status", post(vonage_status))
        .route("/api/v1/forecast", post(direct_forecast))
        .route("/api/v1/traces", get(export_traces))
        .layer(TraceLayer::new_for_http())
        .with_state(service)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    model_backend: String,
    transport: &'static str,
}

async fn health(State(svc): State<AppService>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        model_backend: svc.model_backend(),
        transport: svc.transport_name(),
    })
}

#[derive(Serialize)]
struct WebhookAck {
    received: bool,
    reply_preview: Option<String>,
}

async fn vonage_inbound(
    State(svc): State<AppService>,
    Json(payload): Json<VonageInboundWebhook>,
) -> Result<Json<WebhookAck>, HttpError> {
    let Some(text) = payload.text.as_deref() else {
        warn!(
            message_uuid = %payload.message_uuid,
            "ignoring non-text Vonage inbound message"
        );
        return Ok(Json(WebhookAck {
            received: true,
            reply_preview: None,
        }));
    };

    let from =
        PhoneNumber::parse(&payload.from).map_err(|e| HttpError::BadRequest(e.to_string()))?;

    let reply = svc.handle_inbound_sms(&from, text).await?;
    Ok(Json(WebhookAck {
        received: true,
        reply_preview: Some(reply.to_string()),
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
    State(svc): State<AppService>,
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
    let forecast = svc.forecast_direct(phone.as_ref(), &proposal).await?;
    Ok(Json(forecast))
}

async fn export_traces(
    State(svc): State<AppService>,
) -> Result<Json<Vec<LearningTrace>>, HttpError> {
    let traces = svc.export_learning_traces().await?;
    Ok(Json(traces))
}

enum HttpError {
    BadRequest(String),
    Service(ServiceError),
}

impl From<ServiceError> for HttpError {
    fn from(value: ServiceError) -> Self {
        Self::Service(value)
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::Service(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
        };
        (status, Json(serde_json::json!({ "error": msg }))).into_response()
    }
}
