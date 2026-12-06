//! SMS: archive in SQLite, conversations, contacts, sending through ModemManager,
//! and live import of new messages (Messaging.Added signal).

use crate::{
    dbus::{self, Props},
    modem::{self, MM},
    util::{self, ApiError, ApiResult},
    AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::header,
    response::IntoResponse,
    Json,
};
use futures_util::StreamExt;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::Duration};
use zbus::zvariant::{OwnedObjectPath, Value};

const MSG_IFACE: &str = "org.freedesktop.ModemManager1.Modem.Messaging";
const SMS_IFACE: &str = "org.freedesktop.ModemManager1.Sms";

// ---------- numbers ----------

/// Canonical form used for grouping and contacts: "+<cc><number>" where we can tell.
pub fn normalize(raw: &str, cc: &str) -> String {
    let s: String = raw.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    if s.is_empty() {
        return raw.trim().to_string(); // alphanumeric senders like "JM-JIOINF"
    }
    if let Some(rest) = s.strip_prefix("00") {
        return format!("+{rest}");
    }
    if s.starts_with('+') {
        return s;
    }
    // National numbers: drop a trunk 0, add the country code when it looks like a mobile number.
    let national = s.strip_prefix('0').unwrap_or(&s);
    if national.len() == 10 {
        return format!("+{cc}{national}");
    }
    if s.len() == cc.len() + 10 && s.starts_with(cc) {
        return format!("+{s}");
    }
    s
}

fn country_code(app: &AppState) -> String {
    let db = app.db.lock().unwrap();
    crate::db::setting(&db, "country_code").unwrap_or_else(|| "91".into())
}

// ---------- archive ----------

fn key_for(pdu: u32, number: &str, ts: &str, text: &str) -> String {
    // FNV-1a 64: stable dedupe key for messages imported from the modem.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in format!("{pdu}|{number}|{ts}|{text}").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn parse_ts(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s)
        .or_else(|_| chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%z"))
        .map(|d| d.timestamp())
        .ok()
}

#[derive(Serialize, Clone, Debug)]
pub struct Message {
    pub id: i64,
    pub number: String,
    pub text: String,
    pub ts: i64,
    pub outgoing: bool,
    pub state: String,
    pub error: Option<String>,
    pub read: bool,
}

fn row_to_msg(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    Ok(Message {
        id: r.get(0)?,
        number: r.get(1)?,
        text: r.get(2)?,
        ts: r.get(3)?,
        outgoing: r.get::<_, i64>(4)? != 0,
        state: r.get(5)?,
        error: r.get(6)?,
        read: r.get::<_, i64>(7)? != 0,
    })
}

const MSG_COLS: &str = "id, number, text, ts, outgoing, state, error, read";

fn get_msg(app: &AppState, id: i64) -> Option<Message> {
    let db = app.db.lock().unwrap();
    db.query_row(&format!("SELECT {MSG_COLS} FROM messages WHERE id = ?1"), [id], row_to_msg)
        .optional()
        .ok()
        .flatten()
}

struct ModemSms {
    path: String,
    key: String,
    number: String,
    text: String,
    ts: Option<i64>,
    pdu: u32,
    state: u32,
}

async fn read_modem_sms(app: &AppState, path: &str) -> Option<ModemSms> {
    let p: Props = dbus::get_all(&app.bus, MM, path, SMS_IFACE).await.ok()?;
    let number = dbus::str_(&p, "Number").unwrap_or_default();
    let text = dbus::str_(&p, "Text").unwrap_or_default();
    let ts_raw = dbus::str_(&p, "Timestamp").unwrap_or_default();
    let pdu = dbus::u32_(&p, "PduType").unwrap_or(0);
    let state = dbus::u32_(&p, "State").unwrap_or(0);
    Some(ModemSms {
        path: path.to_string(),
        key: key_for(pdu, &number, &ts_raw, &text),
        ts: parse_ts(&ts_raw),
        number,
        text,
        pdu,
        state,
    })
}

async fn modem_messages(app: &AppState) -> Vec<ModemSms> {
    let Some(m) = modem::path(app).await else { return vec![] };
    let paths: Vec<OwnedObjectPath> = match dbus::call(&app.bus, MM, &m, MSG_IFACE, "List", &()).await {
        Ok(p) => p,
        Err(_) => return vec![],
    };
    let mut out = vec![];
    for p in paths {
        if let Some(s) = read_modem_sms(app, p.as_str()).await {
            out.push(s);
        }
    }
    out
}

/// Copy every finished message on the modem into the archive. New received ones are pushed live.
pub async fn sync(app: &AppState) {
    let cc = country_code(app);
    for s in modem_messages(app).await {
        // 2 = receiving, 4 = sending: not finished yet.
        if s.state == 2 || s.state == 4 || (s.text.is_empty() && s.number.is_empty()) {
            continue;
        }
        let outgoing = s.pdu == 2; // submit
        let state = match (outgoing, s.state) {
            (false, _) => "received",
            (true, 5) => "sent",
            (true, _) => "stored",
        };
        let number = normalize(&s.number, &cc);
        let ts = s.ts.unwrap_or_else(util::now);
        let inserted = {
            let db = app.db.lock().unwrap();
            db.execute(
                "INSERT OR IGNORE INTO messages(number, text, ts, outgoing, state, read, mm_key)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![number, s.text, ts, outgoing as i64, state, outgoing as i64, s.key],
            )
            .unwrap_or(0)
                > 0
        };
        if inserted {
            let id = app.db.lock().unwrap().last_insert_rowid();
            if let Some(msg) = get_msg(app, id) {
                app.events.publish("sms", &msg);
            }
        }
    }
}

/// Follow an outgoing message created by another program (e.g. the SMS bot), which may
/// delete it from the modem right after sending: archive it while it is still there.
async fn track_outgoing(app: AppState, path: String) {
    tokio::time::sleep(Duration::from_millis(800)).await;
    if app.cache.lock().unwrap().own_sms.contains(&path) {
        return; // sent from the dashboard: already archived by send()
    }
    let cc = country_code(&app);
    let mut id: Option<i64> = None;
    for _ in 0..180 {
        match read_modem_sms(&app, &path).await {
            Some(s) if s.pdu == 2 => {
                if id.is_none() && !s.text.is_empty() {
                    let db = app.db.lock().unwrap();
                    let n = db
                        .execute(
                            "INSERT OR IGNORE INTO messages(number, text, ts, outgoing, state, read, mm_key)
                             VALUES (?1, ?2, ?3, 1, 'sending', 1, ?4)",
                            params![normalize(&s.number, &cc), s.text, util::now(), s.key],
                        )
                        .unwrap_or(0);
                    if n == 0 {
                        return; // already archived
                    }
                    id = Some(db.last_insert_rowid());
                    drop(db);
                    if let Some(m) = get_msg(&app, id.unwrap()) {
                        app.events.publish("sms", &m);
                    }
                }
                if s.state == 5 {
                    break;
                }
            }
            Some(_) => return, // a received message: sync() handles those
            None => break,     // deleted by its sender, which only does that once it is done
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    if let Some(id) = id {
        let _ = app.db.lock().unwrap().execute("UPDATE messages SET state = 'sent' WHERE id = ?1 AND state = 'sending'", [id]);
        if let Some(m) = get_msg(&app, id) {
            app.events.publish("sms", &m);
        }
    }
}

/// Background task: import on start, on every Messaging.Added signal, and once a minute.
pub async fn watch(app: AppState) {
    sync(&app).await;
    loop {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(MSG_IFACE)
            .and_then(|b| b.member("Added"))
            .map(|b| b.build());
        let stream = match rule {
            Ok(rule) => zbus::MessageStream::for_match_rule(rule, &app.bus, Some(64)).await.ok(),
            Err(_) => None,
        };
        let Some(mut stream) = stream else {
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        };
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                m = stream.next() => {
                    let Some(Ok(m)) = m else { break };
                    let added = m.body().deserialize::<(OwnedObjectPath, bool)>().ok();
                    let app = app.clone();
                    match added {
                        Some((path, false)) => { tokio::spawn(track_outgoing(app, path.to_string())); }
                        _ => {
                            // Received. Multi-part messages finish arriving a little later.
                            tokio::spawn(async move {
                                for wait in [2, 8, 20] {
                                    tokio::time::sleep(Duration::from_secs(wait)).await;
                                    sync(&app).await;
                                }
                            });
                        }
                    }
                }
                _ = tick.tick() => sync(&app).await,
            }
        }
    }
}

async fn delete_on_modem(app: &AppState, key: &str) {
    let Some(m) = modem::path(app).await else { return };
    for s in modem_messages(app).await {
        if s.key == key {
            let path = zbus::zvariant::ObjectPath::try_from(s.path.as_str()).ok();
            if let Some(path) = path {
                let _ = dbus::call0(&app.bus, MM, &m, MSG_IFACE, "Delete", &(path,)).await;
            }
        }
    }
}

// ---------- sending ----------

#[derive(Deserialize)]
pub struct SendReq {
    number: String,
    text: String,
}

pub async fn send(State(app): State<AppState>, Json(req): Json<SendReq>) -> ApiResult<Message> {
    let text = req.text.trim_end().to_string();
    if text.is_empty() {
        return Err(ApiError::bad("The message is empty."));
    }
    let raw: String = req.number.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '(' && *c != ')').collect();
    if raw.len() < 3 || !raw.chars().all(|c| c.is_ascii_digit() || c == '+') {
        return Err(ApiError::bad("That isn't a valid phone number."));
    }
    let number = normalize(&raw, &country_code(&app));
    let id = {
        let db = app.db.lock().unwrap();
        db.execute(
            "INSERT INTO messages(number, text, ts, outgoing, state, read) VALUES (?1, ?2, ?3, 1, 'sending', 1)",
            params![number, text, util::now()],
        )?;
        db.last_insert_rowid()
    };
    if let Some(m) = get_msg(&app, id) {
        app.events.publish("sms", &m);
    }

    let result = send_via_modem(&app, &number, &text).await;
    {
        let db = app.db.lock().unwrap();
        match &result {
            Ok(()) => db.execute("UPDATE messages SET state = 'sent', ts = ?2 WHERE id = ?1", params![id, util::now()])?,
            Err(e) => db.execute(
                "UPDATE messages SET state = 'failed', error = ?2 WHERE id = ?1",
                params![id, explain_send_error(&format!("{e:#}"))],
            )?,
        };
    }
    let msg = get_msg(&app, id).ok_or_else(|| ApiError::not_found("message"))?;
    app.events.publish("sms", &msg);
    Ok(Json(msg))
}

async fn send_via_modem(app: &AppState, number: &str, text: &str) -> anyhow::Result<()> {
    let m = modem::path(app).await.ok_or_else(|| anyhow::anyhow!("No modem found."))?;
    let mut props: HashMap<&str, Value> = HashMap::new();
    props.insert("number", Value::from(number));
    props.insert("text", Value::from(text));
    let path: OwnedObjectPath = dbus::call(&app.bus, MM, &m, MSG_IFACE, "Create", &(props,)).await?;
    app.cache.lock().unwrap().own_sms.insert(path.to_string());
    let send = dbus::call0(&app.bus, MM, path.as_str(), SMS_IFACE, "Send", &());
    let res = tokio::time::timeout(Duration::from_secs(120), send).await;
    // The archive has it now; don't fill the modem's small store with sent copies.
    let _ = dbus::call0(&app.bus, MM, &m, MSG_IFACE, "Delete", &(path.clone(),)).await;
    match res {
        Ok(r) => Ok(r?),
        Err(_) => anyhow::bail!("The modem didn't answer in time."),
    }
}

fn explain_send_error(e: &str) -> String {
    if e.contains("WmsMessageDeliveryFailure") || e.contains("NetworkReject") || e.contains("ImsNotRegistered") {
        "The network refused it. On Jio, texts need VoLTE (IMS) to be registered: check Mobile → VoLTE.".into()
    } else if e.contains("InvalidNumber") || e.contains("InvalidArgs") {
        "The number isn't valid. Use the full number with country code.".into()
    } else {
        util::clean_error(e)
    }
}

// ---------- conversations ----------

#[derive(Serialize)]
pub struct Thread {
    number: String,
    name: Option<String>,
    last_text: String,
    last_ts: i64,
    last_outgoing: bool,
    last_state: String,
    unread: i64,
    count: i64,
}

pub async fn threads(State(app): State<AppState>) -> ApiResult<Vec<Thread>> {
    let db = app.db.lock().unwrap();
    let mut st = db.prepare(
        "SELECT m.number, c.name, m.text, m.ts, m.outgoing, m.state,
                (SELECT COUNT(*) FROM messages u WHERE u.number = m.number AND u.read = 0),
                (SELECT COUNT(*) FROM messages a WHERE a.number = m.number)
         FROM messages m
         LEFT JOIN contacts c ON c.number = m.number
         WHERE m.id = (SELECT id FROM messages x WHERE x.number = m.number ORDER BY ts DESC, id DESC LIMIT 1)
         ORDER BY m.ts DESC",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok(Thread {
                number: r.get(0)?,
                name: r.get(1)?,
                last_text: r.get(2)?,
                last_ts: r.get(3)?,
                last_outgoing: r.get::<_, i64>(4)? != 0,
                last_state: r.get(5)?,
                unread: r.get(6)?,
                count: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

pub async fn thread(State(app): State<AppState>, Path(number): Path<String>) -> ApiResult<Vec<Message>> {
    let db = app.db.lock().unwrap();
    let mut st = db.prepare(&format!("SELECT {MSG_COLS} FROM messages WHERE number = ?1 ORDER BY ts, id"))?;
    let rows = st.query_map([number], row_to_msg)?.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

pub async fn mark_read(State(app): State<AppState>, Path(number): Path<String>) -> ApiResult<serde_json::Value> {
    app.db
        .lock()
        .unwrap()
        .execute("UPDATE messages SET read = 1 WHERE number = ?1", [&number])?;
    app.events.publish("sms_read", &number);
    util::ok()
}

pub async fn unread_count(app: &AppState) -> i64 {
    app.db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM messages WHERE read = 0", [], |r| r.get(0))
        .unwrap_or(0)
}

pub async fn delete_message(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<serde_json::Value> {
    let key: Option<String> = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT mm_key FROM messages WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .flatten();
    if let Some(k) = key {
        delete_on_modem(&app, &k).await;
    }
    app.db.lock().unwrap().execute("DELETE FROM messages WHERE id = ?1", [id])?;
    app.events.publish("sms_deleted", &id);
    util::ok()
}

pub async fn delete_thread(State(app): State<AppState>, Path(number): Path<String>) -> ApiResult<serde_json::Value> {
    let keys: Vec<String> = {
        let db = app.db.lock().unwrap();
        let mut st = db.prepare("SELECT mm_key FROM messages WHERE number = ?1 AND mm_key IS NOT NULL")?;
        let k = st.query_map([&number], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        k
    };
    for k in keys {
        delete_on_modem(&app, &k).await;
    }
    app.db.lock().unwrap().execute("DELETE FROM messages WHERE number = ?1", [&number])?;
    app.events.publish("sms_thread_deleted", &number);
    util::ok()
}

#[derive(Serialize)]
pub struct Storage {
    on_modem: usize,
    archived: i64,
}

pub async fn storage(State(app): State<AppState>) -> ApiResult<Storage> {
    let on_modem = modem_messages(&app).await.len();
    let archived = app.db.lock().unwrap().query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?;
    Ok(Json(Storage { on_modem, archived }))
}

/// Remove messages from the modem's own store once they are safely in the archive.
pub async fn clean_modem(State(app): State<AppState>) -> ApiResult<serde_json::Value> {
    sync(&app).await;
    let Some(m) = modem::path(&app).await else { return Err(ApiError::bad("No modem found.")) };
    let mut removed = 0;
    for s in modem_messages(&app).await {
        let archived: bool = app
            .db
            .lock()
            .unwrap()
            .query_row("SELECT 1 FROM messages WHERE mm_key = ?1", [&s.key], |_| Ok(()))
            .optional()?
            .is_some();
        if archived && s.state != 2 {
            if let Ok(p) = zbus::zvariant::ObjectPath::try_from(s.path.as_str()) {
                if dbus::call0(&app.bus, MM, &m, MSG_IFACE, "Delete", &(p,)).await.is_ok() {
                    removed += 1;
                }
            }
        }
    }
    Ok(Json(serde_json::json!({ "removed": removed })))
}

// ---------- contacts ----------

#[derive(Serialize, Deserialize, Clone)]
pub struct Contact {
    #[serde(default)]
    id: i64,
    name: String,
    number: String,
    #[serde(default)]
    note: String,
}

pub async fn contacts(State(app): State<AppState>) -> ApiResult<Vec<Contact>> {
    let db = app.db.lock().unwrap();
    let mut st = db.prepare("SELECT id, name, number, note FROM contacts ORDER BY name COLLATE NOCASE")?;
    let rows = st
        .query_map([], |r| Ok(Contact { id: r.get(0)?, name: r.get(1)?, number: r.get(2)?, note: r.get(3)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

fn check_contact(app: &AppState, c: &mut Contact) -> Result<(), ApiError> {
    c.name = c.name.trim().to_string();
    if c.name.is_empty() {
        return Err(ApiError::bad("Give the contact a name."));
    }
    c.number = normalize(&c.number, &country_code(app));
    if c.number.len() < 3 {
        return Err(ApiError::bad("Give the contact a number."));
    }
    Ok(())
}

fn conflict(e: rusqlite::Error) -> ApiError {
    if e.to_string().contains("UNIQUE") {
        ApiError::bad("Another contact already has that number.")
    } else {
        e.into()
    }
}

pub async fn add_contact(State(app): State<AppState>, Json(mut c): Json<Contact>) -> ApiResult<Contact> {
    check_contact(&app, &mut c)?;
    let db = app.db.lock().unwrap();
    db.execute("INSERT INTO contacts(name, number, note) VALUES (?1, ?2, ?3)", params![c.name, c.number, c.note])
        .map_err(conflict)?;
    c.id = db.last_insert_rowid();
    Ok(Json(c))
}

pub async fn update_contact(State(app): State<AppState>, Path(id): Path<i64>, Json(mut c): Json<Contact>) -> ApiResult<Contact> {
    check_contact(&app, &mut c)?;
    c.id = id;
    app.db
        .lock()
        .unwrap()
        .execute("UPDATE contacts SET name = ?2, number = ?3, note = ?4 WHERE id = ?1", params![id, c.name, c.number, c.note])
        .map_err(conflict)?;
    Ok(Json(c))
}

pub async fn delete_contact(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<serde_json::Value> {
    app.db.lock().unwrap().execute("DELETE FROM contacts WHERE id = ?1", [id])?;
    util::ok()
}

/// Import a vCard file (FN + TEL lines). Existing numbers keep their contact.
pub async fn import_vcf(State(app): State<AppState>, body: String) -> ApiResult<serde_json::Value> {
    let cc = country_code(&app);
    let (mut added, mut skipped) = (0, 0);
    let mut name = String::new();
    let mut tels: Vec<String> = vec![];
    // Unfold continuation lines first.
    let text = body.replace("\r\n ", "").replace("\n ", "");
    let db = app.db.lock().unwrap();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let (k, v) = match line.split_once(':') {
            Some(kv) => kv,
            None => continue,
        };
        let key = k.split(';').next().unwrap_or("").to_ascii_uppercase();
        match key.as_str() {
            "BEGIN" => {
                name.clear();
                tels.clear();
            }
            "FN" => name = v.trim().to_string(),
            "TEL" => tels.push(v.trim().to_string()),
            "END" => {
                for (i, t) in tels.iter().enumerate() {
                    let n = normalize(t, &cc);
                    let label = if tels.len() > 1 { format!("{name} ({})", i + 1) } else { name.clone() };
                    if name.is_empty() || n.len() < 3 {
                        skipped += 1;
                        continue;
                    }
                    match db.execute("INSERT OR IGNORE INTO contacts(name, number) VALUES (?1, ?2)", params![label, n]) {
                        Ok(1) => added += 1,
                        _ => skipped += 1,
                    }
                }
            }
            _ => {}
        }
    }
    Ok(Json(serde_json::json!({ "added": added, "skipped": skipped })))
}

pub async fn export_vcf(State(app): State<AppState>) -> impl IntoResponse {
    let mut out = String::new();
    if let Ok(db) = app.db.lock() {
        if let Ok(mut st) = db.prepare("SELECT name, number FROM contacts ORDER BY name") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (name, number) in rows.flatten() {
                    out.push_str(&format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nTEL;TYPE=CELL:{number}\r\nEND:VCARD\r\n"));
                }
            }
        }
    }
    (
        [
            (header::CONTENT_TYPE, "text/vcard; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"openstick-contacts.vcf\""),
        ],
        out,
    )
}

#[derive(Deserialize)]
pub struct SearchQ {
    q: String,
}

pub async fn search(State(app): State<AppState>, Query(q): Query<SearchQ>) -> ApiResult<Vec<Message>> {
    let db = app.db.lock().unwrap();
    let mut st = db.prepare(&format!(
        "SELECT {MSG_COLS} FROM messages WHERE text LIKE ?1 OR number LIKE ?1 ORDER BY ts DESC LIMIT 100"
    ))?;
    let pat = format!("%{}%", q.q.replace('%', ""));
    let rows = st.query_map([pat], row_to_msg)?.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}
