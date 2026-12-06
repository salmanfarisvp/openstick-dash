//! openstick-dash: a small, fast web dashboard for OpenStick 4G sticks.
//!
//! One binary: HTTPS server, JSON API, live events (SSE) and the embedded web app.
//! Talks to ModemManager, NetworkManager, systemd, PackageKit and logind over D-Bus.

mod apt;
mod auth;
mod db;
mod dbus;
mod events;
mod helper;
mod modem;
mod net;
mod sms;
mod storage;
mod system;
mod util;

use axum::{
    extract::Request,
    http::{header, StatusCode, Uri},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Router,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

pub struct Config {
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    pub users: Vec<String>,
    pub pam_service: String,
    pub tls: bool,
}

impl Config {
    fn from_env() -> Self {
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
        Self {
            listen: env("OSD_LISTEN", "[::]:443").parse().expect("OSD_LISTEN"),
            data_dir: env("OSD_DATA", "/var/lib/openstick-dash").into(),
            users: env("OSD_USERS", "user").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            pam_service: env("OSD_PAM_SERVICE", "openstick-dash"),
            tls: env("OSD_TLS", "1") != "0",
        }
    }
}

#[derive(Default)]
pub struct Cache {
    pub stats: Option<system::Stats>,
    pub ims: Option<(Instant, Option<bool>, String)>,
    pub volte_service: String,
    pub updates: apt::Updates,
    /// Modem SMS objects created by the dashboard itself.
    pub own_sms: std::collections::HashSet<String>,
    /// Unit file states (enabled/disabled/...): slow to list (~2.4 s on the stick).
    pub unit_files: Option<(Instant, HashMap<String, String>)>,
}

#[derive(Clone)]
pub struct AppState {
    pub bus: zbus::Connection,
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub events: events::Events,
    pub sessions: Arc<Mutex<HashMap<String, auth::Session>>>,
    pub cache: Arc<Mutex<Cache>>,
    pub apt_lock: Arc<tokio::sync::Mutex<()>>,
    pub storage_lock: Arc<tokio::sync::Mutex<()>>,
    pub cfg: Arc<Config>,
}

#[derive(rust_embed::RustEmbed)]
#[folder = "web/dist"]
struct Assets;

async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let (file, path) = match Assets::get(path) {
        Some(f) if !path.is_empty() => (f, path),
        _ => match Assets::get("index.html") {
            Some(f) => (f, "index.html"),
            None => return (StatusCode::NOT_FOUND, "web app not built").into_response(),
        },
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    (
        [(header::CONTENT_TYPE, mime.as_ref().to_string()), (header::CACHE_CONTROL, cache.to_string())],
        file.data,
    )
        .into_response()
}

async fn security_headers(req: Request, next: middleware::Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-content-type-options", "nosniff".parse().unwrap());
    h.insert("x-frame-options", "DENY".parse().unwrap());
    h.insert("referrer-policy", "no-referrer".parse().unwrap());
    h.insert(
        "content-security-policy",
        "default-src 'self'; img-src 'self' data: http: https:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'"
            .parse()
            .unwrap(),
    );
    res
}

fn router(app: AppState) -> Router {
    let api = Router::new()
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/session", get(auth::session))
        .route("/api/events", get(events::sse))
        .route("/api/overview", get(system::overview))
        // messages
        .route("/api/sms/threads", get(sms::threads))
        .route("/api/sms/thread/{number}", get(sms::thread).delete(sms::delete_thread))
        .route("/api/sms/thread/{number}/read", post(sms::mark_read))
        .route("/api/sms/message/{id}", delete(sms::delete_message))
        .route("/api/sms/send", post(sms::send))
        .route("/api/sms/search", get(sms::search))
        .route("/api/sms/storage", get(sms::storage))
        .route("/api/sms/clean-modem", post(sms::clean_modem))
        // contacts
        .route("/api/contacts", get(sms::contacts).post(sms::add_contact))
        .route("/api/contacts/{id}", put(sms::update_contact).delete(sms::delete_contact))
        .route("/api/contacts/import", post(sms::import_vcf))
        .route("/api/contacts/export", get(sms::export_vcf))
        // mobile
        .route("/api/mobile", get(modem::status))
        .route("/api/mobile/data", post(modem::set_data))
        .route("/api/mobile/volte/restart", post(modem::restart_volte))
        .route("/api/mobile/apn", post(modem::set_apn))
        // wi-fi
        .route("/api/wifi", get(net::status))
        .route("/api/wifi/scan", get(net::scan))
        .route("/api/wifi/connect", post(net::connect))
        .route("/api/wifi/conn/{name}", post(net::conn_action))
        .route("/api/wifi/hotspot", post(net::hotspot_settings))
        // storage
        .route("/api/storage", get(storage::status))
        .route("/api/storage/disk", post(storage::set_disk))
        .route("/api/storage/forget", post(storage::forget))
        .route("/api/storage/format", post(storage::format))
        .route("/api/storage/usb", post(storage::usb))
        .route("/api/storage/samba", post(storage::samba))
        .route("/api/storage/samba/password", post(storage::samba_password))
        .route("/api/storage/samba/install", post(storage::samba_install))
        // system
        .route("/api/services", get(system::services))
        .route("/api/services/{name}", post(system::service_action))
        .route("/api/services/{name}/logs", get(system::service_logs))
        .route("/api/logs", get(system::system_logs))
        .route("/api/power/{what}", post(system::power))
        // apt
        .route("/api/apt/updates", get(apt::updates))
        .route("/api/apt/refresh", post(apt::refresh))
        .route("/api/apt/upgrade", post(apt::upgrade))
        .route("/api/apt/search", get(apt::search))
        .route("/api/apt/install", post(apt::install))
        .route("/api/apt/remove", post(apt::remove));

    api.fallback(static_file)
        .layer(middleware::from_fn_with_state(app.clone(), auth::guard))
        .layer(middleware::from_fn(security_headers))
        .layer(tower_http::compression::CompressionLayer::new())
        .with_state(app)
}

/// Self-signed certificate, made once and kept in the data directory.
fn ensure_cert(dir: &std::path::Path) -> anyhow::Result<(PathBuf, PathBuf)> {
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    if !cert.exists() || !key.exists() {
        let host = system::hostname();
        let mut names = vec![host.clone(), format!("{host}.local"), "localhost".into()];
        names.dedup();
        let c = rcgen::generate_simple_self_signed(names)?;
        std::fs::write(&cert, c.cert.pem())?;
        std::fs::write(&key, c.signing_key.serialize_pem())?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok((cert, key))
}

fn main() -> anyhow::Result<()> {
    // `openstick-dash storage-apply`: the root helper (openstick-dash-storage.service).
    if std::env::args().nth(1).as_deref() == Some("storage-apply") {
        std::process::exit(helper::main());
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(serve())
}

async fn serve() -> anyhow::Result<()> {
    let cfg = Config::from_env();
    std::fs::create_dir_all(&cfg.data_dir)?;
    let db = db::open(&cfg.data_dir.join("dash.db"))?;
    let bus = zbus::Connection::system().await?;
    let app = AppState {
        bus,
        db: Arc::new(Mutex::new(db)),
        events: events::Events::new(),
        sessions: Arc::default(),
        cache: Arc::default(),
        apt_lock: Arc::default(),
        storage_lock: Arc::default(),
        cfg: Arc::new(cfg),
    };

    tokio::spawn(system::stats_task(app.clone()));
    tokio::spawn(sms::watch(app.clone()));
    {
        let a = app.clone();
        tokio::spawn(async move { system::refresh_unit_files(&a).await });
    }
    {
        let a = app.clone();
        tokio::spawn(async move { modem::setup_signal(&a).await });
    }

    // Plain http on port 80 just sends browsers to the https address.
    if app.cfg.tls && app.cfg.listen.port() == 443 {
        let redirect = Router::new().fallback(|headers: axum::http::HeaderMap, uri: Uri| async move {
            let host = headers
                .get(header::HOST)
                .and_then(|h| h.to_str().ok())
                .map(|h| h.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map(|(h, _)| h).unwrap_or(h))
                .unwrap_or("localhost")
                .to_string();
            let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
            axum::response::Redirect::permanent(&format!("https://{host}{path}"))
        });
        let addr80 = SocketAddr::new(app.cfg.listen.ip(), 80);
        tokio::spawn(async move {
            if let Err(e) = axum_server::bind(addr80).serve(redirect.into_make_service()).await {
                eprintln!("http redirect on port 80 not available: {e}");
            }
        });
    }

    let svc = router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let addr = app.cfg.listen;
    if app.cfg.tls {
        #[allow(deprecated)] // ring has no post-quantum groups; fine for a LAN dashboard
        let _ = rustls::crypto::ring::default_provider().install_default();
        let (cert, key) = ensure_cert(&app.cfg.data_dir)?;
        let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
        eprintln!("openstick-dash listening on https://{addr}");
        axum_server::bind_rustls(addr, tls).serve(svc).await?;
    } else {
        eprintln!("openstick-dash listening on http://{addr}");
        axum_server::bind(addr).serve(svc).await?;
    }
    Ok(())
}
