use axum::{Json, Router, http::StatusCode, routing::post};
use pledge_domain::{EndpointUrl, PhoneNumber, RequestTimeout, SmsBody, SmsSender};
use pledge_transport::{
    OutboundMessage, StdoutTransport, Transport, TransportError, VonageAuth, VonageChannel,
    VonageConfig, VonageInboundWebhook, VonageMessagesClient, VonageStatusWebhook,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

async fn spawn_mock_vonage(app: Router) -> EndpointUrl {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    EndpointUrl::parse(&format!("http://{addr}")).unwrap()
}

#[tokio::test]
async fn stdout_transport_returns_simulated_receipt() {
    let transport = StdoutTransport;
    let receipt = transport
        .send(OutboundMessage {
            to: PhoneNumber::parse("+46701234567").unwrap(),
            body: SmsBody::parse("Pledge check: MEDIUM").unwrap(),
        })
        .await
        .unwrap();
    assert!(receipt.provider_message_id.as_str().starts_with("sim-"));
}

#[tokio::test]
async fn vonage_client_sends_messages_api_v1_sms_and_parses_uuid() {
    let app = Router::new().route(
        "/v1/messages",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["channel"], "sms");
            assert_eq!(body["message_type"], "text");
            assert_eq!(body["from"], "46700000000");
            assert_eq!(body["to"], "46701234567");
            assert_eq!(body["text"], "Hello from Pledge");
            (
                StatusCode::ACCEPTED,
                Json(json!({ "message_uuid": "vonage-uuid-123" })),
            )
        }),
    );

    let base_url = spawn_mock_vonage(app).await;
    let client = VonageMessagesClient::new(VonageConfig {
        base_url,
        channel: VonageChannel::Sms,
        from_sender: SmsSender::parse("+46700000000").unwrap(),
        auth: VonageAuth::BearerJwt("test-jwt-token".to_string()),
        timeout: RequestTimeout::DEFAULT_TRANSPORT,
    })
    .unwrap();

    let receipt = client
        .send(OutboundMessage {
            to: PhoneNumber::parse("+46701234567").unwrap(),
            body: SmsBody::parse("Hello from Pledge").unwrap(),
        })
        .await
        .unwrap();

    assert_eq!(receipt.provider_message_id.as_str(), "vonage-uuid-123");
}

#[tokio::test]
async fn vonage_client_supports_whatsapp_sandbox_channel() {
    let app = Router::new().route(
        "/v1/messages",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["channel"], "whatsapp");
            assert_eq!(body["message_type"], "text");
            assert_eq!(body["from"], "14157386102");
            assert_eq!(body["to"], "46701234567");
            (
                StatusCode::ACCEPTED,
                Json(json!({ "message_uuid": "wa-uuid-456" })),
            )
        }),
    );

    let base_url = spawn_mock_vonage(app).await;
    let client = VonageMessagesClient::new(VonageConfig {
        base_url,
        channel: VonageChannel::Whatsapp,
        from_sender: SmsSender::parse("14157386102").unwrap(),
        auth: VonageAuth::Basic {
            api_key: "key".to_string(),
            api_secret: "secret".to_string(),
        },
        timeout: RequestTimeout::DEFAULT_TRANSPORT,
    })
    .unwrap();

    assert_eq!(client.transport_name(), "vonage-messages-whatsapp");
    let receipt = client
        .send(OutboundMessage {
            to: PhoneNumber::parse("+46701234567").unwrap(),
            body: SmsBody::parse("Hello via WhatsApp Sandbox").unwrap(),
        })
        .await
        .unwrap();
    assert_eq!(receipt.provider_message_id.as_str(), "wa-uuid-456");
}

#[tokio::test]
async fn vonage_client_negative_rejects_provider_error_and_blank_uuid() {
    // 1. Upstream 401 Unauthorized -> TransportError::ProviderRejected
    let unauthorized_app = Router::new().route(
        "/v1/messages",
        post(|| async { (StatusCode::UNAUTHORIZED, "invalid credentials") }),
    );
    let base_url = spawn_mock_vonage(unauthorized_app).await;
    let client = VonageMessagesClient::new(VonageConfig {
        base_url,
        channel: VonageChannel::Sms,
        from_sender: SmsSender::parse("Vonage APIs").unwrap(),
        auth: VonageAuth::Basic {
            api_key: "bad".to_string(),
            api_secret: "secret".to_string(),
        },
        timeout: RequestTimeout::DEFAULT_TRANSPORT,
    })
    .unwrap();

    let err = client
        .send(OutboundMessage {
            to: PhoneNumber::parse("+46701234567").unwrap(),
            body: SmsBody::parse("Hello").unwrap(),
        })
        .await
        .unwrap_err();
    match err {
        TransportError::ProviderRejected { status, body } => {
            assert_eq!(status.get(), 401);
            assert!(body.contains("invalid credentials"));
        }
        other => panic!("expected ProviderRejected, got {other:?}"),
    }

    // 2. Empty message_uuid -> TransportError::InvalidProviderResponse
    let empty_uuid_app = Router::new().route(
        "/v1/messages",
        post(|| async { (StatusCode::ACCEPTED, Json(json!({ "message_uuid": "   " }))) }),
    );
    let base_url = spawn_mock_vonage(empty_uuid_app).await;
    let client = VonageMessagesClient::new(VonageConfig {
        base_url,
        channel: VonageChannel::Sms,
        from_sender: SmsSender::parse("Pledge").unwrap(),
        auth: VonageAuth::BearerJwt("tok".to_string()),
        timeout: RequestTimeout::DEFAULT_TRANSPORT,
    })
    .unwrap();

    let err = client
        .send(OutboundMessage {
            to: PhoneNumber::parse("+46701234567").unwrap(),
            body: SmsBody::parse("Hello").unwrap(),
        })
        .await
        .unwrap_err();
    assert!(matches!(err, TransportError::InvalidProviderResponse(_)));
}

#[test]
fn vonage_webhook_deserialization_positive_and_negative() {
    let inbound_json = r#"{
        "message_uuid": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        "from": "46701234567",
        "to": "46700000000",
        "text": "Kenneth will send notes by Friday",
        "channel": "sms",
        "message_type": "text"
    }"#;
    let inbound: VonageInboundWebhook = serde_json::from_str(inbound_json).unwrap();
    assert_eq!(inbound.from, "46701234567");
    assert_eq!(
        inbound.text.as_deref(),
        Some("Kenneth will send notes by Friday")
    );

    let status_json = r#"{"message_uuid":"m-1","status":"delivered","to":"46701234567"}"#;
    let status: VonageStatusWebhook = serde_json::from_str(status_json).unwrap();
    assert_eq!(status.status, "delivered");

    // Negative: missing required `from` field fails cleanly
    let bad_inbound = r#"{"message_uuid":"m-1","to":"46700000000","text":"hi"}"#;
    assert!(serde_json::from_str::<VonageInboundWebhook>(bad_inbound).is_err());
}

#[test]
fn vonage_webhook_jwt_verification_positive_and_negative() {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use hmac::{Hmac, Mac};
    use pledge_transport::verify_vonage_webhook_jwt;
    use sha2::{Digest, Sha256};

    let secret = "test-vonage-signature-secret";
    let body = br#"{"message_uuid":"m-99","from":"46701234567","to":"14157386102","text":"hi"}"#;
    let payload_hash = format!("{:x}", Sha256::digest(body));

    let header_b64 = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let claims_b64 = URL_SAFE_NO_PAD.encode(format!(r#"{{"payload_hash":"{payload_hash}"}}"#));
    let signing_input = format!("{header_b64}.{claims_b64}");

    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    let auth_header = format!("Bearer {signing_input}.{sig_b64}");

    // Valid signature + matching payload_hash succeeds
    assert!(verify_vonage_webhook_jwt(&auth_header, body, secret).is_ok());

    // Tampered body fails payload_hash check
    assert!(verify_vonage_webhook_jwt(&auth_header, b"{}", secret).is_err());

    // Wrong secret fails HS256 check
    assert!(verify_vonage_webhook_jwt(&auth_header, body, "wrong-secret").is_err());

    // Missing Bearer prefix fails
    assert!(verify_vonage_webhook_jwt("Basic abc", body, secret).is_err());
}
