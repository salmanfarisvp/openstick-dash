//! Wi-Fi client and hotspot, through nmcli (NetworkManager's own tool; arguments are passed
//! as separate argv entries, never through a shell).

use crate::{
    dbus,
    util::{self, split_terse, ApiError, ApiResult},
    AppState,
};
use std::collections::HashMap;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Serialize)]
pub struct WifiConn {
    name: String,
    ssid: String,
    hotspot: bool,
    autoconnect: bool,
    active: bool,
}

#[derive(Serialize)]
pub struct WifiStatus {
    radio: bool,
    device: Option<String>,
    state: String,
    current: Option<String>,
    ipv4: Option<String>,
    signal: Option<u32>,
    connections: Vec<WifiConn>,
}

async fn nm(args: &[&str]) -> anyhow::Result<String> {
    util::run_timeout("nmcli", args, Duration::from_secs(60)).await
}

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";

fn ssid_of(v: Option<&OwnedValue>) -> String {
    match v.map(|v| &**v) {
        Some(Value::Array(a)) => {
            let b: Vec<u8> = a.iter().filter_map(|x| if let Value::U8(b) = x { Some(*b) } else { None }).collect();
            String::from_utf8_lossy(&b).into_owned()
        }
        _ => String::new(),
    }
}

fn dev_state(s: u32) -> &'static str {
    match s {
        100 => "connected",
        110 => "disconnecting",
        40..=90 => "connecting",
        30 => "disconnected",
        20 => "unavailable",
        _ => "unknown",
    }
}

/// Wi-Fi status straight from NetworkManager over D-Bus (nmcli takes ~0.1–0.4 s per call here).
pub async fn status(State(app): State<AppState>) -> ApiResult<WifiStatus> {
    let bus = &app.bus;
    let nm_props = dbus::get_all(bus, NM, NM_PATH, NM).await?;
    let radio = nm_props.get("WirelessEnabled").and_then(|v| bool::try_from(&**v).ok()).unwrap_or(false);
    let active_paths = dbus::strings(&nm_props, "ActiveConnections");

    let mut device = None;
    let mut state = "unavailable".to_string();
    let mut current = None;
    let mut ipv4 = None;
    let mut signal = None;
    let devices: Vec<OwnedObjectPath> = dbus::call(bus, NM, NM_PATH, NM, "GetDevices", &()).await?;
    for d in devices {
        let p = dbus::get_all(bus, NM, d.as_str(), "org.freedesktop.NetworkManager.Device").await.unwrap_or_default();
        if dbus::u32_(&p, "DeviceType") != Some(2) {
            continue;
        }
        device = dbus::str_(&p, "Interface");
        state = dev_state(dbus::u32_(&p, "State").unwrap_or(0)).to_string();
        if let Some(ac) = obj(&p, "ActiveConnection") {
            let a = dbus::get_all(bus, NM, &ac, "org.freedesktop.NetworkManager.Connection.Active").await.unwrap_or_default();
            current = dbus::str_(&a, "Id");
        }
        if let Some(ip) = obj(&p, "Ip4Config") {
            let c = dbus::get_all(bus, NM, &ip, "org.freedesktop.NetworkManager.IP4Config").await.unwrap_or_default();
            ipv4 = first_address(&c);
        }
        let w = dbus::get_all(bus, NM, d.as_str(), "org.freedesktop.NetworkManager.Device.Wireless").await.unwrap_or_default();
        if let Some(ap) = obj(&w, "ActiveAccessPoint") {
            let a = dbus::get_all(bus, NM, &ap, "org.freedesktop.NetworkManager.AccessPoint").await.unwrap_or_default();
            signal = a.get("Strength").and_then(|v| u8::try_from(&**v).ok()).map(u32::from);
        }
        break;
    }

    // Which saved connections are active right now.
    let mut active_settings = std::collections::HashSet::new();
    for a in &active_paths {
        let p = dbus::get_all(bus, NM, a, "org.freedesktop.NetworkManager.Connection.Active").await.unwrap_or_default();
        if let Some(c) = obj(&p, "Connection") {
            active_settings.insert(c);
        }
    }
    let settings_path = "/org/freedesktop/NetworkManager/Settings";
    let conns: Vec<OwnedObjectPath> =
        dbus::call(bus, NM, settings_path, "org.freedesktop.NetworkManager.Settings", "ListConnections", &()).await?;
    let mut connections = vec![];
    for c in conns {
        let st: HashMap<String, HashMap<String, OwnedValue>> =
            match dbus::call(bus, NM, c.as_str(), "org.freedesktop.NetworkManager.Settings.Connection", "GetSettings", &()).await {
                Ok(s) => s,
                Err(_) => continue,
            };
        let Some(con) = st.get("connection") else { continue };
        if dbus::str_(con, "type").as_deref() != Some("802-11-wireless") {
            continue;
        }
        let wifi = st.get("802-11-wireless");
        let mode = wifi.and_then(|w| dbus::str_(w, "mode")).unwrap_or_default();
        connections.push(WifiConn {
            name: dbus::str_(con, "id").unwrap_or_default(),
            ssid: ssid_of(wifi.and_then(|w| w.get("ssid"))),
            hotspot: mode == "ap",
            autoconnect: con.get("autoconnect").and_then(|v| bool::try_from(&**v).ok()).unwrap_or(true),
            active: active_settings.contains(c.as_str()),
        });
    }
    connections.sort_by(|a, b| b.active.cmp(&a.active).then(a.name.cmp(&b.name)));
    Ok(Json(WifiStatus { radio, device, state, current, ipv4, signal, connections }))
}

/// An object-path property, or None when it is "/".
fn obj(p: &dbus::Props, k: &str) -> Option<String> {
    match p.get(k).map(|v| &**v) {
        Some(Value::ObjectPath(o)) if o.as_str() != "/" => Some(o.to_string()),
        _ => None,
    }
}

fn first_address(c: &dbus::Props) -> Option<String> {
    let Some(Value::Array(a)) = c.get("AddressData").map(|v| &**v) else { return None };
    let first = a.iter().next()?;
    let map = HashMap::<String, OwnedValue>::try_from(first.try_clone().ok()?).ok()?;
    let addr = dbus::str_(&map, "address")?;
    let prefix = dbus::u32_(&map, "prefix").unwrap_or(0);
    Some(format!("{addr}/{prefix}"))
}

#[derive(Serialize)]
pub struct Network {
    ssid: String,
    signal: u32,
    security: String,
    channel: String,
    in_use: bool,
}

pub async fn scan(State(_app): State<AppState>) -> ApiResult<Vec<Network>> {
    let out = nm(&["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY,CHAN", "device", "wifi", "list", "--rescan", "yes"]).await?;
    let mut nets: Vec<Network> = vec![];
    for f in out.lines().map(split_terse) {
        if f.len() < 5 || f[1].is_empty() {
            continue;
        }
        let n = Network {
            in_use: f[0] == "*",
            ssid: f[1].clone(),
            signal: f[2].parse().unwrap_or(0),
            security: f[3].clone(),
            channel: f[4].clone(),
        };
        // One entry per name: keep the strongest.
        match nets.iter_mut().find(|x| x.ssid == n.ssid) {
            Some(x) if x.signal < n.signal => *x = n,
            Some(_) => {}
            None => nets.push(n),
        }
    }
    nets.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    Ok(Json(nets))
}

#[derive(Deserialize)]
pub struct ConnectReq {
    ssid: String,
    #[serde(default)]
    password: String,
}

pub async fn connect(State(_app): State<AppState>, Json(r): Json<ConnectReq>) -> ApiResult<serde_json::Value> {
    if r.ssid.is_empty() || r.ssid.starts_with('-') {
        return Err(ApiError::bad("That network name can't be used."));
    }
    let mut args = vec!["device", "wifi", "connect", r.ssid.as_str()];
    if !r.password.is_empty() {
        args.extend(["password", r.password.as_str()]);
    }
    nm(&args).await?;
    util::ok()
}

#[derive(Deserialize)]
pub struct ConnAction {
    action: String,
    #[serde(default)]
    autoconnect: Option<bool>,
}

/// up / down / delete / autoconnect on a saved connection.
pub async fn conn_action(
    State(_app): State<AppState>,
    Path(name): Path<String>,
    Json(r): Json<ConnAction>,
) -> ApiResult<serde_json::Value> {
    match r.action.as_str() {
        "up" | "down" | "delete" => {
            nm(&["connection", &r.action, "id", &name]).await?;
        }
        "autoconnect" => {
            let v = if r.autoconnect.unwrap_or(false) { "yes" } else { "no" };
            nm(&["connection", "modify", "id", &name, "connection.autoconnect", v]).await?;
        }
        _ => return Err(ApiError::bad("Unknown action.")),
    }
    util::ok()
}

#[derive(Deserialize)]
pub struct HotspotReq {
    name: String,
    #[serde(default)]
    ssid: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

pub async fn hotspot_settings(State(_app): State<AppState>, Json(r): Json<HotspotReq>) -> ApiResult<serde_json::Value> {
    let mut args: Vec<String> = vec!["connection".into(), "modify".into(), "id".into(), r.name.clone()];
    if let Some(s) = r.ssid.filter(|s| !s.trim().is_empty()) {
        args.extend(["802-11-wireless.ssid".into(), s.trim().into()]);
    }
    if let Some(p) = r.password.filter(|p| !p.is_empty()) {
        if p.len() < 8 || p.len() > 63 {
            return Err(ApiError::bad("The password needs 8 to 63 characters."));
        }
        args.extend(["wifi-sec.key-mgmt".into(), "wpa-psk".into(), "wifi-sec.psk".into(), p]);
    }
    if args.len() == 4 {
        return Err(ApiError::bad("Nothing to change."));
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    nm(&refs).await?;
    util::ok()
}
