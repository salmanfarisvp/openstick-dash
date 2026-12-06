//! Login with the stick's own accounts (PAM), cookie sessions, and the home-network-only rule.

use crate::{
    util::{self, ApiError, ApiResult},
    AppState,
};
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

pub const COOKIE: &str = "osd_session";
const SESSION_SECS: i64 = 30 * 24 * 3600;

#[derive(Clone)]
pub struct Session {
    pub user: String,
    pub expires: i64,
}

/// Home network only: loopback, private ranges and link-local. Mobile-network peers
/// (including carrier-grade NAT 100.64/10) and anything public are refused.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_local(IpAddr::V4(v4));
            }
            let seg = v6.segments()[0];
            v6.is_loopback() || (seg & 0xffc0) == 0xfe80 || (seg & 0xfe00) == 0xfc00
        }
    }
}

fn cookie_value(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string())
}

pub fn session_of(app: &AppState, headers: &HeaderMap) -> Option<Session> {
    let token = cookie_value(headers)?;
    let now = util::now();
    {
        let mut sessions = app.sessions.lock().unwrap();
        sessions.retain(|_, s| s.expires > now);
        if let Some(s) = sessions.get(&token) {
            return Some(s.clone());
        }
    }
    // Not in memory (e.g. after a restart): look in the database.
    let found: Option<Session> = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT user, expires FROM sessions WHERE token = ?1 AND expires > ?2", rusqlite::params![token, now], |r| {
            Ok(Session { user: r.get(0)?, expires: r.get(1)? })
        })
        .ok();
    if let Some(s) = &found {
        app.sessions.lock().unwrap().insert(token, s.clone());
    }
    found
}

/// Every request: refuse non-local clients. API requests also need a session, and
/// changes need the `x-osd` header (a page on another site can't set it).
pub async fn guard(
    State(app): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    if !is_local(peer.ip()) {
        return (StatusCode::FORBIDDEN, "openstick-dash only answers on the home network").into_response();
    }
    let path = req.uri().path();
    if !path.starts_with("/api/") {
        return next.run(req).await;
    }
    if req.method() != Method::GET && req.headers().get("x-osd").is_none() {
        return ApiError(StatusCode::FORBIDDEN, "missing x-osd header".into()).into_response();
    }
    if path == "/api/login" || path == "/api/session" {
        return next.run(req).await;
    }
    if session_of(&app, req.headers()).is_none() {
        return ApiError(StatusCode::UNAUTHORIZED, "Please sign in.".into()).into_response();
    }
    next.run(req).await
}

#[derive(Deserialize)]
pub struct LoginReq {
    user: String,
    password: String,
}

fn pam_check(service: &str, user: &str, password: &str) -> bool {
    let Ok(mut client) = pam::Client::with_password(service) else { return false };
    client.conversation_mut().set_credentials(user, password);
    client.authenticate().is_ok()
}

pub async fn login(State(app): State<AppState>, Json(req): Json<LoginReq>) -> Response {
    let user = req.user.trim().to_string();
    let allowed = app.cfg.users.iter().any(|u| u == &user);
    let service = app.cfg.pam_service.clone();
    let (u, p) = (user.clone(), req.password);
    let ok = allowed && tokio::task::spawn_blocking(move || pam_check(&service, &u, &p)).await.unwrap_or(false);
    if !ok {
        tokio::time::sleep(Duration::from_millis(1500)).await; // slow down guessing
        return ApiError(StatusCode::UNAUTHORIZED, "Wrong user name or password.".into()).into_response();
    }
    let token = util::token(32);
    let expires = util::now() + SESSION_SECS;
    app.sessions.lock().unwrap().insert(token.clone(), Session { user: user.clone(), expires });
    {
        let db = app.db.lock().unwrap();
        let _ = db.execute("DELETE FROM sessions WHERE expires < ?1", [util::now()]);
        let _ = db.execute("INSERT INTO sessions(token, user, expires) VALUES (?1, ?2, ?3)", rusqlite::params![token, user, expires]);
    }
    let cookie = format!("{COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={SESSION_SECS}");
    ([(header::SET_COOKIE, cookie)], Json(serde_json::json!({ "user": user }))).into_response()
}

pub async fn logout(State(app): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(t) = cookie_value(&headers) {
        app.sessions.lock().unwrap().remove(&t);
        let _ = app.db.lock().unwrap().execute("DELETE FROM sessions WHERE token = ?1", [&t]);
    }
    let cookie = format!("{COOKIE}=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0");
    ([(header::SET_COOKIE, cookie)], Json(serde_json::json!({ "ok": true }))).into_response()
}

pub async fn session(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<serde_json::Value> {
    match session_of(&app, &headers) {
        Some(s) => Ok(Json(serde_json::json!({ "user": s.user, "hostname": crate::system::hostname() }))),
        None => Err(ApiError(StatusCode::UNAUTHORIZED, "Please sign in.".into())),
    }
}
