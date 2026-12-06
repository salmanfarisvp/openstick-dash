//! System: live stats, overview, services (systemd over D-Bus), logs, power.

use crate::{
    dbus,
    util::{self, ApiError, ApiResult},
    AppState,
};
use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::Duration};
use zbus::zvariant::OwnedObjectPath;

const SD: &str = "org.freedesktop.systemd1";
const SD_PATH: &str = "/org/freedesktop/systemd1";
const SD_MGR: &str = "org.freedesktop.systemd1.Manager";

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

pub fn hostname() -> String {
    read("/proc/sys/kernel/hostname")
}

// ---------- live stats ----------

#[derive(Serialize, Clone, Default)]
pub struct Iface {
    name: String,
    rx_rate: f64,
    tx_rate: f64,
    rx_total: u64,
    tx_total: u64,
}

#[derive(Serialize, Clone, Default)]
pub struct Stats {
    cpu: f64,
    mem_total: u64,
    mem_used: u64,
    load: [f64; 3],
    uptime: u64,
    temp: Option<f64>,
    battery: Option<u32>,
    battery_status: Option<String>,
    ifaces: Vec<Iface>,
}

fn cpu_times() -> (u64, u64) {
    let s = read("/proc/stat");
    let nums: Vec<u64> = s
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .skip(1)
        .filter_map(|n| n.parse().ok())
        .collect();
    let idle = nums.get(3).copied().unwrap_or(0) + nums.get(4).copied().unwrap_or(0);
    (nums.iter().sum(), idle)
}

fn net_counters() -> HashMap<String, (u64, u64)> {
    read("/proc/net/dev")
        .lines()
        .skip(2)
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let v: Vec<u64> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            Some((name.trim().to_string(), (*v.first()?, *v.get(8)?)))
        })
        .collect()
}

fn battery() -> (Option<u32>, Option<String>) {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return (None, None) };
    for e in dir.flatten() {
        let p = e.path();
        if read(&format!("{}/type", p.display())) == "Battery" {
            let cap = read(&format!("{}/capacity", p.display())).parse().ok();
            let st = Some(read(&format!("{}/status", p.display()))).filter(|s| !s.is_empty());
            return (cap, st);
        }
    }
    (None, None)
}

fn temperature() -> Option<f64> {
    let dir = std::fs::read_dir("/sys/class/thermal").ok()?;
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("thermal_zone"))
        .filter_map(|e| read(&format!("{}/temp", e.path().display())).parse::<f64>().ok())
        .map(|t| t / 1000.0)
        .filter(|t| *t > 0.0 && *t < 150.0)
        .reduce(f64::max)
}

/// Every 2 s: sample the system, keep the result, push it to open pages.
pub async fn stats_task(app: AppState) {
    let mut last_cpu = cpu_times();
    let mut last_net = net_counters();
    let mut last_t = std::time::Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let cpu = cpu_times();
        let net = net_counters();
        let dt = last_t.elapsed().as_secs_f64().max(0.1);
        last_t = std::time::Instant::now();
        let busy = (cpu.0 - last_cpu.0).saturating_sub(cpu.1 - last_cpu.1) as f64;
        let total = (cpu.0 - last_cpu.0).max(1) as f64;
        last_cpu = cpu;

        let mut mem = HashMap::new();
        for l in read("/proc/meminfo").lines() {
            if let Some((k, v)) = l.split_once(':') {
                let kb: u64 = v.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
                mem.insert(k.to_string(), kb * 1024);
            }
        }
        let load: Vec<f64> = read("/proc/loadavg").split_whitespace().take(3).filter_map(|n| n.parse().ok()).collect();
        let uptime = read("/proc/uptime").split('.').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let mut ifaces = vec![];
        for name in ["wlan0", "wwan0", "usb0"] {
            if let (Some(now), Some(before)) = (net.get(name), last_net.get(name)) {
                ifaces.push(Iface {
                    name: name.into(),
                    rx_rate: now.0.saturating_sub(before.0) as f64 / dt,
                    tx_rate: now.1.saturating_sub(before.1) as f64 / dt,
                    rx_total: now.0,
                    tx_total: now.1,
                });
            }
        }
        last_net = net;
        let (bat, bat_st) = battery();
        let total_mem = *mem.get("MemTotal").unwrap_or(&0);
        let s = Stats {
            cpu: (busy / total * 100.0 * 10.0).round() / 10.0,
            mem_total: total_mem,
            mem_used: total_mem.saturating_sub(*mem.get("MemAvailable").unwrap_or(&0)),
            load: [load.first().copied().unwrap_or(0.0), load.get(1).copied().unwrap_or(0.0), load.get(2).copied().unwrap_or(0.0)],
            uptime,
            temp: temperature(),
            battery: bat,
            battery_status: bat_st,
            ifaces,
        };
        app.events.publish("stats", &s);
        app.cache.lock().unwrap().stats = Some(s);
    }
}

#[derive(Serialize)]
pub struct Overview {
    hostname: String,
    model: String,
    os: String,
    kernel: String,
    disk_total: u64,
    disk_free: u64,
    stats: Option<Stats>,
    unread: i64,
    dashboard_version: &'static str,
}

pub async fn overview(State(app): State<AppState>) -> ApiResult<Overview> {
    let os = read("/etc/os-release")
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .unwrap_or("Linux")
        .trim_matches('"')
        .to_string();
    let (mut disk_total, mut disk_free) = (0, 0);
    if let Ok(out) = util::run("df", &["-B1", "--output=size,avail", "/"]).await {
        let v: Vec<u64> = out.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|n| n.parse().ok()).collect();
        disk_total = v.first().copied().unwrap_or(0);
        disk_free = v.get(1).copied().unwrap_or(0);
    }
    let stats = app.cache.lock().unwrap().stats.clone();
    Ok(Json(Overview {
        hostname: hostname(),
        model: read("/proc/device-tree/model").trim_end_matches('\0').to_string(),
        os,
        kernel: read("/proc/sys/kernel/osrelease"),
        disk_total,
        disk_free,
        stats,
        unread: crate::sms::unread_count(&app).await,
        dashboard_version: env!("CARGO_PKG_VERSION"),
    }))
}

// ---------- services ----------

type UnitRow = (String, String, String, String, String, String, OwnedObjectPath, u32, String, OwnedObjectPath);

#[derive(Serialize)]
pub struct Service {
    name: String,
    description: String,
    active: String,
    sub: String,
    enabled: String,
}

fn valid_unit(name: &str) -> bool {
    name.ends_with(".service")
        && name.len() < 128
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@:\\".contains(c))
}

pub async fn unit_state(app: &AppState, name: &str) -> String {
    let rows: zbus::Result<Vec<UnitRow>> =
        dbus::call(&app.bus, SD, SD_PATH, SD_MGR, "ListUnitsByNames", &(vec![name],)).await;
    rows.ok()
        .and_then(|r| r.into_iter().next())
        .map(|r| r.3)
        .unwrap_or_else(|| "unknown".into())
}

fn set_unit_file_state(app: &AppState, name: &str, state: &str) {
    if let Some((_, map)) = app.cache.lock().unwrap().unit_files.as_mut() {
        map.insert(name.to_string(), state.to_string());
    }
}

pub async fn unit_action(app: &AppState, name: &str, action: &str) -> anyhow::Result<()> {
    if !valid_unit(name) {
        anyhow::bail!("Not a service name.");
    }
    let bus = &app.bus;
    match action {
        "start" | "stop" | "restart" => {
            let method = match action {
                "start" => "StartUnit",
                "stop" => "StopUnit",
                _ => "RestartUnit",
            };
            let _: OwnedObjectPath = dbus::call(bus, SD, SD_PATH, SD_MGR, method, &(name, "replace")).await?;
        }
        "enable" => {
            let _: (bool, Vec<(String, String, String)>) =
                dbus::call(bus, SD, SD_PATH, SD_MGR, "EnableUnitFiles", &(vec![name], false, false)).await?;
            dbus::call0(bus, SD, SD_PATH, SD_MGR, "Reload", &()).await?;
            set_unit_file_state(app, name, "enabled");
        }
        "disable" => {
            let _: Vec<(String, String, String)> =
                dbus::call(bus, SD, SD_PATH, SD_MGR, "DisableUnitFiles", &(vec![name], false)).await?;
            dbus::call0(bus, SD, SD_PATH, SD_MGR, "Reload", &()).await?;
            set_unit_file_state(app, name, "disabled");
        }
        _ => anyhow::bail!("Unknown action."),
    }
    Ok(())
}

pub async fn refresh_unit_files(app: &AppState) -> HashMap<String, String> {
    let files: Vec<(String, String)> = dbus::call(&app.bus, SD, SD_PATH, SD_MGR, "ListUnitFiles", &())
        .await
        .unwrap_or_default();
    let map: HashMap<String, String> = files
        .into_iter()
        .filter_map(|(p, s)| Some((p.rsplit('/').next()?.to_string(), s)))
        .collect();
    app.cache.lock().unwrap().unit_files = Some((std::time::Instant::now(), map.clone()));
    map
}

pub async fn services(State(app): State<AppState>) -> ApiResult<Vec<Service>> {
    let units: Vec<UnitRow> = dbus::call(&app.bus, SD, SD_PATH, SD_MGR, "ListUnits", &()).await?;
    // Unit file states: answer from the cache, refresh it in the background when old.
    let cached = app.cache.lock().unwrap().unit_files.clone();
    let enabled = match cached {
        Some((t, map)) => {
            if t.elapsed() > Duration::from_secs(120) {
                let a = app.clone();
                tokio::spawn(async move { refresh_unit_files(&a).await });
            }
            map
        }
        None => refresh_unit_files(&app).await,
    };
    let mut out: Vec<Service> = units
        .into_iter()
        .filter(|u| u.0.ends_with(".service") && u.2 != "not-found")
        .map(|u| Service {
            enabled: enabled.get(&u.0).cloned().unwrap_or_else(|| "static".into()),
            name: u.0,
            description: u.1,
            active: u.3,
            sub: u.4,
        })
        .collect();
    // Installed but not loaded (e.g. disabled and stopped) services too.
    for (name, state) in &enabled {
        if name.ends_with(".service") && !name.contains('@') && !out.iter().any(|s| &s.name == name) {
            out.push(Service {
                name: name.clone(),
                description: String::new(),
                active: "inactive".into(),
                sub: "dead".into(),
                enabled: state.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct Action {
    action: String,
}

pub async fn service_action(
    State(app): State<AppState>,
    Path(name): Path<String>,
    Json(a): Json<Action>,
) -> ApiResult<serde_json::Value> {
    unit_action(&app, &name, &a.action).await.map_err(|e| ApiError::bad(format!("{e:#}")))?;
    util::ok()
}

pub async fn service_logs(State(_app): State<AppState>, Path(name): Path<String>) -> ApiResult<serde_json::Value> {
    if !valid_unit(&name) {
        return Err(ApiError::bad("Not a service name."));
    }
    let out = util::run("journalctl", &["-u", &name, "-n", "300", "-o", "short-iso", "--no-pager", "-q"]).await?;
    Ok(Json(serde_json::json!({ "lines": out })))
}

pub async fn system_logs(State(_app): State<AppState>) -> ApiResult<serde_json::Value> {
    let out = util::run("journalctl", &["-b", "-n", "300", "-o", "short-iso", "--no-pager", "-q"]).await?;
    Ok(Json(serde_json::json!({ "lines": out })))
}

// ---------- power ----------

pub async fn power(State(app): State<AppState>, Path(what): Path<String>) -> ApiResult<serde_json::Value> {
    let method = match what.as_str() {
        "reboot" => "Reboot",
        "poweroff" => "PowerOff",
        _ => return Err(ApiError::bad("Unknown action.")),
    };
    let bus = app.bus.clone();
    // Answer first, then act, so the page gets its reply.
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = dbus::call0(
            &bus,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            method,
            &(false,),
        )
        .await;
    });
    util::ok()
}
