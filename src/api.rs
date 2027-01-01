use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{
        ConnectInfo, DefaultBodyLimit, Multipart, Path, Query, Request, State, ws::WebSocketUpgrade,
    },
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header, uri::Authority},
    response::{IntoResponse, Response},
    routing::{any, delete, get, get_service, patch, post},
};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use axum_server::Handle;
use base64::Engine as _;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::{
        CompressionLayer,
        predicate::{DefaultPredicate, NotForContentType, Predicate},
    },
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};
use uuid::Uuid;

#[cfg(unix)]
use crate::broker::BrokerWebSocket;
#[cfg(unix)]
use crate::terminal_control::{
    BrowserTabCommandAck, BrowserTabHeartbeat, BrowserTabSnapshot, ControlError,
    TerminalControlDefaults, TerminalControlDetail, TerminalControlService, TerminalControlSummary,
    UpdateTerminalControl,
};
use crate::{
    access::{
        AccessDecision, AccessSnapshot, AddSecretGrant, SecretApproval, SecretGrantView,
        SudoApproval,
    },
    activity_view::{ActivityView, ActivityViewService},
    agent_integrations::{
        AgentIntegrationAction, AgentIntegrationProvider, AgentIntegrationService,
        AgentIntegrationsConfig,
    },
    artifact_skill::{ArtifactSkillAction, ArtifactSkillConfig, ArtifactSkillService},
    artifacts,
    auth::{AuthError, AuthService, LoginLimiter, SESSION_LIFETIME_DAYS},
    build,
    debug_recording::{
        DebugRecordingAction, DebugRecordingControl, DebugRecordingExport, DebugRecordingManager,
        DebugRecordingStatus,
    },
    files::{self, FileError},
    fili::{FiliClientConfig, FiliStream, UpdateFiliSettings},
    panels::{self, PanelDocument, PanelError, PanelReply},
    pushover::{PushoverConfig, PushoverNotification, PushoverService, UpdatePushoverConfig},
    status::{StatusPayload, StatusService, StatusSettings, UpdateStatusSettings},
    terminal::{CreateTerminal, RenameTerminal, TerminalError, TerminalInfo},
    update::{UpdateConfig, UpdateError, UpdateService, UpdateStatus},
    workspace::{
        SessionBrokerInfo, SessionConnection, TERMINAL_STREAM_PROTOCOL, TerminalSocketQuery,
        WorkspaceBackend, WorkspaceError, serve_terminal_socket,
    },
};
#[cfg(unix)]
use axum::extract::ws::{Message, WebSocket};
#[cfg(unix)]
use futures_util::{SinkExt, StreamExt};

const SESSION_COOKIE: &str = "term_server_session";

#[derive(Clone)]
pub struct AppState {
    pub auth: AuthService,
    pub review_directory: PathBuf,
    pub workspace: WorkspaceBackend,
    #[cfg(unix)]
    pub terminal_control: Arc<TerminalControlService>,
    pub login_limiter: Arc<LoginLimiter>,
    pub allowed_origins: Arc<[String]>,
    pub secure: bool,
    pub secure_cookie: bool,
    pub scrollback_lines: u32,
    pub max_panes: u8,
    pub cached_terminals: u16,
    pub hostname: String,
    pub updates: Arc<UpdateService>,
    pub agent_integrations: Arc<AgentIntegrationService>,
    pub activity_views: ActivityViewService,
    pub artifact_skill: Arc<ArtifactSkillService>,
    pub server_control: ServerControl,
    pub debug_recording: Arc<DebugRecordingManager>,
    pub pushover: Arc<PushoverService>,
    pub status_modules: Arc<StatusService>,
}

#[derive(Clone)]
pub struct ServerControl {
    handle: Handle<SocketAddr>,
    restart_requested: Arc<AtomicBool>,
    broker_restart_requested: Arc<AtomicBool>,
}

impl ServerControl {
    pub fn new(handle: Handle<SocketAddr>) -> Self {
        Self {
            handle,
            restart_requested: Arc::new(AtomicBool::new(false)),
            broker_restart_requested: Arc::new(AtomicBool::new(false)),
        }
    }

    fn begin_shutdown(&self) {
        self.handle
            .graceful_shutdown(Some(std::time::Duration::from_secs(5)));
    }

    pub fn shutdown(&self) {
        self.begin_shutdown();
    }

    pub fn restart(&self) {
        self.restart_requested.store(true, Ordering::SeqCst);
        self.begin_shutdown();
    }

    pub fn restart_requested(&self) -> bool {
        self.restart_requested.load(Ordering::SeqCst)
    }

    pub fn restart_broker(&self) {
        self.broker_restart_requested.store(true, Ordering::SeqCst);
        self.restart();
    }

    pub fn broker_restart_requested(&self) -> bool {
        self.broker_restart_requested.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("authentication required")]
    Unauthorized,
    #[error("invalid password")]
    InvalidLogin,
    #[error("origin is not allowed")]
    ForbiddenOrigin,
    #[error("terminal not found")]
    NotFound,
    #[error("process is no longer running in this terminal")]
    ProcessNotFound,
    #[error("file or directory not found")]
    FileNotFound,
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    UpgradeRequired(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Gone(String),
    #[error("{0}")]
    PayloadTooLarge(String),
    #[error("{0}")]
    BadGateway(String),
    #[error("too many login attempts; try again in {0} seconds")]
    RateLimited(u64),
    #[error("internal server error")]
    Internal,
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, retry_after) = match self {
            Self::Unauthorized | Self::InvalidLogin => (StatusCode::UNAUTHORIZED, None),
            Self::ForbiddenOrigin => (StatusCode::FORBIDDEN, None),
            Self::NotFound | Self::ProcessNotFound | Self::FileNotFound => {
                (StatusCode::NOT_FOUND, None)
            }
            Self::BadRequest(_) => (StatusCode::BAD_REQUEST, None),
            Self::UpgradeRequired(_) => (StatusCode::UPGRADE_REQUIRED, None),
            Self::Conflict(_) => (StatusCode::CONFLICT, None),
            Self::Gone(_) => (StatusCode::GONE, None),
            Self::PayloadTooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, None),
            Self::BadGateway(_) => (StatusCode::BAD_GATEWAY, None),
            Self::RateLimited(seconds) => (StatusCode::TOO_MANY_REQUESTS, Some(seconds)),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, None),
        };
        let message = self.to_string();
        let mut response = (status, Json(ErrorBody { error: message })).into_response();
        if let Some(seconds) = retry_after
            && let Ok(value) = HeaderValue::from_str(&seconds.to_string())
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        response
    }
}

impl From<TerminalError> for ApiError {
    fn from(error: TerminalError) -> Self {
        Self::BadRequest(error.to_string())
    }
}

impl From<WorkspaceError> for ApiError {
    fn from(error: WorkspaceError) -> Self {
        match error.status() {
            Some(StatusCode::NOT_FOUND) => Self::NotFound,
            Some(StatusCode::BAD_REQUEST) => Self::BadRequest(error.to_string()),
            Some(StatusCode::CONFLICT) => Self::Conflict(error.to_string()),
            Some(StatusCode::GONE) => Self::Gone(error.to_string()),
            _ => Self::BadGateway(error.to_string()),
        }
    }
}

#[cfg(unix)]
impl From<ControlError> for ApiError {
    fn from(error: ControlError) -> Self {
        match error {
            ControlError::Unauthorized => Self::Unauthorized,
            ControlError::ControlDisabled
            | ControlError::NotShared
            | ControlError::ReadOnly
            | ControlError::Denied(_) => Self::Conflict(error.to_string()),
            ControlError::Invalid(message) => Self::BadRequest(message),
            ControlError::Workspace(error) => error.into(),
            ControlError::Unavailable(message) => Self::BadGateway(message),
            ControlError::Io(_) | ControlError::Json(_) => Self::Internal,
        }
    }
}

impl From<AuthError> for ApiError {
    fn from(_error: AuthError) -> Self {
        Self::Internal
    }
}

impl From<FileError> for ApiError {
    fn from(error: FileError) -> Self {
        let message = error.to_string();
        match error {
            FileError::NotFound => Self::FileNotFound,
            FileError::Conflict => Self::Conflict(message),
            FileError::TooLarge => Self::PayloadTooLarge(message),
            FileError::Io(_) => Self::Internal,
            _ => Self::BadRequest(message),
        }
    }
}

impl From<UpdateError> for ApiError {
    fn from(error: UpdateError) -> Self {
        match error {
            UpdateError::InvalidChannel => Self::BadRequest(error.to_string()),
            UpdateError::Settings(_) => Self::Internal,
            UpdateError::Unsupported(_)
            | UpdateError::Busy
            | UpdateError::Stale
            | UpdateError::AlreadyCurrent => Self::Conflict(error.to_string()),
            _ => Self::BadGateway(error.to_string()),
        }
    }
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

#[derive(Serialize)]
struct SessionResponse {
    authenticated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClientConfig {
    scrollback_lines: u32,
    max_panes: u8,
    cached_terminals: u16,
    secure: bool,
    hostname: String,
    password_managed_externally: bool,
    virtual_audio_available: bool,
    fili: FiliClientConfig,
    agent_integrations: AgentIntegrationsConfig,
    artifact_skill: ArtifactSkillConfig,
    pushover: PushoverConfig,
    status_modules: StatusSettings,
    build: build::BuildInfo,
    broker: Option<SessionBrokerInfo>,
    updates: UpdateConfig,
}

#[derive(Debug, Default, Deserialize)]
struct ConfigQuery {
    #[serde(rename = "agentIntegrations")]
    agent_integrations: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClientTerminalInfo {
    #[serde(flatten)]
    terminal: TerminalInfo,
    activity_viewed: ActivityView,
    #[cfg(unix)]
    control: TerminalControlSummary,
}

impl ClientTerminalInfo {
    fn new(terminal: TerminalInfo, state: &AppState) -> Self {
        Self {
            activity_viewed: state.activity_views.get(terminal.id),
            #[cfg(unix)]
            control: state.terminal_control.summary(terminal.id),
            terminal,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateActivityView {
    agent_completed_at: Option<u64>,
    command_completed_at: Option<u64>,
    program_completed_at: Option<u64>,
}

fn validated_activity_view(
    terminal: &TerminalInfo,
    request: &UpdateActivityView,
) -> Result<ActivityView, ApiError> {
    let agent_completed_at = request.agent_completed_at.unwrap_or_default();
    let observable_agent_completion = terminal
        .agent
        .as_ref()
        .and_then(|agent| agent.completed_at)
        .unwrap_or_default();
    if agent_completed_at > observable_agent_completion {
        return Err(ApiError::BadRequest(
            "agent completion watermark is newer than the terminal state".to_owned(),
        ));
    }

    let command_completed_at = request.command_completed_at.unwrap_or_default();
    let observable_command_completion = terminal
        .command
        .as_ref()
        .and_then(|command| command.completed_at)
        .unwrap_or_default();
    if command_completed_at > observable_command_completion {
        return Err(ApiError::BadRequest(
            "command completion watermark is newer than the terminal state".to_owned(),
        ));
    }

    let program_completed_at = request.program_completed_at.unwrap_or_default();
    let latest_result = terminal
        .programs
        .iter()
        .filter(|r| r.state.finished())
        .map(|r| r.updated_at)
        .max()
        .unwrap_or_default();
    if program_completed_at > latest_result {
        return Err(ApiError::BadRequest(
            "program completion watermark is newer than the terminal state".to_owned(),
        ));
    }

    Ok(ActivityView {
        agent_completed_at,
        command_completed_at,
        program_completed_at,
    })
}

#[derive(Debug, Deserialize)]
struct InstallUpdateRequest {
    commit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateChannelRequest {
    channel: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestartBrokerRequest {
    close_terminals: bool,
}

#[derive(Debug, Deserialize)]
struct UpdateAgentIntegrationRequest {
    action: AgentIntegrationAction,
}

#[derive(Debug, Deserialize)]
struct UpdateArtifactSkillRequest {
    action: ArtifactSkillAction,
}

#[derive(Debug, Deserialize)]
struct FilePathQuery {
    path: String,
    cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProbeFilesRequest {
    paths: Vec<String>,
    cwd: Option<String>,
}

#[derive(Debug, Serialize)]
struct ProbeFilesResponse {
    entries: Vec<Option<files::FileEntry>>,
}

/// The most paths one probe answers. The terminal asks about every spelling a
/// name with spaces could have, which is a few dozen at the very most.
const MAX_PROBE_PATHS: usize = 64;

#[derive(Debug, Deserialize)]
struct FileSearchQuery {
    root: String,
    cwd: Option<String>,
    query: String,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveFileRequest {
    path: String,
    cwd: Option<String>,
    content: String,
    version: String,
}

fn authenticated(jar: &CookieJar, state: &AppState) -> bool {
    state
        .auth
        .verify_session(jar.get(SESSION_COOKIE).map(Cookie::value))
}

fn require_auth(jar: &CookieJar, state: &AppState) -> Result<(), ApiError> {
    authenticated(jar, state)
        .then_some(())
        .ok_or(ApiError::Unauthorized)
}

fn session_cookie(state: &AppState) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, state.auth.create_session()))
        .path("/")
        .http_only(true)
        .secure(state.secure || state.secure_cookie)
        .same_site(SameSite::Strict)
        .max_age(Duration::days(SESSION_LIFETIME_DAYS))
        .build()
}

fn expired_session_cookie(state: &AppState) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, ""))
        .path("/")
        .http_only(true)
        .secure(state.secure || state.secure_cookie)
        .same_site(SameSite::Strict)
        .max_age(Duration::ZERO)
        .build()
}

fn require_origin(headers: &HeaderMap, uri: &Uri, state: &AppState) -> Result<(), ApiError> {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return Ok(());
    };
    let origin = origin
        .to_str()
        .map_err(|_| ApiError::ForbiddenOrigin)?
        .trim_end_matches('/');
    if state
        .allowed_origins
        .iter()
        .any(|allowed| allowed.trim_end_matches('/') == origin)
    {
        return Ok(());
    }
    let authority = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| uri.authority().map(|authority| authority.as_str()))
        .ok_or(ApiError::ForbiddenOrigin)?;
    let scheme = if state.secure || state.secure_cookie {
        "https"
    } else {
        "http"
    };
    (origin == format!("{scheme}://{authority}"))
        .then_some(())
        .ok_or(ApiError::ForbiddenOrigin)
}

fn require_sensitive_access(
    headers: &HeaderMap,
    uri: &Uri,
    jar: &CookieJar,
    state: &AppState,
) -> Result<(), ApiError> {
    if !headers.contains_key(header::ORIGIN) {
        return Err(ApiError::ForbiddenOrigin);
    }
    require_origin(headers, uri, state)?;
    require_auth(jar, state)?;
    if !state.secure && !state.secure_cookie && !cfg!(feature = "e2e") {
        return Err(ApiError::UpgradeRequired(
            "secret and sudo approvals require HTTPS".to_owned(),
        ));
    }
    Ok(())
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

fn request_hostname(headers: &HeaderMap, fallback: &str) -> String {
    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Authority>().ok())
        .map(|authority| authority.host().trim_matches(['[', ']']).to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

async fn web_manifest(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let hostname = request_hostname(&headers, &state.hostname);
    let name = format!("{hostname} Term Server");
    let icon_revision = build::COMMIT;
    let manifest = serde_json::json!({
        "id": "/",
        "name": name,
        "short_name": name,
        "description": "A fast, secure terminal workspace that lives in your browser.",
        "theme_color": "#181818",
        "background_color": "#181818",
        "display": "standalone",
        "orientation": "any",
        "scope": "/",
        "start_url": "/",
        "lang": "en",
        "categories": ["developer", "productivity", "utilities"],
        "icons": [
            {
                "src": format!("/pwa-192x192.png?v={icon_revision}"),
                "sizes": "192x192",
                "type": "image/png",
                "purpose": "any"
            },
            {
                "src": format!("/pwa-512x512.png?v={icon_revision}"),
                "sizes": "512x512",
                "type": "image/png",
                "purpose": "any"
            },
            {
                "src": format!("/pwa-maskable-512x512.png?v={icon_revision}"),
                "sizes": "512x512",
                "type": "image/png",
                "purpose": "maskable"
            }
        ]
    });
    let mut response = Json(manifest).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/manifest+json"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

async fn session(State(state): State<AppState>, jar: CookieJar) -> Json<SessionResponse> {
    Json(SessionResponse {
        authenticated: authenticated(&jar, &state),
    })
}

async fn login(
    State(state): State<AppState>,
    ConnectInfo(client_address): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<LoginRequest>,
) -> Result<(CookieJar, Json<serde_json::Value>), ApiError> {
    require_origin(&headers, &uri, &state)?;
    if body.password.len() > 4096 {
        return Err(ApiError::BadRequest("password is too long".to_owned()));
    }
    let client = client_address.ip().to_string();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    state
        .login_limiter
        .consume(&client, now)
        .map_err(ApiError::RateLimited)?;
    if !state.auth.verify_password(body.password).await? {
        return Err(ApiError::InvalidLogin);
    }
    state.login_limiter.reset(&client);

    Ok((
        jar.add(session_cookie(&state)),
        Json(serde_json::json!({ "ok": true })),
    ))
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<(CookieJar, Json<serde_json::Value>), ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    Ok((
        jar.remove(expired_session_cookie(&state)),
        Json(serde_json::json!({ "ok": true })),
    ))
}

async fn clear_site_data(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<(CookieJar, Response), ApiError> {
    require_origin(&headers, &uri, &state)?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        HeaderName::from_static("clear-site-data"),
        HeaderValue::from_static("\"cache\", \"storage\""),
    );
    Ok((jar.remove(expired_session_cookie(&state)), response))
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<ChangePasswordRequest>,
) -> Result<(CookieJar, Json<serde_json::Value>), ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    if body.current_password.len() > 4096 || body.new_password.len() > 4096 {
        return Err(ApiError::BadRequest("password is too long".to_owned()));
    }

    let changed = state
        .auth
        .change_password(body.current_password, body.new_password)
        .await
        .map_err(|error| match error {
            error @ AuthError::ShortPassword => ApiError::BadRequest(error.to_string()),
            error @ AuthError::ExternallyManaged => ApiError::Conflict(error.to_string()),
            _ => ApiError::Internal,
        })?;
    if !changed {
        return Err(ApiError::InvalidLogin);
    }

    Ok((
        jar.add(session_cookie(&state)),
        Json(serde_json::json!({ "ok": true })),
    ))
}

async fn config(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(query): Query<ConfigQuery>,
) -> Result<Json<ClientConfig>, ApiError> {
    require_auth(&jar, &state)?;
    let workspace_config =
        tokio::try_join!(state.workspace.fili_config(), state.workspace.broker_info());
    let (fili, broker) = workspace_config?;
    let agent_integrations = if query.agent_integrations.as_deref() == Some("lazy") {
        AgentIntegrationsConfig {
            providers: Vec::new(),
            fallbacks_enabled: true,
        }
    } else {
        state.agent_integrations.status().await
    };
    Ok(Json(ClientConfig {
        scrollback_lines: state.scrollback_lines,
        max_panes: state.max_panes,
        cached_terminals: state.cached_terminals,
        secure: state.secure,
        hostname: state.hostname.clone(),
        password_managed_externally: state.auth.password_is_externally_managed(),
        virtual_audio_available: cfg!(unix) && broker.is_some(),
        fili,
        agent_integrations,
        artifact_skill: state.artifact_skill.status(),
        pushover: state.pushover.client_config(),
        status_modules: state.status_modules.settings(),
        build: build::info(),
        broker,
        updates: state.updates.config(),
    }))
}

async fn status_modules(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<StatusPayload>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.status_modules.snapshot().await))
}

async fn agent_integrations(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<AgentIntegrationsConfig>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.agent_integrations.status().await))
}

async fn artifact_skill(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<ArtifactSkillConfig>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.artifact_skill.status()))
}

async fn update_artifact_skill(
    State(state): State<AppState>,
    Path(provider): Path<AgentIntegrationProvider>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateArtifactSkillRequest>,
) -> Result<Json<ArtifactSkillConfig>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .artifact_skill
        .apply(provider, body.action)
        .map(Json)
        .map_err(ApiError::Conflict)
}

async fn update_agent_integration(
    State(state): State<AppState>,
    Path(provider): Path<AgentIntegrationProvider>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateAgentIntegrationRequest>,
) -> Result<Json<AgentIntegrationsConfig>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .agent_integrations
        .apply(provider, body.action)
        .await
        .map(Json)
        .map_err(ApiError::BadGateway)
}

async fn update_status(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<UpdateStatus>, ApiError> {
    require_auth(&jar, &state)?;
    state.updates.check().await.map(Json).map_err(Into::into)
}

async fn update_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateChannelRequest>,
) -> Result<Json<UpdateConfig>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .updates
        .set_channel(&body.channel)
        .map(Json)
        .map_err(Into::into)
}

async fn install_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<InstallUpdateRequest>,
) -> Result<Json<crate::update::ReleaseInfo>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let release = state.updates.install(&body.commit).await?;
    let control = state.server_control.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(750)).await;
        control.restart();
    });
    Ok(Json(release))
}

fn validate_broker_restart(
    broker: &SessionBrokerInfo,
    close_terminals: bool,
) -> Result<(), ApiError> {
    if !broker.restart_required {
        return Err(ApiError::Conflict(
            "the session broker is already running the current build".to_owned(),
        ));
    }
    if broker.sessions > 0 && !close_terminals {
        return Err(ApiError::Conflict(format!(
            "restarting the session broker will close {} open terminal{}; confirmation is required",
            broker.sessions,
            if broker.sessions == 1 { "" } else { "s" },
        )));
    }
    Ok(())
}

async fn restart_broker(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<RestartBrokerRequest>,
) -> Result<Json<SessionBrokerInfo>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let broker = state.workspace.broker_info().await?.ok_or_else(|| {
        ApiError::BadRequest("this term-server instance does not use a session broker".to_owned())
    })?;
    validate_broker_restart(&broker, body.close_terminals)?;
    let control = state.server_control.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(750)).await;
        control.restart_broker();
    });
    Ok(Json(broker))
}

#[cfg(feature = "e2e")]
async fn e2e_server_restart(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state.server_control.restart();
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[cfg(feature = "e2e")]
async fn e2e_auth_expire(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state.auth.expire_sessions();
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn update_fili_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateFiliSettings>,
) -> Result<Json<FiliClientConfig>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .workspace
        .update_fili(body)
        .await
        .map(Json)
        .map_err(Into::into)
}

async fn fili_stream_config(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(query): Query<FiliStreamQuery>,
) -> Result<Json<FiliStream>, ApiError> {
    require_auth(&jar, &state)?;
    state
        .workspace
        .fili_stream(query.after)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[derive(Deserialize)]
struct FiliStreamQuery {
    #[serde(default)]
    after: u64,
}

async fn status_modules_config(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<StatusSettings>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.status_modules.settings()))
}

async fn update_status_modules_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateStatusSettings>,
) -> Result<Json<StatusSettings>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let settings = state
        .status_modules
        .update_settings(body)
        .map_err(|error| {
            tracing::error!(%error, "unable to persist status module settings");
            ApiError::Internal
        })?;
    Ok(Json(settings))
}

async fn pushover_config(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<PushoverConfig>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.pushover.client_config()))
}

async fn update_pushover_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdatePushoverConfig>,
) -> Result<Json<PushoverConfig>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let config = state.pushover.update(body).map_err(|error| {
        tracing::error!(%error, "unable to persist pushover config");
        ApiError::Internal
    })?;
    Ok(Json(config))
}

async fn pushover_send(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<PushoverNotification>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .pushover
        .send(body)
        .await
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn list_terminals(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<Vec<ClientTerminalInfo>>, ApiError> {
    require_auth(&jar, &state)?;
    let terminals = state.workspace.list().await?;
    #[cfg(unix)]
    state.terminal_control.retain(&terminals);
    Ok(Json(
        terminals
            .into_iter()
            .map(|terminal| ClientTerminalInfo::new(terminal, &state))
            .collect(),
    ))
}

async fn create_terminal(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<CreateTerminal>,
) -> Result<(StatusCode, Json<ClientTerminalInfo>), ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let terminal = state.workspace.create(body).await?;
    Ok((
        StatusCode::CREATED,
        Json(ClientTerminalInfo::new(terminal, &state)),
    ))
}

#[cfg(unix)]
async fn terminal_control_detail(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    jar: CookieJar,
) -> Result<Json<TerminalControlDetail>, ApiError> {
    require_auth(&jar, &state)?;
    require_terminal(&state, id).await?;
    Ok(Json(state.terminal_control.detail(id)))
}

#[cfg(unix)]
async fn update_terminal_control(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateTerminalControl>,
) -> Result<Json<TerminalControlSummary>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    require_terminal(&state, id).await?;
    Ok(Json(state.terminal_control.update(id, body)?))
}

#[cfg(unix)]
async fn terminal_control_defaults(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<TerminalControlDefaults>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.terminal_control.defaults()))
}

#[cfg(unix)]
async fn update_terminal_control_defaults(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<TerminalControlDefaults>,
) -> Result<Json<TerminalControlDefaults>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    Ok(Json(state.terminal_control.set_defaults(body)?))
}

#[cfg(unix)]
async fn require_terminal(state: &AppState, id: Uuid) -> Result<(), ApiError> {
    if state
        .workspace
        .list()
        .await?
        .iter()
        .any(|terminal| terminal.id == id)
    {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

#[cfg(unix)]
async fn browser_tab_heartbeat(
    State(state): State<AppState>,
    Path(view_id): Path<Uuid>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(snapshot): Json<BrowserTabSnapshot>,
) -> Result<Json<BrowserTabHeartbeat>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .terminal_control
        .browser_heartbeat(view_id, snapshot)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[cfg(unix)]
async fn acknowledge_browser_tab_command(
    State(state): State<AppState>,
    Path((view_id, command_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(ack): Json<BrowserTabCommandAck>,
) -> Result<StatusCode, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state
        .terminal_control
        .acknowledge_browser_command(view_id, command_id, ack)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn rename_terminal(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<RenameTerminal>,
) -> Result<Json<ClientTerminalInfo>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let terminal = state.workspace.rename(id, body).await?;
    Ok(Json(ClientTerminalInfo::new(terminal, &state)))
}

async fn update_terminal_activity_view(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<UpdateActivityView>,
) -> Result<Json<ActivityView>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    if body.agent_completed_at.is_none()
        && body.command_completed_at.is_none()
        && body.program_completed_at.is_none()
    {
        return Err(ApiError::BadRequest(
            "at least one activity watermark is required".to_owned(),
        ));
    }
    let terminal = state
        .workspace
        .list()
        .await?
        .into_iter()
        .find(|terminal| terminal.id == id)
        .ok_or(ApiError::NotFound)?;
    let update = validated_activity_view(&terminal, &body)?;

    state
        .activity_views
        .update(id, update)
        .map(Json)
        .map_err(|error| {
            tracing::error!(
                %error,
                terminal_id = %id,
                "unable to persist terminal activity view"
            );
            ApiError::Internal
        })
}

async fn remove_terminal(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<StatusCode, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    state.workspace.remove(id).await?;
    #[cfg(unix)]
    if let Err(error) = state.terminal_control.forget(id) {
        tracing::warn!(%error, terminal_id = %id, "unable to forget terminal control settings");
    }
    if let Err(error) = state.activity_views.remove(id) {
        tracing::warn!(
            %error,
            terminal_id = %id,
            "unable to remove terminal activity view"
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn terminal_processes(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    jar: CookieJar,
) -> Result<Json<crate::terminal::ProcessInspectorSnapshot>, ApiError> {
    require_auth(&jar, &state)?;
    state
        .workspace
        .process_inspector(id)
        .await
        .map(Json)
        .map_err(Into::into)
}

async fn terminal_access(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    jar: CookieJar,
) -> Result<Json<AccessSnapshot>, ApiError> {
    require_auth(&jar, &state)?;
    state
        .workspace
        .access_snapshot(id)
        .await
        .map(Json)
        .map_err(Into::into)
}

async fn add_terminal_secret(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(request): Json<AddSecretGrant>,
) -> Result<(StatusCode, Json<SecretGrantView>), ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state
        .workspace
        .add_secret(id, request)
        .await
        .map(|grant| (StatusCode::CREATED, Json(grant)))
        .map_err(Into::into)
}

async fn revoke_terminal_secret(
    State(state): State<AppState>,
    Path((id, grant_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<StatusCode, ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state.workspace.revoke_secret(id, grant_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn approve_terminal_secret(
    State(state): State<AppState>,
    Path((id, request_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(request): Json<SecretApproval>,
) -> Result<Json<SecretGrantView>, ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state
        .workspace
        .approve_secret(id, request_id, request)
        .await
        .map(Json)
        .map_err(Into::into)
}

async fn approve_terminal_sudo(
    State(state): State<AppState>,
    Path((id, request_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(request): Json<SudoApproval>,
) -> Result<StatusCode, ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state
        .workspace
        .approve_sudo(id, request_id, request)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reject_terminal_access(
    State(state): State<AppState>,
    Path((id, request_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(request): Json<AccessDecision>,
) -> Result<StatusCode, ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state
        .workspace
        .reject_access(id, request_id, request)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Hands a shared secret value to the signed-in user exactly once. It sits
/// behind the same origin, session, and HTTPS checks as secret approval
/// because it is the only route that ever returns a secret value; the API
/// layer's `no-store` cache policy keeps it out of browser caches.
async fn reveal_terminal_share(
    State(state): State<AppState>,
    Path((id, share_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<Json<crate::access::SecretShareReveal>, ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state
        .workspace
        .reveal_share(id, share_id)
        .await
        .map(Json)
        .map_err(Into::into)
}

async fn dismiss_terminal_share(
    State(state): State<AppState>,
    Path((id, share_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<StatusCode, ApiError> {
    require_sensitive_access(&headers, &uri, &jar, &state)?;
    state.workspace.dismiss_share(id, share_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Reports what screen detection saw for a terminal and which rule decided its
/// agent status, for diagnosing an agent stuck in the wrong state.
async fn terminal_agent_explain(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    jar: CookieJar,
) -> Result<Json<crate::terminal::AgentDetectionExplain>, ApiError> {
    require_auth(&jar, &state)?;
    state
        .workspace
        .agent_explain(id)
        .await
        .map(Json)
        .map_err(Into::into)
}

async fn terminate_terminal_process(
    State(state): State<AppState>,
    Path((id, process_id)): Path<(Uuid, String)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<StatusCode, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    match state.workspace.terminate_process(id, &process_id).await {
        Ok(()) => {}
        Err(error) if error.status() == Some(StatusCode::NOT_FOUND) => {
            return Err(ApiError::ProcessNotFound);
        }
        Err(error) => return Err(error.into()),
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_artifacts(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<Vec<artifacts::ArtifactEntry>>, ApiError> {
    require_auth(&jar, &state)?;
    let session_ids = state
        .workspace
        .list()
        .await?
        .into_iter()
        .map(|terminal| terminal.id)
        .collect::<Vec<_>>();
    let entries = tokio::task::spawn_blocking(move || artifacts::list_for_sessions(&session_ids))
        .await
        .map_err(|error| {
            tracing::error!(%error, "artifact listing task failed");
            ApiError::Internal
        })?;
    Ok(Json(entries))
}

async fn artifact_panel(
    State(state): State<AppState>,
    Path(ids): Path<(Uuid, Uuid)>,
    jar: CookieJar,
) -> Result<Json<PanelDocument>, ApiError> {
    require_auth(&jar, &state)?;
    panel_request(&state, ids, None).await
}

async fn submit_artifact_panel(
    State(state): State<AppState>,
    Path(ids): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(reply): Json<PanelReply>,
) -> Result<Json<PanelDocument>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    panel_request(&state, ids, Some(reply)).await
}

async fn panel_request(
    state: &AppState,
    (session, artifact): (Uuid, Uuid),
    reply: Option<PanelReply>,
) -> Result<Json<PanelDocument>, ApiError> {
    if !state
        .workspace
        .list()
        .await?
        .iter()
        .any(|terminal| terminal.id == session)
    {
        return Err(ApiError::NotFound);
    }
    tokio::task::spawn_blocking(move || panels::load(session, artifact, reply))
        .await
        .map_err(|_| ApiError::Internal)?
        .map(Json)
        .map_err(|error| match error {
            PanelError::Missing => ApiError::FileNotFound,
            PanelError::Invalid(_) => ApiError::BadRequest(error.to_string()),
            PanelError::Changed | PanelError::Submitted => ApiError::Conflict(error.to_string()),
            PanelError::Write(reason) => {
                tracing::warn!(%reason, %session, %artifact, "could not save panel response");
                ApiError::Internal
            }
        })
}

async fn remove_artifact(
    State(state): State<AppState>,
    Path((session_id, artifact_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
) -> Result<StatusCode, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    tokio::task::spawn_blocking(move || artifacts::remove(session_id, artifact_id))
        .await
        .map_err(|error| {
            tracing::error!(%error, %session_id, %artifact_id, "artifact deletion task failed");
            ApiError::Internal
        })?
        .map_err(|error| {
            tracing::error!(%error, %session_id, %artifact_id, "artifact deletion failed");
            ApiError::Internal
        })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn file_metadata(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    jar: CookieJar,
) -> Result<Json<files::FileEntry>, ApiError> {
    require_auth(&jar, &state)?;
    let metadata =
        tokio::task::spawn_blocking(move || files::metadata(&query.path, query.cwd.as_deref()))
            .await
            .map_err(|error| {
                tracing::error!(%error, "file metadata task failed");
                ApiError::Internal
            })??;
    Ok(Json(metadata))
}

/// Which of several paths exist, in one round trip. A path that does not
/// resolve is a `null` entry rather than an error, so asking about a guess does
/// not fail the request or log a 404 in the browser.
async fn probe_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<ProbeFilesRequest>,
) -> Result<Json<ProbeFilesResponse>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    if body.paths.len() > MAX_PROBE_PATHS {
        return Err(ApiError::BadRequest(format!(
            "probe at most {MAX_PROBE_PATHS} paths at a time"
        )));
    }
    let entries = tokio::task::spawn_blocking(move || {
        body.paths
            .iter()
            .map(|path| files::metadata(path, body.cwd.as_deref()).ok())
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "file probe task failed");
        ApiError::Internal
    })?;
    Ok(Json(ProbeFilesResponse { entries }))
}

async fn list_files(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    jar: CookieJar,
) -> Result<Json<files::DirectoryListing>, ApiError> {
    require_auth(&jar, &state)?;
    let listing = tokio::task::spawn_blocking(move || {
        files::list_directory(&query.path, query.cwd.as_deref())
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "directory listing task failed");
        ApiError::Internal
    })??;
    Ok(Json(listing))
}

/// Flips a search's cancellation flag when the request future is dropped. The
/// blocking task the walk runs in is not cancelled with the future, so without
/// this a client that types another character (or closes the tab) leaves a full
/// tree walk running.
struct CancelOnDrop(files::SearchCancel);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

async fn search_files(
    State(state): State<AppState>,
    Query(query): Query<FileSearchQuery>,
    jar: CookieJar,
) -> Result<Json<files::FileSearchResults>, ApiError> {
    require_auth(&jar, &state)?;
    let cancel = files::SearchCancel::new();
    let _guard = CancelOnDrop(cancel.clone());
    let results = tokio::task::spawn_blocking(move || {
        files::search_cancellable(
            &query.root,
            query.cwd.as_deref(),
            &query.query,
            query.limit,
            &cancel,
        )
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "file search task failed");
        ApiError::Internal
    })??;
    Ok(Json(results))
}

async fn read_file(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    jar: CookieJar,
) -> Result<Json<files::FileDocument>, ApiError> {
    require_auth(&jar, &state)?;
    let document = tokio::task::spawn_blocking(move || {
        files::read_document(&query.path, query.cwd.as_deref())
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "file read task failed");
        ApiError::Internal
    })??;
    Ok(Json(document))
}

async fn preview_file(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    jar: CookieJar,
    request: Request,
) -> Result<Response, ApiError> {
    require_auth(&jar, &state)?;
    stream_file(query, request, false).await
}

async fn download_file(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    jar: CookieJar,
    request: Request,
) -> Result<Response, ApiError> {
    require_auth(&jar, &state)?;
    stream_file(query, request, true).await
}

async fn stream_file(
    query: FilePathQuery,
    request: Request,
    download: bool,
) -> Result<Response, ApiError> {
    let asset = tokio::task::spawn_blocking(move || {
        if download {
            files::file_asset(&query.path, query.cwd.as_deref())
        } else {
            files::preview_asset(&query.path, query.cwd.as_deref())
        }
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "file stream task failed");
        ApiError::Internal
    })??;

    let mut response = ServeFile::new(&asset.path)
        .try_call(request)
        .await
        .map_err(|error| {
            tracing::error!(%error, path = %asset.path.display(), "file stream failed");
            ApiError::Internal
        })?
        .map(Body::new);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&asset.mime).map_err(|_| ApiError::Internal)?,
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        content_disposition(if download { "attachment" } else { "inline" }, &asset.name)?,
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    if !download && asset.mime == "application/pdf" {
        // The in-app preview iframes this response, so it keeps the framing
        // policy the viewer needs and nothing more.
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("frame-ancestors 'self'"),
        );
    } else {
        // Everything else is user-controlled file content served from the app
        // origin. Opened top-level (an SVG via "open image in new tab", say) it
        // would otherwise run script with the session cookie against the
        // terminal API, so it is forced into an opaque origin with no script.
        // Subresource loads such as `<img>` ignore this header, so the in-app
        // image preview is unaffected.
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox"),
        );
    }
    Ok(response)
}

fn content_disposition(kind: &str, name: &str) -> Result<HeaderValue, ApiError> {
    let fallback = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let fallback = if fallback.is_empty() {
        "download"
    } else {
        &fallback
    };
    HeaderValue::from_str(&format!(
        "{kind}; filename=\"{fallback}\"; filename*=UTF-8''{}",
        utf8_percent_encode(name, NON_ALPHANUMERIC)
    ))
    .map_err(|_| ApiError::Internal)
}

async fn markdown_review(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    jar: CookieJar,
) -> Result<Json<files::MarkdownReview>, ApiError> {
    require_auth(&jar, &state)?;
    let review = tokio::task::spawn_blocking(move || {
        files::markdown_review(
            &state.review_directory,
            &query.path,
            query.cwd.as_deref(),
            None,
        )
    })
    .await
    .map_err(|_| ApiError::Internal)??;
    Ok(Json(review))
}

async fn add_markdown_comment(
    State(state): State<AppState>,
    Query(query): Query<FilePathQuery>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(comment): Json<files::MarkdownComment>,
) -> Result<Json<files::MarkdownReview>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let review = tokio::task::spawn_blocking(move || {
        files::markdown_review(
            &state.review_directory,
            &query.path,
            query.cwd.as_deref(),
            Some(comment),
        )
    })
    .await
    .map_err(|_| ApiError::Internal)??;
    Ok(Json(review))
}

async fn save_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<SaveFileRequest>,
) -> Result<Json<files::FileDocument>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let document = tokio::task::spawn_blocking(move || {
        files::save_document(&body.path, body.cwd.as_deref(), body.content, &body.version)
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "file save task failed");
        ApiError::Internal
    })??;
    Ok(Json(document))
}

async fn upload_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Query(query): Query<FilePathQuery>,
    mut multipart: Multipart,
) -> Result<Json<Vec<files::UploadedFile>>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let directory = tokio::task::spawn_blocking(move || {
        files::resolve_upload_directory(&query.path, query.cwd.as_deref())
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "upload directory task failed");
        ApiError::Internal
    })??;

    let mut uploaded = Vec::new();
    while let Some(mut field) = multipart.next_field().await.map_err(|error| {
        tracing::warn!(%error, "multipart field read failed");
        ApiError::BadRequest("could not read the upload part".to_owned())
    })? {
        // Ignore non-file fields (e.g. a stray text part) but keep streaming.
        let Some(name) = field.file_name().map(str::to_owned) else {
            // Drain a non-file field so multipart parsing can advance.
            while let Ok(Some(_)) = field.chunk().await {}
            continue;
        };
        let directory = directory.clone();
        let mut pending =
            tokio::task::spawn_blocking(move || files::PendingUpload::start(&directory, &name))
                .await
                .map_err(|error| {
                    tracing::error!(%error, "upload start task failed");
                    ApiError::Internal
                })??;
        loop {
            let chunk = field.chunk().await.map_err(|error| {
                tracing::warn!(%error, "upload chunk read failed");
                ApiError::BadRequest("could not read the upload data".to_owned())
            })?;
            let Some(chunk) = chunk else { break };
            pending = tokio::task::spawn_blocking(move || {
                pending.write(&chunk)?;
                Ok::<_, FileError>(pending)
            })
            .await
            .map_err(|error| {
                tracing::error!(%error, "upload write task failed");
                ApiError::Internal
            })??;
        }
        let entry = tokio::task::spawn_blocking(move || pending.finish())
            .await
            .map_err(|error| {
                tracing::error!(%error, "upload finalize task failed");
                ApiError::Internal
            })??;
        uploaded.push(entry);
    }
    Ok(Json(uploaded))
}

async fn terminal_socket(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<TerminalSocketQuery>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    require_terminal_stream_protocol(query.stream_protocol())?;
    let observer = query.observer();
    let initial_size = if observer { None } else { query.viewport() };
    let resume = query.resume();
    let terminal = state
        .workspace
        .connect_terminal(id, initial_size, resume, observer)
        .await?;
    Ok(websocket
        .max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .write_buffer_size(128 * 1024)
        .max_write_buffer_size(4 * 1024 * 1024)
        .on_upgrade(move |socket| async move {
            match terminal {
                SessionConnection::Local(terminal) => {
                    serve_terminal_socket(
                        socket,
                        terminal,
                        initial_size,
                        resume,
                        observer,
                        Some(&state.debug_recording),
                    )
                    .await;
                }
                #[cfg(unix)]
                SessionConnection::Broker(broker) => {
                    proxy_terminal_socket(socket, id, *broker, &state.debug_recording).await;
                }
            }
        }))
}

async fn audio_socket(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    #[cfg(unix)]
    {
        let broker = state.workspace.connect_audio().await?;
        Ok(websocket
            .max_message_size(4 * 1024)
            .max_frame_size(4 * 1024)
            .write_buffer_size(64 * 1024)
            .max_write_buffer_size(512 * 1024)
            .on_upgrade(move |socket| proxy_audio_socket(socket, broker)))
    }
    #[cfg(not(unix))]
    {
        let _ = websocket;
        Err(ApiError::BadRequest(
            "virtual audio is only available on Unix hosts".to_owned(),
        ))
    }
}

fn require_terminal_stream_protocol(protocol: Option<u8>) -> Result<(), ApiError> {
    if protocol == Some(TERMINAL_STREAM_PROTOCOL) {
        return Ok(());
    }
    Err(ApiError::UpgradeRequired(
        "terminal client is out of date; reload the page".to_owned(),
    ))
}

#[cfg(unix)]
async fn proxy_terminal_socket(
    socket: WebSocket,
    terminal_id: Uuid,
    broker: BrokerWebSocket,
    recorder: &DebugRecordingManager,
) {
    use axum::extract::ws::Utf8Bytes;
    use bytes::Bytes;
    use tokio_tungstenite::tungstenite::{Message as BrokerMessage, Utf8Bytes as BrokerUtf8Bytes};

    recorder.connect(&terminal_id);
    let (mut browser_sender, mut browser_receiver) = socket.split();
    let (mut broker_sender, mut broker_receiver) = broker.split();
    let mut checkpoint_recording = BrowserCheckpointRecording::default();
    loop {
        tokio::select! {
            message = broker_receiver.next() => {
                let Some(Ok(message)) = message else { break; };
                let outgoing = match message {
                    BrokerMessage::Text(text) => {
                        record_broker_control(recorder, &terminal_id, &text);
                        // Both stacks back their payloads with `bytes::Bytes`,
                        // so the frame moves across without a copy. The UTF-8
                        // re-validation cannot fail for text that already
                        // parsed as a text frame.
                        let Ok(text) = Utf8Bytes::try_from(Bytes::from(text)) else { break; };
                        Message::Text(text)
                    }
                    BrokerMessage::Binary(bytes) => {
                        record_broker_frame(recorder, &terminal_id, &bytes);
                        Message::Binary(bytes)
                    }
                    BrokerMessage::Close(_) => Message::Close(None),
                    BrokerMessage::Ping(payload) => {
                        if proxy_send(&mut broker_sender, BrokerMessage::Pong(payload)).await.is_err() { break; }
                        continue;
                    }
                    BrokerMessage::Pong(_) | BrokerMessage::Frame(_) => continue,
                };
                if proxy_send(&mut browser_sender, outgoing).await.is_err() { break; }
            }
            message = browser_receiver.next() => {
                let Some(Ok(message)) = message else { break; };
                let outgoing = match message {
                    Message::Text(text) => {
                        record_browser_message(recorder, &terminal_id, &text, &mut checkpoint_recording);
                        let Ok(text) = BrokerUtf8Bytes::try_from(Bytes::from(text)) else { break; };
                        BrokerMessage::Text(text)
                    }
                    Message::Binary(bytes) => {
                        record_browser_binary(recorder, &terminal_id, &bytes, &mut checkpoint_recording);
                        BrokerMessage::Binary(bytes)
                    }
                    Message::Close(_) => BrokerMessage::Close(None),
                    Message::Ping(payload) => {
                        if proxy_send(&mut browser_sender, Message::Pong(payload)).await.is_err() { break; }
                        continue;
                    }
                    Message::Pong(_) => continue,
                };
                if proxy_send(&mut broker_sender, outgoing).await.is_err() { break; }
            }
        }
    }
    recorder.disconnect(&terminal_id, "socket closed");
}

#[cfg(unix)]
async fn proxy_audio_socket(socket: WebSocket, broker: BrokerWebSocket) {
    use tokio_tungstenite::tungstenite::Message as BrokerMessage;

    let (mut browser_sender, mut browser_receiver) = socket.split();
    let (mut broker_sender, mut broker_receiver) = broker.split();
    loop {
        tokio::select! {
            message = broker_receiver.next() => {
                let Some(Ok(message)) = message else { break; };
                let outgoing = match message {
                    BrokerMessage::Text(text) => Message::Text(text.to_string().into()),
                    // Both stacks back binary payloads with `bytes::Bytes`, so the
                    // audio frame moves across without a copy.
                    BrokerMessage::Binary(bytes) => Message::Binary(bytes),
                    BrokerMessage::Close(_) => Message::Close(None),
                    BrokerMessage::Ping(payload) => {
                        if proxy_send(&mut broker_sender, BrokerMessage::Pong(payload)).await.is_err() { break; }
                        continue;
                    }
                    BrokerMessage::Pong(_) | BrokerMessage::Frame(_) => continue,
                };
                if proxy_send(&mut browser_sender, outgoing).await.is_err() { break; }
            }
            message = browser_receiver.next() => {
                let Some(Ok(message)) = message else { break; };
                let outgoing = match message {
                    Message::Text(text) => BrokerMessage::Text(text.to_string().into()),
                    Message::Binary(bytes) => BrokerMessage::Binary(bytes),
                    Message::Close(_) => BrokerMessage::Close(None),
                    Message::Ping(payload) => {
                        if proxy_send(&mut browser_sender, Message::Pong(payload)).await.is_err() { break; }
                        continue;
                    }
                    Message::Pong(_) => continue,
                };
                if proxy_send(&mut broker_sender, outgoing).await.is_err() { break; }
            }
        }
    }
}

#[cfg(unix)]
fn record_broker_control(recorder: &DebugRecordingManager, terminal_id: &Uuid, text: &str) {
    if !recorder.is_active() {
        return;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
        recorder.control(terminal_id, value);
    }
}

/// The browser message that announces an incoming binary checkpoint upload.
#[cfg(unix)]
const CHECKPOINT_BINARY_MESSAGE_TYPE: &str = "checkpointBinary";

/// Tracks an announced binary checkpoint upload so the proxy can record its
/// chunk frames as checkpoint content instead of terminal input.
#[cfg(unix)]
#[derive(Default)]
struct BrowserCheckpointRecording {
    sequence: u64,
    epoch: u64,
    offset: usize,
    remaining: usize,
}

#[cfg(unix)]
fn record_browser_message(
    recorder: &DebugRecordingManager,
    terminal_id: &Uuid,
    text: &str,
    checkpoint: &mut BrowserCheckpointRecording,
) {
    // Checkpoint announcements are still tracked while recording is off, so a
    // recording started mid-upload classifies the chunks that follow instead
    // of logging them as terminal input. The substring test keeps the far more
    // frequent acks and resizes off the JSON parser.
    let active = recorder.is_active();
    if !active && !text.contains(CHECKPOINT_BINARY_MESSAGE_TYPE) {
        return;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    if value.get("type").and_then(serde_json::Value::as_str) == Some(CHECKPOINT_BINARY_MESSAGE_TYPE)
    {
        checkpoint.sequence = value
            .get("sequence")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        checkpoint.epoch = value
            .get("epoch")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        checkpoint.offset = 0;
        checkpoint.remaining = value
            .get("size")
            .and_then(serde_json::Value::as_u64)
            .and_then(|size| usize::try_from(size).ok())
            .unwrap_or(0);
    }
    if !active {
        return;
    }
    recorder.control(
        terminal_id,
        serde_json::json!({
            "type": "client",
            "message": value,
        }),
    );
}

/// Binary checkpoint chunks travel on the same frame type as raw terminal
/// input; the announcement tracked above is what tells them apart, exactly as
/// it does for the broker's assembly.
#[cfg(unix)]
fn record_browser_binary(
    recorder: &DebugRecordingManager,
    terminal_id: &Uuid,
    bytes: &[u8],
    checkpoint: &mut BrowserCheckpointRecording,
) {
    if checkpoint.remaining > 0 && bytes.len() > 9 && bytes[0] == 2 {
        let sequence = u64::from_be_bytes(bytes[1..9].try_into().expect("frame sequence"));
        if sequence == checkpoint.sequence {
            let payload = &bytes[9..];
            let consumed = payload.len().min(checkpoint.remaining);
            // The chunk accounting runs either way; only the (expensive)
            // base64 capture is gated on an active recording.
            if recorder.is_active() {
                recorder.control(
                    terminal_id,
                    serde_json::json!({
                        "type": "client",
                        "message": {
                            "type": "checkpointBinaryChunk",
                            "sequence": checkpoint.sequence,
                            "epoch": checkpoint.epoch,
                            "offset": checkpoint.offset,
                            "data": base64::engine::general_purpose::STANDARD.encode(payload),
                            "final": consumed == checkpoint.remaining,
                        },
                    }),
                );
            }
            checkpoint.offset += consumed;
            checkpoint.remaining -= consumed;
            return;
        }
    }
    recorder.input(terminal_id, bytes);
}

#[cfg(unix)]
fn record_broker_frame(recorder: &DebugRecordingManager, terminal_id: &Uuid, bytes: &[u8]) {
    // Terminal frames carry a 1-byte kind followed by an 8-byte big-endian
    // sequence and then the payload.
    if !recorder.is_active() || bytes.len() < 9 {
        return;
    }
    let kind = bytes[0];
    let sequence = u64::from_be_bytes(bytes[1..9].try_into().expect("frame sequence"));
    let payload = &bytes[9..];
    match kind {
        0 => recorder.snapshot(terminal_id, sequence, payload),
        1 => recorder.output(terminal_id, sequence, payload),
        _ => {}
    }
}

#[cfg(all(test, unix))]
mod proxy_recording_tests {
    use super::*;
    use crate::debug_recording::DebugRecordEvent;

    fn checkpoint_frame(sequence: u64, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![2u8];
        frame.extend_from_slice(&sequence.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    #[test]
    fn broker_frames_are_not_captured_while_recording_is_off() {
        let recorder = DebugRecordingManager::new();
        let id = Uuid::new_v4();
        let mut frame = vec![1u8];
        frame.extend_from_slice(&7u64.to_be_bytes());
        frame.extend_from_slice(&vec![b'x'; 64 * 1024]);
        record_broker_frame(&recorder, &id, &frame);
        record_broker_control(&recorder, &id, r#"{"type":"ready"}"#);
        assert_eq!(recorder.status().events, 0);

        recorder.start();
        record_broker_frame(&recorder, &id, &frame);
        record_broker_control(&recorder, &id, r#"{"type":"ready"}"#);
        assert_eq!(recorder.status().events, 2);
    }

    #[test]
    fn browser_messages_are_not_captured_while_recording_is_off() {
        let recorder = DebugRecordingManager::new();
        let id = Uuid::new_v4();
        let mut checkpoint = BrowserCheckpointRecording::default();
        record_browser_message(
            &recorder,
            &id,
            r#"{"type":"ack","sequence":4}"#,
            &mut checkpoint,
        );
        record_browser_binary(&recorder, &id, b"ls -la\n", &mut checkpoint);
        assert_eq!(recorder.status().events, 0);

        recorder.start();
        record_browser_message(
            &recorder,
            &id,
            r#"{"type":"ack","sequence":4}"#,
            &mut checkpoint,
        );
        record_browser_binary(&recorder, &id, b"ls -la\n", &mut checkpoint);
        assert_eq!(recorder.status().events, 2);
    }

    /// A checkpoint upload announced while recording was off must still be
    /// tracked, so a recording started mid-upload logs the remaining chunks as
    /// checkpoint content rather than terminal input.
    #[test]
    fn checkpoint_uploads_stay_tracked_across_a_mid_upload_start() {
        let recorder = DebugRecordingManager::new();
        let id = Uuid::new_v4();
        let mut checkpoint = BrowserCheckpointRecording::default();
        record_browser_message(
            &recorder,
            &id,
            r#"{"type":"checkpointBinary","sequence":9,"epoch":2,"size":8}"#,
            &mut checkpoint,
        );
        assert_eq!(recorder.status().events, 0);
        assert_eq!(checkpoint.remaining, 8);

        record_browser_binary(
            &recorder,
            &id,
            &checkpoint_frame(9, b"abcd"),
            &mut checkpoint,
        );
        assert_eq!(checkpoint.offset, 4);
        assert_eq!(checkpoint.remaining, 4);

        recorder.start();
        record_browser_binary(
            &recorder,
            &id,
            &checkpoint_frame(9, b"efgh"),
            &mut checkpoint,
        );
        let export = recorder.export().expect("recording buffer");
        assert_eq!(export.events.len(), 1);
        let DebugRecordEvent::Control { message } = &export.events[0].event else {
            panic!("expected a control event");
        };
        assert_eq!(message["message"]["type"], "checkpointBinaryChunk");
        assert_eq!(message["message"]["offset"], 4);
        assert_eq!(message["message"]["final"], true);
    }
}

#[cfg(unix)]
async fn proxy_send<S, M>(sender: &mut S, message: M) -> Result<(), ()>
where
    S: futures_util::Sink<M> + Unpin,
{
    tokio::time::timeout(std::time::Duration::from_secs(10), sender.send(message))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

async fn debug_recording_status(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<DebugRecordingStatus>, ApiError> {
    require_auth(&jar, &state)?;
    Ok(Json(state.debug_recording.status()))
}

async fn debug_recording_control(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    jar: CookieJar,
    Json(body): Json<DebugRecordingControl>,
) -> Result<Json<DebugRecordingStatus>, ApiError> {
    require_origin(&headers, &uri, &state)?;
    require_auth(&jar, &state)?;
    let status = match body.action {
        DebugRecordingAction::Start => state.debug_recording.start(),
        DebugRecordingAction::Stop => state.debug_recording.stop(),
        DebugRecordingAction::Clear => {
            state.debug_recording.clear();
            state.debug_recording.status()
        }
    };
    Ok(Json(status))
}

async fn debug_recording_export(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<DebugRecordingExport>, ApiError> {
    require_auth(&jar, &state)?;
    let export = state.debug_recording.export().ok_or(ApiError::NotFound)?;
    Ok(Json(export))
}

async fn api_not_found() -> ApiError {
    ApiError::NotFound
}

pub fn build_router(state: AppState, client_directory: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/session", get(session))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/site-data", delete(clear_site_data))
        .route("/password", patch(change_password))
        .route("/config", get(config))
        .route("/status-modules", get(status_modules))
        .route(
            "/config/status-modules",
            get(status_modules_config).patch(update_status_modules_config),
        )
        .route("/config/updates", patch(update_channel))
        .route("/config/fili", patch(update_fili_config))
        .route("/fili/stream", get(fili_stream_config))
        .route(
            "/config/pushover",
            get(pushover_config).patch(update_pushover_config),
        )
        .route("/pushover/send", post(pushover_send))
        .route("/config/artifact-skill", get(artifact_skill))
        .route(
            "/config/artifact-skill/{provider}",
            patch(update_artifact_skill),
        )
        .route("/config/agent-integrations", get(agent_integrations))
        .route(
            "/config/agent-integrations/{provider}",
            patch(update_agent_integration),
        )
        .route("/broker/restart", post(restart_broker))
        .route(
            "/debug/recording",
            get(debug_recording_status).post(debug_recording_control),
        )
        .route("/debug/recording/export", get(debug_recording_export))
        .route("/update", get(update_status).post(install_update))
        .route("/terminals", get(list_terminals).post(create_terminal))
        .route(
            "/terminals/{id}",
            patch(rename_terminal).delete(remove_terminal),
        )
        .route(
            "/terminals/{id}/activity-view",
            patch(update_terminal_activity_view),
        )
        .route("/terminals/{id}/processes", get(terminal_processes))
        .route("/terminals/{id}/access", get(terminal_access))
        .route(
            "/terminals/{id}/access/secrets",
            post(add_terminal_secret).layer(DefaultBodyLimit::max(72 * 1024)),
        )
        .route(
            "/terminals/{id}/access/secrets/{grant_id}",
            delete(revoke_terminal_secret),
        )
        .route(
            "/terminals/{id}/access/requests/{request_id}/secret",
            post(approve_terminal_secret).layer(DefaultBodyLimit::max(72 * 1024)),
        )
        .route(
            "/terminals/{id}/access/requests/{request_id}/sudo",
            post(approve_terminal_sudo).layer(DefaultBodyLimit::max(72 * 1024)),
        )
        .route(
            "/terminals/{id}/access/requests/{request_id}/reject",
            post(reject_terminal_access).layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .route(
            "/terminals/{id}/access/shares/{share_id}/reveal",
            post(reveal_terminal_share),
        )
        .route(
            "/terminals/{id}/access/shares/{share_id}/dismiss",
            post(dismiss_terminal_share),
        )
        .route("/terminals/{id}/agent/explain", get(terminal_agent_explain))
        .route(
            "/terminals/{id}/processes/{process_id}",
            delete(terminate_terminal_process),
        )
        .route("/terminals/{id}/socket", any(terminal_socket))
        .route("/audio/socket", any(audio_socket))
        .route("/artifacts", get(list_artifacts))
        .route(
            "/artifacts/{session_id}/{artifact_id}/panel",
            get(artifact_panel)
                .post(submit_artifact_panel)
                .layer(DefaultBodyLimit::max(panels::MAX_RESPONSE)),
        )
        .route(
            "/artifacts/{session_id}/{artifact_id}",
            delete(remove_artifact),
        )
        .route(
            "/files/review",
            get(markdown_review).post(add_markdown_comment),
        )
        .route("/files/meta", get(file_metadata))
        .route("/files/probe", post(probe_files))
        .route("/files/list", get(list_files))
        .route("/files/search", get(search_files))
        .route("/files/content", get(read_file).put(save_file))
        .route("/files/raw", get(preview_file))
        .route("/files/download", get(download_file))
        .route(
            "/files/upload",
            post(upload_files).layer(DefaultBodyLimit::max(files::MAX_UPLOAD_BYTES)),
        )
        .fallback(api_not_found)
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));

    #[cfg(unix)]
    let api = api
        .route(
            "/terminals/{id}/control",
            get(terminal_control_detail).put(update_terminal_control),
        )
        .route(
            "/terminal-control",
            get(terminal_control_defaults).put(update_terminal_control_defaults),
        )
        .route(
            "/browser-tabs/{view_id}",
            axum::routing::put(browser_tab_heartbeat).layer(DefaultBodyLimit::max(128 * 1024)),
        )
        .route(
            "/browser-tabs/{view_id}/commands/{command_id}",
            post(acknowledge_browser_tab_command),
        );

    #[cfg(feature = "e2e")]
    let api = api
        .route("/e2e/server/restart", post(e2e_server_restart))
        .route("/e2e/auth/expire", post(e2e_auth_expire));
    let secure = state.secure;
    let mut router = Router::new()
        .route("/healthz", get(health))
        .route("/manifest.webmanifest", get(web_manifest))
        .nest("/api", api)
        .with_state(state);

    if let Some(directory) = client_directory {
        // Release archives can share timestamps. Never return an old shell on
        // If-Modified-Since, or serve HTML in place of a missing hashed module.
        let fresh = |name: &str| {
            get_service(ServeFile::new(directory.join(name)))
                .layer::<_, std::convert::Infallible>(axum::middleware::map_request(
                    |mut request: Request| async {
                        request.headers_mut().remove(header::IF_MODIFIED_SINCE);
                        request
                    },
                ))
                .layer(SetResponseHeaderLayer::overriding(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-store"),
                ))
        };
        router = router
            .route("/", fresh("index.html"))
            .route("/index.html", fresh("index.html"))
            .route("/sw.js", fresh("sw.js"))
            .route("/startup.js", fresh("startup.js"))
            .nest_service("/assets", ServeDir::new(directory.join("assets")))
            .fallback_service(ServeDir::new(&directory).fallback(fresh("index.html")));
    }

    router = router
        .layer(DefaultBodyLimit::max(files::MAX_REQUEST_BYTES))
        .layer(CatchPanicLayer::new())
        // Audio and video are already compressed, and gzip turns a seekable
        // file into a chunked stream that players cannot range into.
        .layer(
            CompressionLayer::new().compress_when(
                DefaultPredicate::new()
                    .and(NotForContentType::new("audio/"))
                    .and(NotForContentType::new("video/")),
            ),
        )
        .layer(TraceLayer::new_for_http())
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; base-uri 'self'; connect-src 'self' ws: wss:; font-src 'self' data:; img-src 'self' data: blob:; object-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'",
            ),
        ));

    if secure {
        router = router.layer(SetResponseHeaderLayer::if_not_present(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000"),
        ));
    }
    router
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::{
        artifact_skill::ArtifactSkillService, auth::load_auth, fili::FiliService,
        terminal::TerminalManager,
    };

    async fn test_state() -> AppState {
        let directory = tempfile::tempdir().unwrap().keep();
        load_auth(&directory, Some("testing-password".into()), None)
            .await
            .unwrap();
        let auth = load_auth(&directory, None, None).await.unwrap().service;
        let terminals = Arc::new(TerminalManager::new(Some("/bin/sh".into()), 1024 * 1024));
        let fili = Arc::new(FiliService::new(&directory));
        let workspace = WorkspaceBackend::local(terminals, fili);
        #[cfg(unix)]
        let terminal_control = TerminalControlService::new(workspace.clone(), &directory)
            .await
            .unwrap();
        AppState {
            review_directory: directory.join("markdown-reviews"),
            auth,
            workspace,
            #[cfg(unix)]
            terminal_control,
            login_limiter: Arc::new(LoginLimiter::default()),
            allowed_origins: Arc::from([]),
            secure: false,
            secure_cookie: false,
            scrollback_lines: 200_000,
            max_panes: 4,
            cached_terminals: 6,
            hostname: "test-machine".to_string(),
            updates: Arc::new(UpdateService::new(
                None,
                "main".to_owned(),
                "https://example.invalid/releases/download".to_owned(),
                true,
                &directory,
            )),
            agent_integrations: Arc::new(AgentIntegrationService::new(&directory)),
            activity_views: ActivityViewService::in_memory(),
            artifact_skill: Arc::new(ArtifactSkillService::new(None, &directory)),
            server_control: ServerControl::new(Handle::new()),
            debug_recording: Arc::new(DebugRecordingManager::new()),
            pushover: Arc::new(PushoverService::new(&directory)),
            status_modules: Arc::new(StatusService::disabled()),
        }
    }

    async fn authenticated_app() -> (Router, String) {
        authenticated_app_with_state(test_state().await).await
    }

    async fn authenticated_app_with_state(state: AppState) -> (Router, String) {
        let app = build_router(state, None);
        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))))
                    .body(Body::from(r#"{"password":"testing-password"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie = login
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        (app, cookie)
    }

    async fn create_test_terminal(app: &Router, cookie: &str) -> Uuid {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/terminals")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(r#"{"cwd":"/tmp","shell":"/bin/sh"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }

    #[tokio::test]
    async fn protects_terminal_list() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .uri("/api/terminals")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn status_modules_requires_authentication() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .uri("/api/status-modules")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn status_modules_returns_disabled_no_store_payload() {
        let (app, cookie) = authenticated_app().await;
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/status-modules")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["enabled"], false);
        assert_eq!(json["display"]["showOnMobile"], false);
        assert_eq!(json["modules"], serde_json::json!([]));
        assert!(json["generatedAt"].is_number());
    }

    #[tokio::test]
    async fn status_modules_settings_default_on_and_round_trip() {
        let (app, cookie) = authenticated_app().await;

        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config/status-modules")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let get = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config/status-modules")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get.status(), StatusCode::OK);
        let body = to_bytes(get.into_body(), 16 * 1024).await.unwrap();
        let settings: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(settings["enabled"], true);
        assert_eq!(settings["showOnMobile"], false);

        let patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/config/status-modules")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::from(r#"{"enabled":false,"showOnMobile":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch.status(), StatusCode::OK);
        let body = to_bytes(patch.into_body(), 16 * 1024).await.unwrap();
        let settings: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(settings["enabled"], false);
        assert_eq!(settings["showOnMobile"], true);

        let config = app
            .oneshot(
                Request::builder()
                    .uri("/api/config")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(config.status(), StatusCode::OK);
        let body = to_bytes(config.into_body(), 1024 * 1024).await.unwrap();
        let config: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(config["statusModules"]["enabled"], false);
        assert_eq!(config["statusModules"]["showOnMobile"], true);
        assert_eq!(config["virtualAudioAvailable"], false);
    }

    #[test]
    fn terminal_socket_rejects_outdated_stream_clients() {
        for protocol in [None, Some(0), Some(1), Some(2), Some(4)] {
            let error = require_terminal_stream_protocol(protocol).unwrap_err();
            assert_eq!(
                error.to_string(),
                "terminal client is out of date; reload the page"
            );
            assert_eq!(error.into_response().status(), StatusCode::UPGRADE_REQUIRED);
        }
        assert!(require_terminal_stream_protocol(Some(TERMINAL_STREAM_PROTOCOL)).is_ok());
    }

    #[tokio::test]
    async fn terminal_activity_views_require_authentication() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/terminals/{}/activity-view", Uuid::new_v4()))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"agentCompletedAt":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn terminal_activity_views_reject_cross_origin_updates() {
        let (app, cookie) = authenticated_app().await;
        let response = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/terminals/{}/activity-view", Uuid::new_v4()))
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://attacker.example")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(r#"{"agentCompletedAt":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn access_secret_mutations_require_https() {
        let (app, cookie) = authenticated_app().await;
        let terminal = create_test_terminal(&app, &cookie).await;
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/terminals/{terminal}/access/secrets"))
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "http://localhost")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(r#"{"name":"TOKEN","value":"browser-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UPGRADE_REQUIRED);
    }

    #[tokio::test]
    async fn secure_access_mutations_require_origin_and_never_return_secret_values() {
        let mut state = test_state().await;
        state.secure = true;
        let (app, cookie) = authenticated_app_with_state(state).await;
        let terminal = create_test_terminal(&app, &cookie).await;
        let missing_origin = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/terminals/{terminal}/access/secrets"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(r#"{"name":"TOKEN","value":"browser-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_origin.status(), StatusCode::FORBIDDEN);

        let added = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/terminals/{terminal}/access/secrets"))
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://localhost")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(r#"{"name":"TOKEN","value":"browser-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(added.status(), StatusCode::CREATED);
        let added_body = to_bytes(added.into_body(), 64 * 1024).await.unwrap();
        assert!(!String::from_utf8_lossy(&added_body).contains("browser-secret"));

        let snapshot = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/terminals/{terminal}/access"))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(snapshot.status(), StatusCode::OK);
        let snapshot_body = to_bytes(snapshot.into_body(), 64 * 1024).await.unwrap();
        let snapshot_text = String::from_utf8_lossy(&snapshot_body);
        assert!(snapshot_text.contains("TOKEN"));
        assert!(!snapshot_text.contains("browser-secret"));
    }

    fn local_access_manager(state: &AppState) -> crate::access::AccessManager {
        match &state.workspace {
            WorkspaceBackend::Local { access, .. } => access.clone(),
            #[cfg(unix)]
            WorkspaceBackend::Broker(_) => panic!("tests use the local workspace"),
        }
    }

    fn share_from_agent(
        access: &crate::access::AccessManager,
        terminal: Uuid,
        name: &str,
    ) -> (crate::access::AccessSubscription, Uuid) {
        let subscription = access
            .share_secret(
                terminal,
                crate::access::AgentSecretShare {
                    context: crate::access::AgentRequestContext {
                        pid: std::process::id(),
                        start_ticks: 0,
                        agent: "omp".to_owned(),
                    },
                    name: name.to_owned(),
                    description: Some("Store it in your password manager".to_owned()),
                },
            )
            .unwrap();
        let share_id = access
            .snapshot(terminal)
            .shares
            .into_iter()
            .find(|share| {
                share.name == name && share.state == crate::access::SecretShareState::Pending
            })
            .map(|share| share.id)
            .unwrap();
        (subscription, share_id)
    }

    #[tokio::test]
    async fn share_reveal_requires_https() {
        let state = test_state().await;
        let access = local_access_manager(&state);
        let (app, cookie) = authenticated_app_with_state(state).await;
        let terminal = create_test_terminal(&app, &cookie).await;
        access
            .generate_secret(
                terminal,
                crate::access::AgentSecretGenerate {
                    context: crate::access::AgentRequestContext {
                        pid: std::process::id(),
                        start_ticks: 0,
                        agent: "omp".to_owned(),
                    },
                    name: "DB_PASSWORD".to_owned(),
                    description: None,
                    length: None,
                    charset: Default::default(),
                    replace: false,
                },
            )
            .unwrap();
        let (_waiter, share_id) = share_from_agent(&access, terminal, "DB_PASSWORD");
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/terminals/{terminal}/access/shares/{share_id}/reveal"
                    ))
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "http://localhost")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UPGRADE_REQUIRED);
        assert_eq!(
            access.snapshot(terminal).shares[0].state,
            crate::access::SecretShareState::Pending
        );
    }

    #[tokio::test]
    async fn shared_secret_is_revealed_exactly_once_to_a_same_origin_session() {
        let mut state = test_state().await;
        state.secure = true;
        let access = local_access_manager(&state);
        let (app, cookie) = authenticated_app_with_state(state).await;
        let terminal = create_test_terminal(&app, &cookie).await;
        access
            .add_secret(
                terminal,
                AddSecretGrant {
                    name: "DB_PASSWORD".to_owned(),
                    value: "generated-for-the-user".to_owned(),
                    description: None,
                },
            )
            .unwrap();
        let (mut waiter, share_id) = share_from_agent(&access, terminal, "DB_PASSWORD");
        assert!(matches!(
            waiter.next().await,
            Some(crate::access::AgentAccessEvent::Waiting { .. })
        ));

        let reveal_path = format!("/api/terminals/{terminal}/access/shares/{share_id}/reveal");
        let anonymous = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&reveal_path)
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://localhost")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
        let missing_origin = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&reveal_path)
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_origin.status(), StatusCode::FORBIDDEN);

        // Until the user reveals it, the snapshot lists the offer without the value.
        let snapshot = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/terminals/{terminal}/access"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let snapshot_text =
            String::from_utf8_lossy(&to_bytes(snapshot.into_body(), 64 * 1024).await.unwrap())
                .into_owned();
        assert!(snapshot_text.contains("\"shares\""));
        assert!(snapshot_text.contains("\"pending\""));
        assert!(!snapshot_text.contains("generated-for-the-user"));

        let revealed = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&reveal_path)
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://localhost")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(revealed.status(), StatusCode::OK);
        assert_eq!(
            revealed.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(revealed.into_body(), 64 * 1024).await.unwrap())
                .unwrap();
        assert_eq!(body["name"], "DB_PASSWORD");
        assert_eq!(body["value"], "generated-for-the-user");
        assert!(matches!(
            waiter.next().await,
            Some(crate::access::AgentAccessEvent::Viewed { .. })
        ));

        let again = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&reveal_path)
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://localhost")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(again.status(), StatusCode::GONE);
        let again_text =
            String::from_utf8_lossy(&to_bytes(again.into_body(), 64 * 1024).await.unwrap())
                .into_owned();
        assert!(!again_text.contains("generated-for-the-user"));

        let snapshot = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/terminals/{terminal}/access"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let snapshot_text =
            String::from_utf8_lossy(&to_bytes(snapshot.into_body(), 64 * 1024).await.unwrap())
                .into_owned();
        assert!(snapshot_text.contains("\"viewed\""));
        assert!(!snapshot_text.contains("generated-for-the-user"));

        // Dismissing tells the agent the value was not seen and drops it.
        let (mut second_waiter, second_share) = share_from_agent(&access, terminal, "DB_PASSWORD");
        let dismissed = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/terminals/{terminal}/access/shares/{second_share}/dismiss"
                    ))
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://localhost")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dismissed.status(), StatusCode::NO_CONTENT);
        assert!(matches!(
            second_waiter.next().await,
            Some(crate::access::AgentAccessEvent::Waiting { .. })
        ));
        assert!(matches!(
            second_waiter.next().await,
            Some(crate::access::AgentAccessEvent::Dismissed { .. })
        ));
        assert!(matches!(
            access.reveal_share(terminal, second_share),
            Err(crate::access::AccessError::Gone(_))
        ));
    }

    #[tokio::test]
    async fn agent_explain_reports_the_detection_snapshot_and_requires_auth() {
        let (app, cookie) = authenticated_app().await;
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/terminals")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(r#"{"cwd":"/tmp","shell":"/bin/sh"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::CREATED);
        let body = to_bytes(created.into_body(), 64 * 1024).await.unwrap();
        let terminal: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let terminal_id = terminal["id"].as_str().unwrap().to_owned();

        let anonymous = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/terminals/{terminal_id}/agent/explain"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let explained = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/terminals/{terminal_id}/agent/explain"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(explained.status(), StatusCode::OK);
        let body = to_bytes(explained.into_body(), 256 * 1024).await.unwrap();
        let explain: serde_json::Value = serde_json::from_slice(&body).unwrap();
        // A bare shell has no agent, so there is nothing to classify, but the
        // snapshot the rules would have run against is still reported.
        assert!(explain["agentKind"].is_null());
        assert!(explain["detection"].is_null());
        assert!(explain["screen"].is_string());

        let missing = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/terminals/{}/agent/explain", Uuid::new_v4()))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn terminal_api_exposes_and_accepts_activity_views() {
        let (app, cookie) = authenticated_app().await;
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/terminals")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(r#"{"cwd":"/tmp","shell":"/bin/sh"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::CREATED);
        let body = to_bytes(created.into_body(), 64 * 1024).await.unwrap();
        let terminal: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            terminal["activityViewed"],
            serde_json::json!({"agentCompletedAt": 0, "commandCompletedAt": 0})
        );
        let terminal_id = terminal["id"].as_str().unwrap();

        let updated = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/terminals/{terminal_id}/activity-view"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(
                        r#"{"agentCompletedAt":0,"commandCompletedAt":0}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(updated.status(), StatusCode::OK);
        let body = to_bytes(updated.into_body(), 64 * 1024).await.unwrap();
        let viewed: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            viewed,
            serde_json::json!({"agentCompletedAt": 0, "commandCompletedAt": 0})
        );

        let future = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/terminals/{terminal_id}/activity-view"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(r#"{"commandCompletedAt":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(future.status(), StatusCode::BAD_REQUEST);

        let listed = app
            .oneshot(
                Request::builder()
                    .uri("/api/terminals")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(listed.status(), StatusCode::OK);
        let body = to_bytes(listed.into_body(), 64 * 1024).await.unwrap();
        let terminals: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            terminals[0]["activityViewed"],
            serde_json::json!({"agentCompletedAt": 0, "commandCompletedAt": 0})
        );
    }

    #[tokio::test]
    async fn panel_responses_require_a_matching_session_origin_and_login() {
        let (app, cookie) = authenticated_app().await;
        let session = create_test_terminal(&app, &cookie).await;
        let artifact = Uuid::new_v4();
        let uri = format!("/api/artifacts/{session}/{artifact}/panel");
        let session_dir = artifacts::root_directory().join(session.to_string());
        let directory = session_dir.join(artifact.to_string());
        std::fs::create_dir_all(&directory).unwrap();
        let source = br#"{"version":1,"title":"Proceed?","actions":["Yes","No"]}"#;
        std::fs::write(directory.join("question.panel.json"), source).unwrap();
        let reply = serde_json::json!({"revision":files::version(source), "action":"Yes"});
        let post = || {
            Request::builder()
                .method("POST")
                .uri(&uri)
                .header(header::HOST, "localhost")
                .header(header::CONTENT_TYPE, "application/json")
        };
        let get = Request::builder().uri(&uri).body(Body::empty()).unwrap();
        assert_eq!(
            app.clone().oneshot(get).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let anonymous = post().body(Body::from(reply.to_string())).unwrap();
        assert_eq!(
            app.clone().oneshot(anonymous).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let foreign = post()
            .header(header::ORIGIN, "https://attacker.example")
            .header(header::COOKIE, &cookie)
            .body(Body::from(reply.to_string()))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(foreign).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        let missing = Request::builder()
            .uri(format!(
                "/api/artifacts/{}/{artifact}/panel",
                Uuid::new_v4()
            ))
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(missing).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        for expected in [StatusCode::OK, StatusCode::CONFLICT] {
            let request = post()
                .header(header::COOKIE, &cookie)
                .body(Body::from(reply.to_string()))
                .unwrap();
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                expected
            );
        }
        std::fs::remove_dir_all(&session_dir).unwrap();
    }

    #[tokio::test]
    async fn protects_artifact_deletion() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/artifacts/{}/{}",
                        Uuid::new_v4(),
                        Uuid::new_v4()
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn authenticated_artifact_deletion_removes_its_directory() {
        let session_id = Uuid::new_v4();
        let artifact_id = Uuid::new_v4();
        let session_directory = artifacts::root_directory().join(session_id.to_string());
        let artifact_directory = session_directory.join(artifact_id.to_string());
        std::fs::create_dir_all(&artifact_directory).unwrap();
        std::fs::write(artifact_directory.join("message.md"), "delete me").unwrap();
        let (app, cookie) = authenticated_app().await;
        let uri = format!("/api/artifacts/{session_id}/{artifact_id}");

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(&uri)
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(!artifact_directory.exists());

        let repeated = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(uri)
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(repeated.status(), StatusCode::NO_CONTENT);
        std::fs::remove_dir(session_directory).unwrap();
    }

    #[tokio::test]
    async fn protects_update_checks() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .uri("/api/update")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn update_channel_requires_auth_origin_and_persists_in_config() {
        let (app, cookie) = authenticated_app().await;
        let request = |origin: Option<&str>, cookie: Option<&str>, channel: &str| {
            let mut builder = Request::builder()
                .method("PATCH")
                .uri("http://localhost/api/config/updates")
                .header(header::HOST, "localhost")
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(origin) = origin {
                builder = builder.header(header::ORIGIN, origin);
            }
            if let Some(cookie) = cookie {
                builder = builder.header(header::COOKIE, cookie);
            }
            builder
                .body(Body::from(
                    serde_json::json!({ "channel": channel }).to_string(),
                ))
                .unwrap()
        };

        let unauthenticated = app
            .clone()
            .oneshot(request(Some("http://localhost"), None, "beta"))
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

        let cross_origin = app
            .clone()
            .oneshot(request(
                Some("https://example.invalid"),
                Some(&cookie),
                "beta",
            ))
            .await
            .unwrap();
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        let updated = app
            .clone()
            .oneshot(request(Some("http://localhost"), Some(&cookie), "beta"))
            .await
            .unwrap();
        assert_eq!(updated.status(), StatusCode::OK);
        let body = to_bytes(updated.into_body(), 64 * 1024).await.unwrap();
        let config: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(config["channel"], "beta");

        let fetched = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config?agentIntegrations=lazy")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = to_bytes(fetched.into_body(), 64 * 1024).await.unwrap();
        let fetched: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(fetched["updates"]["channel"], "beta");

        let invalid = app
            .oneshot(request(Some("http://localhost"), Some(&cookie), "nightly"))
            .await
            .unwrap();
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn config_reports_when_no_session_broker_is_in_use() {
        let (app, cookie) = authenticated_app().await;
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/config?agentIntegrations=lazy")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let config: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(config["broker"], serde_json::Value::Null);
        assert_eq!(config["cachedTerminals"], 6);
        assert_eq!(config["agentIntegrations"]["fallbacksEnabled"], true);
        assert_eq!(config["artifactSkill"]["available"], false);
        assert_eq!(
            config["agentIntegrations"]["providers"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
    }

    #[tokio::test]
    async fn config_keeps_agent_integrations_compatible_with_split_endpoint() {
        let (app, cookie) = authenticated_app().await;
        let config = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let config: serde_json::Value =
            serde_json::from_slice(&to_bytes(config.into_body(), 64 * 1024).await.unwrap())
                .unwrap();

        let split = app
            .oneshot(
                Request::builder()
                    .uri("/api/config/agent-integrations")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let split: serde_json::Value =
            serde_json::from_slice(&to_bytes(split.into_body(), 64 * 1024).await.unwrap()).unwrap();

        assert_eq!(config["agentIntegrations"], split);
    }

    #[tokio::test]
    async fn debug_recording_lifecycle_and_export() {
        let state = test_state().await;
        let app = build_router(state.clone(), None);

        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))))
                    .body(Body::from(r#"{"password":"testing-password"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie = login
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();

        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/debug/recording")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let start = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/debug/recording")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::from(r#"{"action":"start"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start.status(), StatusCode::OK);

        // Record an event directly against the shared manager to simulate traffic.
        let id = Uuid::new_v4();
        state.debug_recording.output(&id, 0, b"hello world");

        let status = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/debug/recording")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status.status(), StatusCode::OK);
        let body = to_bytes(status.into_body(), 1024 * 1024).await.unwrap();
        let status: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status["active"], true);
        assert_eq!(status["events"], 1);

        let stop = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/debug/recording")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::from(r#"{"action":"stop"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stop.status(), StatusCode::OK);
        let body = to_bytes(stop.into_body(), 1024 * 1024).await.unwrap();
        let status: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status["active"], false);

        let export = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/debug/recording/export")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(export.status(), StatusCode::OK);
        let body = to_bytes(export.into_body(), 1024 * 1024).await.unwrap();
        let export: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(export["format"], "term-server-debug-recording");
        assert_eq!(export["server"]["version"], crate::build::VERSION);
        let events = export["events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["type"], "output");
        assert_eq!(events[0]["terminal"], id.to_string());
    }

    #[tokio::test]
    async fn pushover_config_and_send_lifecycle() {
        let (app, cookie) = authenticated_app().await;

        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config/pushover")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let get = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config/pushover")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get.status(), StatusCode::OK);
        let body = to_bytes(get.into_body(), 1024 * 1024).await.unwrap();
        let config: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(config["configured"], false);
        assert_eq!(config["mode"], "off");

        // Sending while unconfigured fails without making a network request.
        let send = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/pushover/send")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::from(r#"{"message":"hello"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(send.status(), StatusCode::BAD_REQUEST);

        // Configure keys but keep the mode off.
        let patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/config/pushover")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::from(
                        r#"{"userKey":"user-1","appKey":"app-1","mode":"off"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch.status(), StatusCode::OK);
        let body = to_bytes(patch.into_body(), 1024 * 1024).await.unwrap();
        let config: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(config["configured"], true);
        assert_eq!(config["enabled"], false);
        assert_eq!(config["userKey"], "user-1");

        // Sending while the mode is off also fails without a network request.
        let send_off = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/pushover/send")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie.clone())
                    .body(Body::from(r#"{"message":"hello"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(send_off.status(), StatusCode::BAD_REQUEST);

        // Switching the mode to all enables alerts.
        let patch_all = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/config/pushover")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(r#"{"mode":"all"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch_all.status(), StatusCode::OK);
        let body = to_bytes(patch_all.into_body(), 1024 * 1024).await.unwrap();
        let config: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(config["enabled"], true);
        assert_eq!(config["mode"], "all");
    }

    #[tokio::test]
    async fn protects_artifact_skill_management() {
        let app = build_router(test_state().await, None);
        let list = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config/artifact-skill")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list.status(), StatusCode::UNAUTHORIZED);

        let update = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/config/artifact-skill/codex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"action":"install"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(update.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn protects_agent_integration_management() {
        let app = build_router(test_state().await, None);
        let list = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config/agent-integrations")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list.status(), StatusCode::UNAUTHORIZED);

        let update = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/config/agent-integrations/codex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"action":"install"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(update.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn protects_session_broker_restarts() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/broker/restart")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"closeTerminals":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn rejects_session_broker_restarts_without_a_broker() {
        let (app, cookie) = authenticated_app().await;
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/broker/restart")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(r#"{"closeTerminals":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn session_broker_restart_requires_terminal_confirmation() {
        let broker = SessionBrokerInfo {
            version: "0.2.0".to_owned(),
            commit: "old".to_owned(),
            sessions: 2,
            restart_required: true,
            generations: vec![],
        };
        assert!(matches!(
            validate_broker_restart(&broker, false),
            Err(ApiError::Conflict(_))
        ));
        assert!(validate_broker_restart(&broker, true).is_ok());
        assert!(
            validate_broker_restart(
                &SessionBrokerInfo {
                    sessions: 0,
                    ..broker
                },
                false,
            )
            .is_ok()
        );
    }

    #[test]
    fn current_session_broker_cannot_be_restarted_from_the_mismatch_action() {
        let broker = SessionBrokerInfo {
            version: build::VERSION.to_owned(),
            commit: build::COMMIT.to_owned(),
            sessions: 0,
            restart_required: false,
            generations: vec![],
        };
        assert!(matches!(
            validate_broker_restart(&broker, false),
            Err(ApiError::Conflict(_))
        ));
    }

    #[tokio::test]
    async fn process_termination_reports_a_stale_process() {
        let (app, cookie) = authenticated_app().await;
        let response = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/terminals/{}/processes/10%3A20",
                        Uuid::new_v4()
                    ))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("process is no longer running"));
    }

    #[tokio::test]
    async fn login_sets_a_hardened_cookie() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))))
                    .body(Body::from(r#"{"password":"testing-password"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Strict"));
        assert!(cookie.contains("Max-Age=34560000"));
    }

    #[tokio::test]
    async fn site_data_clear_expires_the_session_and_clears_browser_storage() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/site-data")
                    .header(header::COOKIE, "term_server_session=stale")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            response
                .headers()
                .get(HeaderName::from_static("clear-site-data"))
                .unwrap(),
            "\"cache\", \"storage\""
        );
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(cookie.starts_with("term_server_session=;"));
        assert!(cookie.contains("Max-Age=0"));
    }

    #[tokio::test]
    async fn cross_origin_site_data_clear_is_rejected() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/site-data")
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://attacker.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn password_change_rotates_credentials_and_session_cookie() {
        let app = build_router(test_state().await, None);
        let login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))))
                    .body(Body::from(r#"{"password":"testing-password"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let old_cookie = login
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/password")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &old_cookie)
                    .body(Body::from(
                        r#"{"currentPassword":"testing-password","newPassword":"replacement-password"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let new_cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(new_cookie.contains("HttpOnly"));
        assert!(new_cookie.contains("SameSite=Strict"));
        let new_cookie = new_cookie.split(';').next().unwrap().to_owned();

        let old_session = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config")
                    .header(header::COOKIE, old_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(old_session.status(), StatusCode::UNAUTHORIZED);

        let new_session = app
            .oneshot(
                Request::builder()
                    .uri("/api/config")
                    .header(header::COOKIE, new_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(new_session.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn pdf_preview_supports_range_requests_inside_the_application() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("preview.pdf");
        std::fs::write(&path, b"%PDF-1.7\npreview content").unwrap();
        let (app, cookie) = authenticated_app().await;
        let encoded_path = utf8_percent_encode(path.to_str().unwrap(), NON_ALPHANUMERIC);

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/raw?path={encoded_path}"))
                    .header(header::COOKIE, cookie)
                    .header(header::RANGE, "bytes=0-7")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/pdf"
        );
        assert!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("inline;")
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap(),
            "frame-ancestors 'self'"
        );
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"%PDF-1.7");
    }

    #[tokio::test]
    async fn video_preview_serves_seekable_ranges_without_compression() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("screen recording.mp4");
        // Larger than the compression layer's minimum size, so only the
        // content-type exclusion keeps it out of gzip.
        let content = (0..4096u32).map(|n| (n % 251) as u8).collect::<Vec<_>>();
        std::fs::write(&path, &content).unwrap();
        let (app, cookie) = authenticated_app().await;
        let encoded_path = utf8_percent_encode(path.to_str().unwrap(), NON_ALPHANUMERIC);

        let whole = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/raw?path={encoded_path}"))
                    .header(header::COOKIE, &cookie)
                    .header(header::ACCEPT_ENCODING, "gzip, br")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(whole.status(), StatusCode::OK);
        assert_eq!(
            whole.headers().get(header::CONTENT_TYPE).unwrap(),
            "video/mp4"
        );
        assert!(whole.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(whole.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
        assert_eq!(whole.headers().get(header::CONTENT_LENGTH).unwrap(), "4096");

        let partial = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/raw?path={encoded_path}"))
                    .header(header::COOKIE, cookie)
                    .header(header::ACCEPT_ENCODING, "gzip, br")
                    .header(header::RANGE, "bytes=1000-1099")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            partial.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 1000-1099/4096"
        );
        let body = to_bytes(partial.into_body(), 4096).await.unwrap();
        assert_eq!(&body[..], &content[1000..1100]);
    }

    #[tokio::test]
    async fn probe_reports_which_paths_exist_without_failing_for_the_rest() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("My Videos")).unwrap();
        std::fs::write(directory.path().join("My Videos/clip one.mp4"), b"v").unwrap();
        let (app, cookie) = authenticated_app().await;
        let body = serde_json::json!({
            "cwd": directory.path(),
            "paths": ["My Videos/clip one.mp4", "clip one.mp4", "My Videos"],
        });

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/files/probe")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let entries = json["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["name"], "clip one.mp4");
        assert_eq!(entries[0]["video"], true);
        assert_eq!(entries[0]["kind"], "file");
        assert!(entries[1].is_null(), "a path that does not exist is null");
        assert_eq!(entries[2]["kind"], "directory");

        let too_many = serde_json::json!({ "paths": vec!["a"; 65] });
        let rejected = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/files/probe")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(too_many.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn probe_requires_a_session() {
        let app = build_router(test_state().await, None);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/files/probe")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"paths":["/etc/hostname"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn audio_preview_is_served_inline_with_its_media_type() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("voice note.mp3");
        std::fs::write(&path, b"ID3 not really audio").unwrap();
        let (app, cookie) = authenticated_app().await;
        let encoded_path = utf8_percent_encode(path.to_str().unwrap(), NON_ALPHANUMERIC);

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/raw?path={encoded_path}"))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "audio/mpeg"
        );
        assert!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("inline;")
        );
    }

    #[tokio::test]
    async fn file_download_uses_an_attachment_with_the_original_name() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("notes résumé.txt");
        std::fs::write(&path, b"download me").unwrap();
        let (app, cookie) = authenticated_app().await;
        let encoded_path = utf8_percent_encode(path.to_str().unwrap(), NON_ALPHANUMERIC);

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/download?path={encoded_path}"))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let disposition = response
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(disposition.starts_with("attachment;"));
        assert!(disposition.contains("filename*=UTF-8''notes%20r%C3%A9sum%C3%A9%2Etxt"));
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"download me");
    }

    #[tokio::test]
    async fn inline_svg_preview_is_sandboxed() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("logo.svg");
        std::fs::write(&path, b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        let (app, cookie) = authenticated_app().await;
        let encoded_path = utf8_percent_encode(path.to_str().unwrap(), NON_ALPHANUMERIC);

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/raw?path={encoded_path}"))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/svg+xml"
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap(),
            "sandbox"
        );
    }

    #[tokio::test]
    async fn file_download_is_sandboxed() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("payload.js");
        std::fs::write(&path, b"console.log(1)").unwrap();
        let (app, cookie) = authenticated_app().await;
        let encoded_path = utf8_percent_encode(path.to_str().unwrap(), NON_ALPHANUMERIC);

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/files/download?path={encoded_path}"))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap(),
            "sandbox"
        );
    }

    #[tokio::test]
    async fn unknown_api_route_is_json_404() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .uri("/api/missing")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("terminal not found"));
    }

    #[tokio::test]
    async fn web_manifest_uses_the_request_hostname_and_versioned_icons() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .uri("/manifest.webmanifest")
                    .header(header::HOST, "terminal.example:8090")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/manifest+json"
        );
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-cache"
        );
        let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(manifest["name"], "terminal.example Term Server");
        assert_eq!(manifest["short_name"], "terminal.example Term Server");
        assert_eq!(
            manifest["icons"][0]["src"],
            format!("/pwa-192x192.png?v={}", build::COMMIT)
        );
    }

    #[tokio::test]
    async fn static_application_receives_security_headers() {
        let directory = tempfile::tempdir().unwrap();
        tokio::fs::write(
            directory.path().join("index.html"),
            "<!doctype html><title>test</title>",
        )
        .await
        .unwrap();
        let router = build_router(test_state().await, Some(directory.path().to_path_buf()));
        for uri in ["/", "/index.html", "/?fresh=123", "/old-path"] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header(header::IF_MODIFIED_SINCE, "Fri, 01 Jan 2100 00:00:00 GMT")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }
        let missing = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/assets/obsolete.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        let response = router
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        assert!(
            response
                .headers()
                .contains_key(header::CONTENT_SECURITY_POLICY)
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
    }

    #[tokio::test]
    async fn cross_origin_login_is_rejected() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "https://attacker.example")
                    .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))))
                    .body(Body::from(r#"{"password":"testing-password"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn http2_authority_is_accepted_as_the_same_origin() {
        let response = build_router(test_state().await, None)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("http://192.168.1.20:8090/api/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::ORIGIN, "http://192.168.1.20:8090")
                    .extension(ConnectInfo(SocketAddr::from(([192, 168, 1, 10], 40000))))
                    .body(Body::from(r#"{"password":"testing-password"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
    #[cfg(feature = "e2e")]
    #[tokio::test]
    async fn e2e_server_restart_requires_auth_and_origin() {
        let (app, cookie) = authenticated_app().await;

        let unauthenticated = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/e2e/server/restart")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

        let cross_origin = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/e2e/server/restart")
                    .header(header::COOKIE, &cookie)
                    .header(header::ORIGIN, "https://attacker.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("http://localhost/api/e2e/server/restart")
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "http://localhost")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .as_ref(),
            br#"{"ok":true}"#,
        );
    }

    #[cfg(feature = "e2e")]
    #[tokio::test]
    async fn e2e_auth_expire_revokes_existing_cookie_without_changing_password() {
        let (app, cookie) = authenticated_app().await;
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("http://localhost/api/e2e/auth/expire")
                    .header(header::HOST, "localhost")
                    .header(header::ORIGIN, "http://localhost")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .as_ref(),
            br#"{"ok":true}"#,
        );

        let after_expiry = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/config")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(after_expiry.status(), StatusCode::UNAUTHORIZED);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn terminal_control_defaults_off_and_only_the_user_changes_it() {
        let (app, cookie) = authenticated_app().await;
        let terminal_id = create_test_terminal(&app, &cookie).await;
        let control = |method: &str, body: Option<&str>, cookie: Option<&str>| {
            let mut request = Request::builder()
                .method(method)
                .uri(format!("/api/terminals/{terminal_id}/control"))
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(cookie) = cookie {
                request = request.header(header::COOKIE, cookie);
            }
            request
                .body(body.map_or_else(Body::empty, |body| Body::from(body.to_owned())))
                .unwrap()
        };
        let read_json = |response: axum::response::Response| async move {
            serde_json::from_slice::<serde_json::Value>(
                &to_bytes(response.into_body(), 64 * 1024).await.unwrap(),
            )
            .unwrap()
        };

        let unauthenticated = app
            .clone()
            .oneshot(control("PUT", Some(r#"{"exposure":"write"}"#), None))
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

        let initial = app
            .clone()
            .oneshot(control("GET", None, Some(&cookie)))
            .await
            .unwrap();
        assert_eq!(initial.status(), StatusCode::OK);
        assert_eq!(
            read_json(initial).await,
            serde_json::json!({"exposure": "off", "exposureDefault": true, "controller": false, "activity": []})
        );

        let updated = app
            .clone()
            .oneshot(control(
                "PUT",
                Some(r#"{"exposure":"read","controller":true}"#),
                Some(&cookie),
            ))
            .await
            .unwrap();
        assert_eq!(updated.status(), StatusCode::OK);
        assert_eq!(
            read_json(updated).await,
            serde_json::json!({"exposure": "read", "exposureDefault": false, "controller": true})
        );

        let invalid = app
            .clone()
            .oneshot(control(
                "PUT",
                Some(r#"{"exposure":"admin"}"#),
                Some(&cookie),
            ))
            .await
            .unwrap();
        assert!(invalid.status().is_client_error());

        let listed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/terminals")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let terminals = read_json(listed).await;
        assert_eq!(
            terminals[0]["control"],
            serde_json::json!({"exposure": "read", "exposureDefault": false, "controller": true})
        );

        let defaults = |method: &str, body: Option<&str>| {
            Request::builder()
                .method(method)
                .uri("/api/terminal-control")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &cookie)
                .body(body.map_or_else(Body::empty, |body| Body::from(body.to_owned())))
                .unwrap()
        };
        let initial_defaults = app.clone().oneshot(defaults("GET", None)).await.unwrap();
        assert_eq!(
            read_json(initial_defaults).await,
            serde_json::json!({"defaultExposure": "off"})
        );
        let updated_defaults = app
            .clone()
            .oneshot(defaults("PUT", Some(r#"{"defaultExposure":"write"}"#)))
            .await
            .unwrap();
        assert_eq!(updated_defaults.status(), StatusCode::OK);
        let reverted = app
            .clone()
            .oneshot(control(
                "PUT",
                Some(r#"{"exposure":"default"}"#),
                Some(&cookie),
            ))
            .await
            .unwrap();
        assert_eq!(
            read_json(reverted).await,
            serde_json::json!({"exposure": "write", "exposureDefault": true, "controller": true})
        );

        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/terminals/{}/control", Uuid::new_v4()))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(r#"{"exposure":"write"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let removed = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/terminals/{terminal_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn browser_tab_heartbeat_requires_auth_and_returns_pending_commands() {
        let (app, cookie) = authenticated_app().await;
        let view_id = Uuid::new_v4();
        let body = serde_json::json!({
            "title": "Test browser",
            "focused": true,
            "visible": true,
            "terminalPanes": [],
            "resources": [],
            "settingsOpen": false,
            "settingsActive": false
        })
        .to_string();
        let unauthenticated = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/browser-tabs/{view_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/browser-tabs/{view_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .as_ref(),
            br#"{"commands":[]}"#
        );

        let unknown_ack = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/browser-tabs/{view_id}/commands/{}",
                        Uuid::new_v4()
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(r#"{"ok":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown_ack.status(), StatusCode::BAD_REQUEST);
    }

    #[cfg(not(feature = "e2e"))]
    #[tokio::test]
    async fn e2e_control_routes_are_absent_from_normal_builds() {
        let app = build_router(test_state().await, None);
        for path in ["/api/e2e/server/restart", "/api/e2e/auth/expire"] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }
}
