//! APT through PackageKit (D-Bus): refresh, list updates, upgrade, search, install, remove.
//! Progress goes to open pages as "apt" events.

use crate::{
    dbus,
    util::{self, ApiError, ApiResult},
    AppState,
};
use axum::{
    extract::{Query, State},
    Json,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::Duration};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue};

const PK: &str = "org.freedesktop.PackageKit";
const PK_PATH: &str = "/org/freedesktop/PackageKit";
const TX: &str = "org.freedesktop.PackageKit.Transaction";

// Bitfields: filter "none" = 1<<1, transaction flag "only-trusted" = 1<<1.
const FILTER_NONE: u64 = 1 << 1;
const FILTER_NEWEST: u64 = 1 << 16;
const FLAG_ONLY_TRUSTED: u64 = 1 << 1;

#[derive(Serialize, Clone)]
pub struct Pkg {
    id: String,
    name: String,
    version: String,
    arch: String,
    summary: String,
    info: &'static str,
}

fn info_name(i: u32) -> &'static str {
    match i {
        1 => "installed",
        2 => "available",
        3 => "low",
        4 => "enhancement",
        5 => "normal",
        6 => "bugfix",
        7 => "important",
        8 => "security",
        11 => "downloading",
        12 => "updating",
        13 => "installing",
        14 => "removing",
        18 => "finished",
        _ => "other",
    }
}

fn status_name(s: u32) -> &'static str {
    match s {
        2 => "waiting",
        3 => "setting up",
        4 => "working",
        5 => "querying",
        6 => "reading package info",
        7 => "removing",
        8 => "refreshing package lists",
        9 => "downloading",
        10 => "installing",
        11 => "updating",
        12 => "cleaning up",
        13 => "obsoleting",
        14 => "resolving dependencies",
        15 => "checking signatures",
        17 => "testing changes",
        18 => "committing changes",
        20 => "downloading repository data",
        21 => "downloading file lists",
        23 => "downloading package lists",
        28 => "waiting for another package manager",
        30 => "running hooks",
        _ => "working",
    }
}

fn pkg_from(info: u32, id: String, summary: String) -> Pkg {
    let mut parts = id.split(';');
    let name = parts.next().unwrap_or("").to_string();
    let version = parts.next().unwrap_or("").to_string();
    let arch = parts.next().unwrap_or("").to_string();
    Pkg { id, name, version, arch, summary, info: info_name(info) }
}

/// Run one PackageKit transaction to the end. Only one runs at a time.
async fn transaction<B>(app: &AppState, label: &str, method: &str, body: &B) -> anyhow::Result<Vec<Pkg>>
where
    B: serde::Serialize + DynamicType,
{
    let _one = app.apt_lock.lock().await;
    let bus = &app.bus;
    let tid: OwnedObjectPath = dbus::call(bus, PK, PK_PATH, "org.freedesktop.PackageKit", "CreateTransaction", &()).await?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(tid.as_str())?
        .build();
    let mut stream = zbus::MessageStream::for_match_rule(rule.into_owned(), bus, Some(512)).await?;
    let _ = dbus::call0(bus, PK, tid.as_str(), TX, "SetHints", &(vec!["interactive=false", "locale=C.UTF-8"],)).await;
    app.events.publish("apt", &serde_json::json!({ "label": label, "status": "starting", "percentage": 0, "done": false }));
    dbus::call0(bus, PK, tid.as_str(), TX, method, body).await?;

    let mut pkgs = vec![];
    let mut error: Option<String> = None;
    let mut percent: u32 = 0;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3600);
    loop {
        let msg = match tokio::time::timeout_at(deadline, stream.next()).await {
            Ok(Some(Ok(m))) => m,
            Ok(_) => anyhow::bail!("PackageKit went away."),
            Err(_) => anyhow::bail!("The package operation took more than an hour."),
        };
        let header = msg.header();
        let member = header.member().map(|m| m.to_string()).unwrap_or_default();
        let body = msg.body();
        match member.as_str() {
            "Package" => {
                if let Ok((info, id, summary)) = body.deserialize::<(u32, String, String)>() {
                    let p = pkg_from(info, id, summary);
                    if matches!(p.info, "downloading" | "installing" | "updating" | "removing") {
                        app.events.publish("apt", &serde_json::json!({
                            "label": label, "status": p.info, "package": p.name, "percentage": percent, "done": false
                        }));
                    } else if p.info != "finished" {
                        pkgs.push(p);
                    }
                }
            }
            "ErrorCode" => {
                if let Ok((_, details)) = body.deserialize::<(u32, String)>() {
                    error = Some(details.lines().next().unwrap_or("failed").to_string());
                }
            }
            "PropertiesChanged" => {
                if let Ok((_, props, _)) = body.deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>() {
                    if let Some(p) = props.get("Percentage").and_then(|v| u32::try_from(&**v).ok()) {
                        if p <= 100 {
                            percent = p;
                        }
                    }
                    let status = props.get("Status").and_then(|v| u32::try_from(&**v).ok()).map(status_name);
                    app.events.publish("apt", &serde_json::json!({
                        "label": label, "status": status, "percentage": percent, "done": false
                    }));
                }
            }
            "Finished" => {
                let exit = body.deserialize::<(u32, u32)>().map(|(e, _)| e).unwrap_or(2);
                app.events.publish("apt", &serde_json::json!({
                    "label": label, "status": if exit == 1 { "done" } else { "failed" },
                    "percentage": 100, "done": true, "error": error
                }));
                if exit != 1 {
                    anyhow::bail!("{}", error.unwrap_or_else(|| "The package operation failed.".into()));
                }
                return Ok(pkgs);
            }
            _ => {}
        }
    }
}

#[derive(Serialize, Clone, Default)]
pub struct Updates {
    checked: Option<i64>,
    packages: Vec<Pkg>,
}

pub async fn updates(State(app): State<AppState>) -> ApiResult<Updates> {
    Ok(Json(app.cache.lock().unwrap().updates.clone()))
}

/// Refresh the package lists, then list available updates.
pub async fn refresh(State(app): State<AppState>) -> ApiResult<Updates> {
    transaction(&app, "Checking for updates", "RefreshCache", &(false,)).await?;
    let packages = transaction(&app, "Listing updates", "GetUpdates", &(FILTER_NONE,)).await?;
    let u = Updates { checked: Some(util::now()), packages };
    app.cache.lock().unwrap().updates = u.clone();
    Ok(Json(u))
}

#[derive(Deserialize)]
pub struct Ids {
    #[serde(default)]
    ids: Vec<String>,
}

/// Install updates: the given ids, or every listed update when none are given.
pub async fn upgrade(State(app): State<AppState>, Json(r): Json<Ids>) -> ApiResult<serde_json::Value> {
    let ids = if r.ids.is_empty() {
        app.cache.lock().unwrap().updates.packages.iter().map(|p| p.id.clone()).collect()
    } else {
        r.ids
    };
    if ids.is_empty() {
        return Err(ApiError::bad("There are no updates to install. Check for updates first."));
    }
    transaction(&app, "Installing updates", "UpdatePackages", &(FLAG_ONLY_TRUSTED, ids.clone())).await?;
    let mut c = app.cache.lock().unwrap();
    c.updates.packages.retain(|p| !ids.contains(&p.id));
    util::ok()
}

#[derive(Deserialize)]
pub struct SearchQ {
    q: String,
}

pub async fn search(State(app): State<AppState>, Query(q): Query<SearchQ>) -> ApiResult<Vec<Pkg>> {
    let term = q.q.trim().to_string();
    if term.len() < 2 {
        return Err(ApiError::bad("Type at least two letters."));
    }
    let mut pkgs = transaction(&app, "Searching", "SearchNames", &(FILTER_NONE | FILTER_NEWEST, vec![term.clone()])).await?;
    // Exact and prefix matches first.
    pkgs.sort_by_key(|p| (p.name != term, !p.name.starts_with(&term), p.name.len()));
    pkgs.dedup_by(|a, b| a.name == b.name && a.arch == b.arch);
    pkgs.truncate(60);
    Ok(Json(pkgs))
}

#[derive(Deserialize)]
pub struct One {
    id: String,
}

pub async fn install(State(app): State<AppState>, Json(r): Json<One>) -> ApiResult<serde_json::Value> {
    transaction(&app, "Installing", "InstallPackages", &(FLAG_ONLY_TRUSTED, vec![r.id])).await?;
    util::ok()
}

/// Install packages by name (skips ones already installed).
pub async fn install_names(app: &AppState, names: &[&str]) -> anyhow::Result<()> {
    const FILTER_NOT_INSTALLED: u64 = 1 << 3;
    let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    let mut pkgs = transaction(app, "Looking up", "Resolve", &(FILTER_NOT_INSTALLED | FILTER_NEWEST, names)).await?;
    pkgs.dedup_by(|a, b| a.name == b.name);
    if pkgs.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = pkgs.into_iter().map(|p| p.id).collect();
    transaction(app, "Installing", "InstallPackages", &(FLAG_ONLY_TRUSTED, ids)).await?;
    Ok(())
}

pub async fn remove(State(app): State<AppState>, Json(r): Json<One>) -> ApiResult<serde_json::Value> {
    let name = r.id.split(';').next().unwrap_or("");
    // Don't let the dashboard remove what the stick needs to stay reachable.
    let protected = ["openssh-server", "network-manager", "modemmanager", "systemd", "libc6", "packagekit", "polkitd", "dbus"];
    if protected.contains(&name) {
        return Err(ApiError::bad(format!("{name} is needed to keep the stick reachable; remove it over SSH if you really mean it.")));
    }
    transaction(&app, "Removing", "RemovePackages", &(FLAG_ONLY_TRUSTED, vec![r.id], false, true)).await?;
    util::ok()
}
