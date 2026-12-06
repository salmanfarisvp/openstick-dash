//! Mobile: modem status from ModemManager, VoLTE (IMS) state, mobile data on/off.

use crate::{
    dbus::{self, Props},
    util::{self, ApiError, ApiResult},
    AppState,
};
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::Duration};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

pub const MM: &str = "org.freedesktop.ModemManager1";
const MODEM: &str = "org.freedesktop.ModemManager1.Modem";
const GPP: &str = "org.freedesktop.ModemManager1.Modem.Modem3gpp";
const SIGNAL: &str = "org.freedesktop.ModemManager1.Modem.Signal";
const SIM: &str = "org.freedesktop.ModemManager1.Sim";

/// Object path of the first modem, if there is one.
pub async fn path(app: &AppState) -> Option<String> {
    type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;
    let objs: Objects = dbus::call(
        &app.bus,
        MM,
        "/org/freedesktop/ModemManager1",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        &(),
    )
    .await
    .ok()?;
    let mut paths: Vec<String> = objs.keys().map(|p| p.to_string()).collect();
    paths.sort();
    paths.into_iter().next()
}

fn state_name(s: i32) -> &'static str {
    match s {
        -1 => "failed",
        1 => "starting",
        2 => "SIM locked",
        3 => "off",
        4 => "turning off",
        5 => "turning on",
        6 => "on, no network",
        7 => "searching",
        8 => "registered",
        9 => "disconnecting",
        10 => "connecting",
        11 => "connected",
        _ => "unknown",
    }
}

fn tech_name(t: u32) -> String {
    let names = [
        (1 << 15, "5G"),
        (1 << 14, "4G LTE"),
        (1 << 9 | 1 << 8 | 1 << 7 | 1 << 6, "3G HSPA"),
        (1 << 5, "3G"),
        (1 << 4, "2G EDGE"),
        (1 << 3, "2G GPRS"),
        (1 << 1 | 1 << 2, "2G"),
    ];
    names
        .iter()
        .find(|(bit, _)| t & bit != 0)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| "none".into())
}

fn reg_name(r: u32) -> &'static str {
    match r {
        0 => "not registered",
        1 => "home network",
        2 => "searching",
        3 => "refused",
        5 => "roaming",
        _ => "unknown",
    }
}

#[derive(Serialize, Default)]
pub struct Lte {
    rsrp: Option<f64>,
    rsrq: Option<f64>,
    rssi: Option<f64>,
    snr: Option<f64>,
}

#[derive(Serialize, Default)]
pub struct Ims {
    /// None when the state couldn't be read.
    registered: Option<bool>,
    text: String,
    service: String,
}

#[derive(Serialize, Default)]
pub struct Data {
    connected: bool,
    connection: Option<String>,
    device: Option<String>,
    ipv4: Option<String>,
    ipv6: Option<String>,
    apn: Option<String>,
}

#[derive(Serialize, Default)]
pub struct ModemStatus {
    present: bool,
    state: String,
    signal: u32,
    tech: String,
    operator: Option<String>,
    operator_code: Option<String>,
    registration: String,
    own_number: Option<String>,
    manufacturer: Option<String>,
    model: Option<String>,
    revision: Option<String>,
    imei: Option<String>,
    sim_operator: Option<String>,
    iccid: Option<String>,
    imsi: Option<String>,
    lte: Lte,
    ims: Ims,
    data: Data,
}

/// IMS registration, read with qmicli over QRTR. Cached for 15 s; qmicli takes ~0.5 s.
pub async fn ims(app: &AppState) -> Ims {
    {
        let c = app.cache.lock().unwrap();
        if let Some((t, reg, text)) = &c.ims {
            if t.elapsed() < Duration::from_secs(15) {
                return Ims { registered: *reg, text: text.clone(), service: c.volte_service.clone() };
            }
        }
    }
    let out = util::run_timeout(
        "qmicli",
        &["-d", "qrtr://0", "--imsa-get-ims-registration-status"],
        Duration::from_secs(10),
    )
    .await;
    let (registered, text) = match out {
        Ok(s) => {
            let status = s
                .lines()
                .find(|l| l.trim_start().starts_with("Status:"))
                .and_then(|l| l.split('\'').nth(1))
                .unwrap_or("unknown")
                .to_string();
            (Some(status == "registered"), status)
        }
        Err(e) => (None, format!("{e:#}")),
    };
    let service = crate::system::unit_state(app, "openstick-volte.service").await;
    let mut c = app.cache.lock().unwrap();
    c.ims = Some((std::time::Instant::now(), registered, text.clone()));
    c.volte_service = service.clone();
    Ims { registered, text, service }
}

async fn data_status() -> Data {
    let mut d = Data::default();
    let Ok(out) = util::run("nmcli", &["-t", "-f", "NAME,TYPE,DEVICE", "connection", "show", "--active"]).await else {
        return d;
    };
    for line in out.lines() {
        let f = util::split_terse(line);
        if f.len() >= 3 && f[1] == "gsm" {
            d.connected = true;
            d.connection = Some(f[0].clone());
        }
    }
    let name = match &d.connection {
        Some(n) => n.clone(),
        None => {
            // Not active: still report the APN of the first mobile connection.
            if let Ok(all) = util::run("nmcli", &["-t", "-f", "NAME,TYPE", "connection", "show"]).await {
                if let Some(n) = all.lines().map(util::split_terse).find(|f| f.len() >= 2 && f[1] == "gsm") {
                    d.connection = Some(n[0].clone());
                }
            }
            match &d.connection {
                Some(n) => n.clone(),
                None => return d,
            }
        }
    };
    if let Ok(out) = util::run(
        "nmcli",
        &["-t", "-g", "gsm.apn,GENERAL.DEVICES,IP4.ADDRESS,IP6.ADDRESS", "connection", "show", "id", &name],
    )
    .await
    {
        let lines: Vec<&str> = out.lines().collect();
        d.apn = lines.first().map(|s| s.to_string()).filter(|s| !s.is_empty());
        d.device = lines.get(1).map(|s| s.to_string()).filter(|s| !s.is_empty());
        d.ipv4 = lines.get(2).map(|s| s.split(" | ").next().unwrap_or("").to_string()).filter(|s| !s.is_empty());
        d.ipv6 = lines
            .get(3)
            .map(|s| s.replace("\\:", ":"))
            .and_then(|s| s.split(" | ").find(|a| !a.starts_with("fe80")).map(String::from));
    }
    d
}

pub async fn status(State(app): State<AppState>) -> ApiResult<ModemStatus> {
    let (ims, data) = tokio::join!(ims(&app), data_status());
    let Some(m) = path(&app).await else {
        return Ok(Json(ModemStatus { state: "no modem".into(), ims, data, ..Default::default() }));
    };
    let p: Props = dbus::get_all(&app.bus, MM, &m, MODEM).await.unwrap_or_default();
    let g: Props = dbus::get_all(&app.bus, MM, &m, GPP).await.unwrap_or_default();
    let sig: Props = dbus::get_all(&app.bus, MM, &m, SIGNAL).await.unwrap_or_default();
    let sim_path = p.get("Sim").and_then(|v| match &**v {
        Value::ObjectPath(o) if o.as_str() != "/" => Some(o.to_string()),
        _ => None,
    });
    let sim: Props = match &sim_path {
        Some(s) => dbus::get_all(&app.bus, MM, s, SIM).await.unwrap_or_default(),
        None => Props::default(),
    };
    let lte = dbus::dict(&sig, "Lte");
    let signal = dbus::fields(&p, "SignalQuality")
        .first()
        .and_then(|v| u32::try_from(*v).ok())
        .unwrap_or(0);
    Ok(Json(ModemStatus {
        present: true,
        state: state_name(dbus::i32_(&p, "State").unwrap_or(0)).into(),
        signal,
        tech: tech_name(dbus::u32_(&p, "AccessTechnologies").unwrap_or(0)),
        operator: dbus::str_(&g, "OperatorName"),
        operator_code: dbus::str_(&g, "OperatorCode"),
        registration: reg_name(dbus::u32_(&g, "RegistrationState").unwrap_or(4)).into(),
        own_number: dbus::strings(&p, "OwnNumbers").into_iter().next(),
        manufacturer: dbus::str_(&p, "Manufacturer"),
        model: dbus::str_(&p, "Model"),
        revision: dbus::str_(&p, "Revision"),
        imei: dbus::str_(&g, "Imei").or_else(|| dbus::str_(&p, "EquipmentIdentifier")),
        sim_operator: dbus::str_(&sim, "OperatorName"),
        iccid: dbus::str_(&sim, "SimIdentifier"),
        imsi: dbus::str_(&sim, "Imsi"),
        lte: Lte {
            rsrp: dbus::f64_(&lte, "rsrp"),
            rsrq: dbus::f64_(&lte, "rsrq"),
            rssi: dbus::f64_(&lte, "rssi"),
            snr: dbus::f64_(&lte, "snr"),
        },
        ims,
        data,
    }))
}

/// Ask ModemManager to refresh detailed signal values every 10 s (needed for RSRP/SNR).
pub async fn setup_signal(app: &AppState) {
    if let Some(m) = path(app).await {
        let _ = dbus::call0(&app.bus, MM, &m, SIGNAL, "Setup", &(10u32,)).await;
    }
}

#[derive(Deserialize)]
pub struct DataReq {
    on: bool,
}

pub async fn set_data(State(app): State<AppState>, Json(req): Json<DataReq>) -> ApiResult<serde_json::Value> {
    let d = data_status().await;
    let name = d.connection.ok_or_else(|| ApiError::bad("There is no mobile data connection set up."))?;
    let action = if req.on { "up" } else { "down" };
    util::run_timeout("nmcli", &["connection", action, "id", &name], Duration::from_secs(90)).await?;
    app.events.publish("mobile", &serde_json::json!({ "data": req.on }));
    util::ok()
}

/// Re-run the VoLTE bring-up (openstick-volte.service). It restarts the modem when needed.
pub async fn restart_volte(State(app): State<AppState>) -> ApiResult<serde_json::Value> {
    crate::system::unit_action(&app, "openstick-volte.service", "restart").await?;
    app.cache.lock().unwrap().ims = None;
    util::ok()
}

#[derive(Deserialize)]
pub struct ApnReq {
    apn: String,
}

/// The saved mobile data connection (active or not).
async fn gsm_connection() -> Option<String> {
    let out = util::run("nmcli", &["-t", "-f", "NAME,TYPE", "connection", "show"]).await.ok()?;
    out.lines().map(util::split_terse).find(|f| f.len() >= 2 && f[1] == "gsm").map(|f| f[0].clone())
}

/// Set the APN. Creates the mobile data connection if there is none yet and connects it;
/// an existing connection keeps running and uses the new APN when it next connects.
pub async fn set_apn(State(app): State<AppState>, Json(r): Json<ApnReq>) -> ApiResult<serde_json::Value> {
    let apn = r.apn.trim();
    let ok = !apn.is_empty() && apn.len() <= 62 && apn.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
    if !ok {
        return Err(ApiError::bad("An APN is letters, digits, dots and dashes, like jionet or airtelgprs.com."));
    }
    let t = Duration::from_secs(90);
    match gsm_connection().await {
        Some(name) => {
            util::run_timeout("nmcli", &["connection", "modify", "id", &name, "gsm.apn", apn], t).await?;
        }
        None => {
            util::run_timeout(
                "nmcli",
                &[
                    "connection", "add", "type", "gsm", "ifname", "*", "con-name", "Mobile data", "gsm.apn", apn,
                    "connection.autoconnect", "yes", "ipv4.method", "auto", "ipv6.method", "auto",
                ],
                t,
            )
            .await?;
            util::run_timeout("nmcli", &["connection", "up", "id", "Mobile data"], t).await?;
        }
    }
    app.events.publish("mobile", &serde_json::json!({ "apn": apn }));
    util::ok()
}
