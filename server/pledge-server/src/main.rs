use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand, ValueEnum};
use pledge_domain::{
    DisplayName, EndpointUrl, ModelName, OrgId, OrgName, OtpCode, PhoneNumber, PollInterval,
    RequestTimeout, SamplingTemperature, SmsSender,
};
use pledge_inference::{
    FallbackChainComposer, FallbackWorldKnowledgeClient, GeminiDecisionClient, HeuristicMockClient,
    LiveWorldKnowledgeClient, ModelClient, OpenAiCompatClient, OpenAiCompatConfig, SmsComposer,
    TavilyClient, WorldKnowledgeClient,
};
use pledge_server::{AppService, http, org_cli};
use pledge_store::{JsonFileStore, Store, TursoStore};
use pledge_transport::{
    StdoutTransport, Transport, TwoFactorVerifier, VonageAuth, VonageChannel, VonageConfig,
    VonageMessagesClient, VonageVerifyV2Client, VonageVerifyV2Config,
};
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "pledge",
    version,
    about = "Private local-model commitment reality-check over SMS (Vonage Messages API)"
)]
struct Cli {
    /// Model backend to use (`openai-compat` for local mlx_lm/llama-server/Ollama, or `mock` for offline demos).
    #[arg(
        long,
        global = true,
        env = "PLEDGE_MODEL_BACKEND",
        default_value = "mock"
    )]
    model_backend: ModelBackend,

    /// Base URL for an OpenAI-compatible local model server.
    #[arg(
        long,
        global = true,
        env = "PLEDGE_MODEL_URL",
        default_value = "http://127.0.0.1:8080/v1"
    )]
    model_url: String,

    /// Model identifier served by the local OpenAI-compatible server.
    #[arg(
        long,
        global = true,
        env = "PLEDGE_MODEL_NAME",
        default_value = "qwen3.5-4b-commitment"
    )]
    model_name: String,

    /// Send only the active SMS draft to Jev for a clarity check and effort estimate.
    #[arg(long, global = true, env = "PLEDGE_SMS_JEV", default_value_t = false)]
    sms_jev: bool,

    /// Optional bearer token for the model server.
    #[arg(long, global = true, env = "PLEDGE_MODEL_API_KEY")]
    model_api_key: Option<String>,

    /// Path to the persistent commitment database (Turso `.db` by default, or `.json` for legacy JSON).
    #[arg(
        long,
        global = true,
        env = "PLEDGE_LEDGER_PATH",
        default_value = "server/data/pledge.db"
    )]
    ledger_path: PathBuf,

    #[command(subcommand)]
    command: SubCommand,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum ModelBackend {
    Mock,
    OpenaiCompat,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum CliVonageChannel {
    Sms,
    Whatsapp,
}

impl From<CliVonageChannel> for VonageChannel {
    fn from(value: CliVonageChannel) -> Self {
        match value {
            CliVonageChannel::Sms => Self::Sms,
            CliVonageChannel::Whatsapp => Self::Whatsapp,
        }
    }
}

#[derive(Subcommand, Debug)]
enum SubCommand {
    /// Start the HTTP server exposing Vonage Messages API webhooks and `/api/v1/forecast`.
    Serve {
        /// Address to bind the HTTP server.
        #[arg(long, env = "PLEDGE_BIND", default_value = "0.0.0.0:3000")]
        bind: SocketAddr,

        /// Vonage Messages API base URL (`https://api.nexmo.com` or `https://messages-sandbox.nexmo.com`).
        #[arg(long, env = "VONAGE_BASE_URL", default_value = "https://api.nexmo.com")]
        vonage_base_url: String,

        /// Vonage Messages API channel (`sms` or `whatsapp` for the free 2-way Messages Sandbox).
        #[arg(long, env = "VONAGE_CHANNEL", default_value = "sms")]
        vonage_channel: CliVonageChannel,

        /// Vonage sender phone number (E.164). If omitted, replies print to stdout.
        #[arg(long, env = "VONAGE_FROM_NUMBER")]
        vonage_from: Option<String>,

        /// Vonage Messages API Bearer JWT (preferred in production).
        #[arg(long, env = "VONAGE_JWT")]
        vonage_jwt: Option<String>,

        /// Vonage API key (alternative Basic auth, great for sandbox).
        #[arg(long, env = "VONAGE_API_KEY")]
        vonage_api_key: Option<String>,

        /// Vonage API secret (paired with `VONAGE_API_KEY`).
        #[arg(long, env = "VONAGE_API_SECRET")]
        vonage_api_secret: Option<String>,

        /// Optional Vonage webhook signature secret (enforces HS256 JWT + SHA-256 `payload_hash` verification).
        #[arg(long, env = "VONAGE_SIGNATURE_SECRET")]
        vonage_signature_secret: Option<String>,
    },
    /// Run an interactive local SMS simulator in your terminal (no Vonage credentials needed).
    Sim {
        /// Simulated sender phone number.
        #[arg(long, default_value = "+46701234567")]
        from: String,
    },
    /// Export anonymized, labeled JSONL traces from closed commitments for continuous model learning.
    ExportTraces {
        /// Destination JSONL file path (prints to stdout if omitted).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Open a live server-wide monitor showing ALL incoming & outgoing messages across channels.
    Monitor {
        /// Base URL of the running `pledge serve` HTTP server.
        #[arg(
            long,
            env = "PLEDGE_SERVER_URL",
            default_value = "http://127.0.0.1:3001"
        )]
        server: String,
        /// Refresh interval in seconds (`1..=60`).
        #[arg(long, default_value_t = 1)]
        interval_secs: u64,
        /// Render one snapshot and exit instead of monitoring continuously.
        #[arg(long)]
        once: bool,
    },
    /// Manage mini-organisations and open a live terminal org view against a running `pledge serve`.
    Org {
        /// Base URL of the running `pledge serve` HTTP server.
        #[arg(
            long,
            env = "PLEDGE_SERVER_URL",
            default_value = "http://127.0.0.1:3001"
        )]
        server: String,

        #[command(subcommand)]
        action: OrgAction,
    },
}

#[derive(Subcommand, Debug)]
enum OrgAction {
    /// Create a new mini-organisation on the running server.
    Create {
        /// Organisation display name (e.g. `"Acme Nordic"`).
        name: String,
    },
    /// Join an existing mini-organisation by phone number and display name.
    Join {
        /// Organisation code (e.g. `ORG-5347`).
        org_id: String,
        /// E.164 phone number (e.g. `+46701234567`).
        #[arg(long)]
        phone: String,
        /// Your display name in the team (e.g. `"Alice"`).
        #[arg(long)]
        name: String,
        /// Require interactive Vonage 2FA OTP verification before granting access.
        #[arg(long = "2fa", default_value_t = false)]
        require_2fa: bool,
        /// Optional 6-digit OTP code (non-interactive 2FA verification).
        #[arg(long)]
        code: Option<String>,
    },
    /// Open a live auto-refreshing terminal dashboard for an organisation.
    Watch {
        /// Organisation code (e.g. `ORG-5347`).
        org_id: String,
        /// Refresh interval in seconds (`1..=60`).
        #[arg(long, default_value_t = 2)]
        interval_secs: u64,
        /// Render one snapshot and exit instead of watching continuously.
        #[arg(long)]
        once: bool,
    },
    /// Join the live server session from your terminal (shares org memory with SMS/WhatsApp users).
    Chat {
        /// E.164 phone number identifying your session (e.g. `+46701234567`).
        #[arg(long, default_value = "+46701234567")]
        phone: String,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();

    let filter = match cli.command {
        // Keep interactive CLI commands clean from RUST_LOG=info noise in .env.
        SubCommand::Sim { .. }
        | SubCommand::ExportTraces { .. }
        | SubCommand::Org { .. }
        | SubCommand::Monitor { .. } => {
            EnvFilter::try_from_env("PLEDGE_SIM_LOG").unwrap_or_else(|_| EnvFilter::new("warn"))
        }
        SubCommand::Serve { .. } => {
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
        }
    };
    tracing_subscriber::fmt().with_env_filter(filter).init();

    // `pledge org ...` and `pledge monitor` talk over HTTP so they never contend with TursoDB's file lock.
    match cli.command {
        SubCommand::Org { server, action } => return run_org_command(&server, action).await,
        SubCommand::Monitor {
            server,
            interval_secs,
            once,
        } => {
            let server_url = EndpointUrl::parse(&server)?;
            let interval = PollInterval::from_secs(interval_secs)?;
            return org_cli::monitor_remote(&server_url, interval, once).await;
        }
        _ => {}
    }

    let (model, base_composer, local_qwen_opt) = build_model_clients(&cli)?;
    let sms_reader = build_sms_reader(&cli)?;
    let (composer, world, gemini_decision) =
        build_live_partner_layer(&cli, base_composer, local_qwen_opt)?;

    let store = open_store(&cli.ledger_path).await?;

    match cli.command {
        SubCommand::Serve {
            bind,
            vonage_base_url,
            vonage_channel,
            vonage_from,
            vonage_jwt,
            vonage_api_key,
            vonage_api_secret,
            vonage_signature_secret,
        } => {
            let verifier = build_two_factor_verifier(
                &vonage_base_url,
                vonage_channel.into(),
                vonage_jwt.clone(),
                vonage_api_key.clone(),
                vonage_api_secret.clone(),
            )?;
            let transport = build_transport(
                &vonage_base_url,
                vonage_channel.into(),
                vonage_from,
                vonage_jwt,
                vonage_api_key,
                vonage_api_secret,
            )?;

            let service = AppService::with_composer(model, composer, store, transport)
                .with_sms_reader(sms_reader)
                .with_gemini_decision(gemini_decision)
                .with_world_knowledge(world)
                .with_two_factor_verifier(verifier);
            serve_http(bind, &cli.ledger_path, service, vonage_signature_secret).await?;
        }
        SubCommand::Sim { from } => {
            let phone = PhoneNumber::parse(&from)?;
            let service =
                AppService::with_composer(model, composer, store, Arc::new(StdoutTransport))
                    .with_sms_reader(sms_reader)
                    .with_gemini_decision(gemini_decision)
                    .with_world_knowledge(world);
            run_simulator(service, phone).await?;
        }
        SubCommand::ExportTraces { output } => {
            let service =
                AppService::with_composer(model, composer, store, Arc::new(StdoutTransport))
                    .with_sms_reader(sms_reader)
                    .with_gemini_decision(gemini_decision)
                    .with_world_knowledge(world);
            export_traces_cli(&service, output).await?;
        }
        SubCommand::Org { .. } | SubCommand::Monitor { .. } => {
            unreachable!("handled before opening local store")
        }
    }

    Ok(())
}

async fn run_org_command(
    raw_server: &str,
    action: OrgAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let server_url = EndpointUrl::parse(raw_server)?;
    match action {
        OrgAction::Create { name } => {
            let org_name = OrgName::parse(&name)?;
            let org = org_cli::create_org_remote(&server_url, &org_name).await?;
            println!("Created organisation {} ({})", org.name, org.id);
            println!(
                "Teammates can join via SMS/WhatsApp (`JOIN {} <Name>`) or CLI (`pledge org join {} --phone +... --name <Name>`).",
                org.id, org.id
            );
        }
        OrgAction::Join {
            org_id,
            phone,
            name,
            require_2fa,
            code,
        } => {
            let org_id = OrgId::parse(&org_id)?;
            let phone = PhoneNumber::parse(&phone)?;
            let display_name = DisplayName::parse(&name)?;
            if require_2fa || code.is_some() {
                let parsed_code = match code {
                    Some(raw) => Some(OtpCode::parse(&raw)?),
                    None => None,
                };
                let outcome = org_cli::join_org_with_2fa_remote(
                    &server_url,
                    &org_id,
                    &phone,
                    &display_name,
                    parsed_code.as_ref(),
                )
                .await?;
                if let Some(user) = outcome.user {
                    println!(
                        "2FA VERIFIED — Access Granted: {} joined {} (+{})",
                        user.display_name, user.org_id, user.phone
                    );
                } else {
                    return Err(format!("2FA DENIED — {}", outcome.reason).into());
                }
            } else {
                let user =
                    org_cli::join_org_remote(&server_url, &org_id, &phone, &display_name).await?;
                println!(
                    "Joined {} as {} ({}) — VERIFIED",
                    user.org_id, user.display_name, user.phone
                );
            }
        }
        OrgAction::Watch {
            org_id,
            interval_secs,
            once,
        } => {
            let org_id = OrgId::parse(&org_id)?;
            let interval = PollInterval::from_secs(interval_secs)?;
            org_cli::watch_org_remote(&server_url, &org_id, interval, once).await?;
        }
        OrgAction::Chat { phone } => {
            let phone = PhoneNumber::parse(&phone)?;
            org_cli::chat_remote(&server_url, &phone).await?;
        }
    }
    Ok(())
}

async fn export_traces_cli(
    service: &AppService,
    output: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let traces = service.export_learning_traces().await?;
    let mut lines = String::new();
    for trace in &traces {
        lines.push_str(&serde_json::to_string(trace)?);
        lines.push('\n');
    }
    if let Some(path) = output {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, lines)?;
        println!(
            "Exported {} learning trace(s) to {}",
            traces.len(),
            path.display()
        );
    } else {
        print!("{lines}");
    }
    Ok(())
}

fn build_sms_reader(
    cli: &Cli,
) -> Result<Option<Arc<pledge_inference::jev::JevReader>>, Box<dyn std::error::Error>> {
    Ok(
        if cli.sms_jev && matches!(cli.model_backend, ModelBackend::OpenaiCompat) {
            let url = std::env::var("TYPESAFE_API_URL")
                .unwrap_or_else(|_| "https://api.typesafe.ai/v1/systemone".into());
            let key = non_empty(std::env::var("TYPESAFE_API_KEY").ok())
                .ok_or("PLEDGE_SMS_JEV requires TYPESAFE_API_KEY")?;
            Some(Arc::new(pledge_inference::jev::JevReader::new(
                EndpointUrl::parse(&url)?,
                key,
            )?))
        } else {
            None
        },
    )
}

type ModelClients = (
    Arc<dyn ModelClient>,
    Arc<dyn SmsComposer>,
    Option<OpenAiCompatClient>,
);

fn build_model_clients(cli: &Cli) -> Result<ModelClients, Box<dyn std::error::Error>> {
    match cli.model_backend {
        ModelBackend::Mock => {
            let mock = Arc::new(HeuristicMockClient);
            Ok((mock.clone(), mock, None))
        }
        ModelBackend::OpenaiCompat => {
            let raw_client = OpenAiCompatClient::new(OpenAiCompatConfig {
                base_url: EndpointUrl::parse(&cli.model_url)?,
                model: ModelName::parse(&cli.model_name)?,
                api_key: non_empty(cli.model_api_key.clone()),
                timeout: RequestTimeout::DEFAULT_MODEL,
                temperature: SamplingTemperature::DETERMINISTIC,
            })?;
            let client = Arc::new(raw_client.clone());
            Ok((client.clone(), client, Some(raw_client)))
        }
    }
}

type LivePartnerLayer = (
    Arc<dyn SmsComposer>,
    Arc<dyn WorldKnowledgeClient>,
    Option<Arc<GeminiDecisionClient>>,
);

async fn open_store(path: &std::path::Path) -> Result<Arc<dyn Store>, Box<dyn std::error::Error>> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        Ok(Arc::new(JsonFileStore::open(path)?))
    } else {
        Ok(Arc::new(TursoStore::open(path).await?))
    }
}

async fn serve_http(
    bind: SocketAddr,
    ledger_path: &std::path::Path,
    service: AppService,
    vonage_signature_secret: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let webhook_secret = non_empty(vonage_signature_secret);
    info!(
        %bind,
        model = %service.model_backend(),
        transport = service.transport_name(),
        ledger = %ledger_path.display(),
        webhook_signature_enforced = webhook_secret.is_some(),
        "starting pledge server"
    );

    let app = http::router_with_webhook_secret(service, webhook_secret);
    let listener = TcpListener::bind(bind).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn is_env_truthy(var: &str) -> bool {
    std::env::var(var)
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

fn build_live_partner_layer(
    _cli: &Cli,
    base_composer: Arc<dyn SmsComposer>,
    local_qwen: Option<OpenAiCompatClient>,
) -> Result<LivePartnerLayer, Box<dyn std::error::Error>> {
    if is_env_truthy("PLEDGE_OFFLINE") {
        let world: Arc<dyn WorldKnowledgeClient> = match local_qwen {
            Some(qwen) => Arc::new(LiveWorldKnowledgeClient::new(None, None, Some(qwen))),
            None => Arc::new(FallbackWorldKnowledgeClient),
        };
        return Ok((base_composer, world, None));
    }

    let tavily = if let Some(key) = non_empty(std::env::var("TAVILY_API_KEY").ok()) {
        let url = std::env::var("TAVILY_BASE_URL")
            .unwrap_or_else(|_| "https://api.tavily.com".to_string());
        Some(TavilyClient::new(EndpointUrl::parse(&url)?, key)?)
    } else {
        None
    };

    let (gemini_chat, gemini_decision) =
        if let Some(key) = non_empty(std::env::var("GEMINI_API_KEY").ok()) {
            let api_url = std::env::var("GEMINI_API_URL").unwrap_or_else(|_| {
                "https://generativelanguage.googleapis.com/v1beta/openai".to_string()
            });
            let live_model = std::env::var("GEMINI_LIVE_MODEL")
                .unwrap_or_else(|_| "gemini-4-hydrogen".to_string());
            let timeout = RequestTimeout::from_duration(std::time::Duration::from_secs(15))
                .unwrap_or(RequestTimeout::DEFAULT_TRANSPORT);
            let chat = OpenAiCompatClient::new(OpenAiCompatConfig {
                base_url: EndpointUrl::parse(&api_url)?,
                model: ModelName::parse(&live_model)?,
                api_key: Some(key.clone()),
                timeout,
                temperature: SamplingTemperature::DETERMINISTIC,
            })?;

            let dec_url = std::env::var("GEMINI_DECISIONS_URL").unwrap_or_else(|_| {
                "https://generativelanguage.googleapis.com/v1beta/decisions".to_string()
            });
            let dec = Arc::new(GeminiDecisionClient::new(
                EndpointUrl::parse(&dec_url)?,
                key,
            )?);
            (Some(chat), Some(dec))
        } else {
            (None, None)
        };

    let composer: Arc<dyn SmsComposer> = match &gemini_chat {
        Some(g) => Arc::new(FallbackChainComposer::new(g.clone(), base_composer)),
        None => base_composer,
    };

    let world: Arc<dyn WorldKnowledgeClient> =
        if tavily.is_some() || gemini_chat.is_some() || local_qwen.is_some() {
            Arc::new(LiveWorldKnowledgeClient::new(
                tavily,
                gemini_chat,
                local_qwen,
            ))
        } else {
            Arc::new(FallbackWorldKnowledgeClient)
        };

    Ok((composer, world, gemini_decision))
}

fn build_two_factor_verifier(
    base_url: &str,
    channel: VonageChannel,
    jwt: Option<String>,
    api_key: Option<String>,
    api_secret: Option<String>,
) -> Result<Option<Arc<dyn TwoFactorVerifier>>, Box<dyn std::error::Error>> {
    if !is_env_truthy("VONAGE_VERIFY_V2") {
        return Ok(None);
    }
    let auth = if let Some(token) = non_empty(jwt) {
        VonageAuth::BearerJwt(token)
    } else if let (Some(key), Some(secret)) = (non_empty(api_key), non_empty(api_secret)) {
        VonageAuth::Basic {
            api_key: key,
            api_secret: secret,
        }
    } else {
        return Ok(None);
    };
    let brand = std::env::var("VONAGE_VERIFY_BRAND").unwrap_or_else(|_| "Pledge".to_string());
    let client = VonageVerifyV2Client::new(VonageVerifyV2Config {
        base_url: EndpointUrl::parse(base_url)?,
        brand,
        channel,
        auth,
        timeout: RequestTimeout::DEFAULT_TRANSPORT,
    })?;
    Ok(Some(Arc::new(client)))
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn build_transport(
    base_url: &str,
    channel: VonageChannel,
    from_number: Option<String>,
    jwt: Option<String>,
    api_key: Option<String>,
    api_secret: Option<String>,
) -> Result<Arc<dyn Transport>, Box<dyn std::error::Error>> {
    let Some(from_raw) = non_empty(from_number) else {
        info!("VONAGE_FROM_NUMBER not set; using stdout-sim transport");
        return Ok(Arc::new(StdoutTransport));
    };

    let auth = if let Some(token) = non_empty(jwt) {
        VonageAuth::BearerJwt(token)
    } else if let (Some(key), Some(secret)) = (non_empty(api_key), non_empty(api_secret)) {
        VonageAuth::Basic {
            api_key: key,
            api_secret: secret,
        }
    } else {
        info!("Vonage credentials not set; falling back to stdout-sim transport");
        return Ok(Arc::new(StdoutTransport));
    };

    let client = VonageMessagesClient::new(VonageConfig {
        base_url: EndpointUrl::parse(base_url)?,
        channel,
        from_sender: SmsSender::parse(&from_raw)?,
        auth,
        timeout: RequestTimeout::DEFAULT_TRANSPORT,
    })?;
    Ok(Arc::new(client))
}

async fn run_simulator(
    service: AppService,
    phone: PhoneNumber,
) -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "Pledge SMS Simulator ({phone}) — backend: {}",
        service.model_backend()
    );
    println!("Type an SMS message and press Enter (type 'quit' to exit).\n");

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("SMS> ");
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
        let reply = service.process_message(&phone, trimmed).await?;
        println!("\n[Pledge SMS Reply]\n{reply}\n");
    }

    Ok(())
}
