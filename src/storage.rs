//! External drives (USB sticks, SSDs, hard disks) and Samba file sharing.
//!
//! The dashboard runs unprivileged, so everything that needs root (mounting, formatting,
//! writing smb.conf, Samba passwords, the USB port mode) is done by a small root helper,
//! `openstick-dash storage-apply`, run as `openstick-dash-storage.service` (see helper.rs).
//!
//! The dashboard writes the wanted state to `<data>/storage/config.json`, an optional one-off
//! request to `op.json`, starts the service and reads `result.json`. The helper also runs at
//! boot and whenever a USB drive is plugged in or out (udev rule), so remembered drives
//! mount by themselves.

use crate::{
    system,
    util::{self, ApiError, ApiResult},
    AppState,
};
use axum::{extract::State, Json};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

pub const UNIT: &str = "openstick-dash-storage.service";
pub const MOUNT_ROOT: &str = "/srv/storage";

// ---------- shared with the helper ----------

/// A drive the user has added, by filesystem UUID.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct DiskCfg {
    pub uuid: String,
    pub name: String,
    pub mount: bool,
    pub share: bool,
    pub readonly: bool,
    pub timemachine: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct StorageCfg {
    /// The account that owns files on the drives and signs in to the shares.
    pub owner: String,
    /// Put the USB port in host mode at boot, so drives work without the dashboard.
    pub usb_host: bool,
    /// Samba file sharing on or off.
    pub samba: bool,
    pub disks: Vec<DiskCfg>,
}

/// One-off requests for the helper.
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Format { device: String, label: String },
    Password { password: String },
    UsbRole { host: bool },
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HelperResult {
    pub ok: bool,
    pub message: String,
    /// UUID of a freshly formatted filesystem.
    pub uuid: Option<String>,
}

/// Facts only root can read, refreshed on every helper run.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HelperState {
    pub samba_users: Vec<String>,
    /// Per-drive problems from the last run (UUID → message).
    pub errors: HashMap<String, String>,
    pub time: i64,
}

pub fn valid_uuid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A drive or share name: letters, digits, space, - and _, 1–32 characters.
pub fn clean_name(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.chars().count() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || " -_".contains(c)))
        .then(|| s.to_string())
}

/// Folder name under /srv/storage for a drive name.
pub fn slug(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "drive".into() } else { s }
}

/// Samba share name for a drive name (no spaces, keeps the case).
pub fn share_name(name: &str) -> String {
    name.trim().replace(' ', "-")
}

pub fn mount_path(d: &DiskCfg) -> PathBuf {
    Path::new(MOUNT_ROOT).join(slug(&d.name))
}

/// Filesystems the stick can mount and share. NTFS needs the ntfs-3g package.
pub fn supported(fstype: &str) -> bool {
    matches!(fstype, "ext4" | "ext3" | "ext2" | "btrfs" | "f2fs" | "vfat" | "exfat")
        || (fstype == "ntfs" && Path::new("/usr/bin/ntfs-3g").exists())
}

/// Filesystems that keep Unix owners and extended attributes (macOS metadata, Time Machine).
pub fn unix_fs(fstype: &str) -> bool {
    matches!(fstype, "ext4" | "ext3" | "ext2" | "btrfs" | "f2fs")
}

// ---------- lsblk ----------

fn num<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.parse().ok(),
        _ => None,
    })
}

#[derive(Deserialize, Clone, Default, Debug)]
pub struct Blk {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default, deserialize_with = "num")]
    pub size: Option<u64>,
    #[serde(rename = "type", default)]
    pub kind: String,
    pub fstype: Option<String>,
    pub label: Option<String>,
    pub uuid: Option<String>,
    pub mountpoint: Option<String>,
    pub model: Option<String>,
    pub vendor: Option<String>,
    pub tran: Option<String>,
    #[serde(default, deserialize_with = "num")]
    pub fsavail: Option<u64>,
    #[serde(default, deserialize_with = "num")]
    pub fsused: Option<u64>,
    #[serde(default)]
    pub children: Vec<Blk>,
}

impl Blk {
    /// Partitions, or the disk itself when it holds a filesystem directly (or nothing yet).
    pub fn volumes(&self) -> Vec<&Blk> {
        let parts: Vec<&Blk> = self.children.iter().filter(|c| c.kind == "part").collect();
        if parts.is_empty() { vec![self] } else { parts }
    }
}

#[derive(Deserialize)]
struct LsblkOut {
    blockdevices: Vec<Blk>,
}

pub const LSBLK_ARGS: &[&str] =
    &["-J", "-b", "-o", "NAME,PATH,SIZE,TYPE,FSTYPE,LABEL,UUID,MOUNTPOINT,MODEL,VENDOR,TRAN,FSAVAIL,FSUSED"];

pub fn parse_lsblk(out: &str) -> anyhow::Result<Vec<Blk>> {
    Ok(serde_json::from_str::<LsblkOut>(out)?.blockdevices)
}

/// USB drives only: never the stick's own flash. Loop devices count when OSD_STORAGE_LOOP=1
/// (for testing without a drive).
pub fn external(devs: Vec<Blk>) -> Vec<Blk> {
    let loop_ok = std::env::var("OSD_STORAGE_LOOP").as_deref() == Ok("1");
    devs.into_iter()
        .filter(|d| {
            (d.kind == "disk" && d.tran.as_deref() == Some("usb"))
                || (loop_ok && d.kind == "loop" && d.size.unwrap_or(0) > 0)
        })
        .collect()
}

// ---------- files ----------

pub fn read_json<T: for<'de> Deserialize<'de>>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// Write JSON atomically (temp file, then rename).
pub fn write_json<T: Serialize>(p: &Path, v: &T, mode: u32) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = p.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(v)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, p)?;
    Ok(())
}

fn dir(app: &AppState) -> PathBuf {
    app.cfg.data_dir.join("storage")
}

fn load_cfg(app: &AppState) -> StorageCfg {
    let mut c: StorageCfg = read_json(&dir(app).join("config.json")).unwrap_or_default();
    if c.owner.is_empty() {
        c.owner = app.cfg.users.first().cloned().unwrap_or_else(|| "user".into());
    }
    c
}

fn save_cfg(app: &AppState, c: &StorageCfg) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir(app))?;
    write_json(&dir(app).join("config.json"), c, 0o644)
}

/// Run the root helper, optionally with a one-off request, and wait for its answer.
async fn run_helper(app: &AppState, op: Option<Op>) -> anyhow::Result<HelperResult> {
    let _g = app.storage_lock.lock().await;
    let d = dir(app);
    std::fs::create_dir_all(&d)?;
    let (op_file, result) = (d.join("op.json"), d.join("result.json"));
    let _ = std::fs::remove_file(&result);
    if let Some(op) = &op {
        write_json(&op_file, op, 0o600)?;
    }
    let mut outcome = Err(anyhow::anyhow!("The storage helper didn't answer."));
    // A run started by udev can be in progress; then systemctl joins it and our request
    // is still waiting, so start once more.
    for _ in 0..2 {
        let r = util::run_timeout("systemctl", &["start", UNIT], Duration::from_secs(900)).await;
        if let Some(res) = read_json::<HelperResult>(&result) {
            outcome = if res.ok { Ok(res) } else { Err(anyhow::anyhow!("{}", res.message)) };
            break;
        }
        if let Err(e) = r {
            outcome = Err(anyhow::anyhow!("The storage helper failed: {e}"));
            break;
        }
    }
    let _ = std::fs::remove_file(&op_file);
    app.events.publish("storage", &serde_json::json!({}));
    outcome
}

/// Apply the config; report a problem with one drive as an error.
async fn apply(app: &AppState, uuid: Option<&str>) -> anyhow::Result<()> {
    run_helper(app, None).await?;
    if let Some(u) = uuid {
        let st: HelperState = read_json(&dir(app).join("state.json")).unwrap_or_default();
        if let Some(e) = st.errors.get(u) {
            anyhow::bail!("{e}");
        }
    }
    Ok(())
}

// ---------- API ----------

#[derive(Serialize)]
struct Volume {
    path: String,
    uuid: Option<String>,
    fstype: Option<String>,
    label: Option<String>,
    size: Option<u64>,
    mountpoint: Option<String>,
    avail: Option<u64>,
    used: Option<u64>,
    supported: bool,
    unix: bool,
    cfg: Option<DiskCfg>,
    share: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct Drive {
    path: String,
    name: String,
    model: String,
    size: Option<u64>,
    volumes: Vec<Volume>,
}

#[derive(Serialize)]
pub struct StorageStatus {
    usb_role: Option<String>,
    usb_host_at_boot: bool,
    owner: String,
    drives: Vec<Drive>,
    /// Remembered drives that aren't plugged in.
    missing: Vec<DiskCfg>,
    samba: SambaStatus,
    helper_installed: bool,
}

#[derive(Serialize)]
struct SambaStatus {
    installed: bool,
    enabled: bool,
    active: bool,
    password_set: bool,
    discovery: bool,
}

pub fn usb_role() -> Option<String> {
    let entry = std::fs::read_dir("/sys/class/usb_role").ok()?.flatten().next()?;
    let r = std::fs::read_to_string(entry.path().join("role")).ok()?;
    Some(r.trim().to_string())
}

pub async fn status(State(app): State<AppState>) -> ApiResult<StorageStatus> {
    let cfg = load_cfg(&app);
    let st: HelperState = read_json(&dir(&app).join("state.json")).unwrap_or_default();
    let devs = external(parse_lsblk(&util::run("lsblk", LSBLK_ARGS).await?)?);

    let mut seen = vec![];
    let drives = devs
        .iter()
        .map(|d| {
            let model = [d.vendor.as_deref(), d.model.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let volumes = d
                .volumes()
                .into_iter()
                .map(|v| {
                    let c = v.uuid.as_ref().and_then(|u| cfg.disks.iter().find(|x| &x.uuid == u)).cloned();
                    if let Some(c) = &c {
                        seen.push(c.uuid.clone());
                    }
                    let fs = v.fstype.clone().unwrap_or_default();
                    let shared = cfg.samba
                        && c.as_ref().is_some_and(|c| c.share && c.mount)
                        && v.mountpoint.as_deref().is_some_and(|m| m.starts_with(MOUNT_ROOT));
                    Volume {
                        path: v.path.clone(),
                        uuid: v.uuid.clone(),
                        fstype: v.fstype.clone(),
                        label: v.label.clone(),
                        size: v.size,
                        mountpoint: v.mountpoint.clone(),
                        avail: v.fsavail,
                        used: v.fsused,
                        supported: supported(&fs),
                        unix: unix_fs(&fs),
                        share: if shared { c.as_ref().map(|c| share_name(&c.name)) } else { None },
                        error: v.uuid.as_ref().and_then(|u| st.errors.get(u).cloned()),
                        cfg: c,
                    }
                })
                .collect();
            Drive { path: d.path.clone(), name: d.name.clone(), model, size: d.size, volumes }
        })
        .collect();
    let missing = cfg.disks.iter().filter(|c| !seen.contains(&c.uuid)).cloned().collect();

    let installed = Path::new("/usr/sbin/smbd").exists();
    let active = installed && system::unit_state(&app, "smbd.service").await == "active";
    let discovery = system::unit_state(&app, "avahi-daemon.service").await == "active";
    Ok(Json(StorageStatus {
        usb_role: usb_role(),
        usb_host_at_boot: cfg.usb_host,
        samba: SambaStatus {
            installed,
            enabled: cfg.samba,
            active,
            password_set: st.samba_users.contains(&cfg.owner),
            discovery,
        },
        owner: cfg.owner,
        drives,
        missing,
        helper_installed: Path::new("/etc/systemd/system").join(UNIT).exists(),
    }))
}

#[derive(Deserialize)]
pub struct DiskReq {
    uuid: String,
    name: Option<String>,
    mount: Option<bool>,
    share: Option<bool>,
    readonly: Option<bool>,
    timemachine: Option<bool>,
}

/// Add a drive or change its settings (name, mounted, shared, read-only, Time Machine).
pub async fn set_disk(State(app): State<AppState>, Json(r): Json<DiskReq>) -> ApiResult<serde_json::Value> {
    if !valid_uuid(&r.uuid) {
        return Err(ApiError::bad("Unknown drive."));
    }
    let mut cfg = load_cfg(&app);
    let i = match cfg.disks.iter().position(|d| d.uuid == r.uuid) {
        Some(i) => i,
        None => {
            cfg.disks.push(DiskCfg { uuid: r.uuid.clone(), name: "Drive".into(), share: true, ..Default::default() });
            cfg.disks.len() - 1
        }
    };
    if let Some(n) = &r.name {
        let n = clean_name(n).ok_or_else(|| ApiError::bad("Use 1–32 letters, digits, spaces, - or _ for the name."))?;
        let clash = cfg.disks.iter().enumerate().any(|(j, d)| j != i && slug(&d.name) == slug(&n));
        if clash {
            return Err(ApiError::bad("Another drive already has that name."));
        }
        cfg.disks[i].name = n;
    }
    let d = &mut cfg.disks[i];
    if let Some(v) = r.mount {
        d.mount = v;
    }
    if let Some(v) = r.share {
        d.share = v;
    }
    if let Some(v) = r.readonly {
        d.readonly = v;
    }
    if let Some(v) = r.timemachine {
        d.timemachine = v;
    }
    save_cfg(&app, &cfg)?;
    apply(&app, Some(&r.uuid)).await?;
    util::ok()
}

#[derive(Deserialize)]
pub struct UuidReq {
    uuid: String,
}

/// Unmount a drive and forget it.
pub async fn forget(State(app): State<AppState>, Json(r): Json<UuidReq>) -> ApiResult<serde_json::Value> {
    let mut cfg = load_cfg(&app);
    cfg.disks.retain(|d| d.uuid != r.uuid);
    save_cfg(&app, &cfg)?;
    apply(&app, Some(&r.uuid)).await?;
    util::ok()
}

#[derive(Deserialize)]
pub struct FormatReq {
    device: String,
    label: String,
    #[serde(default)]
    confirm: bool,
}

/// Erase a whole USB drive and make one ext4 partition, then mount and share it.
pub async fn format(State(app): State<AppState>, Json(r): Json<FormatReq>) -> ApiResult<serde_json::Value> {
    if !r.confirm {
        return Err(ApiError::bad("Formatting needs confirming."));
    }
    let label = clean_name(&r.label).ok_or_else(|| ApiError::bad("Use 1–32 letters, digits, spaces, - or _ for the name."))?;
    let devs = external(parse_lsblk(&util::run("lsblk", LSBLK_ARGS).await?)?);
    let disk = devs.iter().find(|d| d.path == r.device).ok_or_else(|| ApiError::bad("That isn't a USB drive."))?;
    let old: Vec<String> = disk.volumes().iter().filter_map(|v| v.uuid.clone()).collect();

    let mut cfg = load_cfg(&app);
    if cfg.disks.iter().any(|d| !old.contains(&d.uuid) && slug(&d.name) == slug(&label)) {
        return Err(ApiError::bad("Another drive already has that name."));
    }
    // Forget the old filesystems first, so the helper unmounts them.
    cfg.disks.retain(|d| !old.contains(&d.uuid));
    save_cfg(&app, &cfg)?;

    let res = run_helper(&app, Some(Op::Format { device: r.device.clone(), label: label.clone() })).await?;
    let uuid = res.uuid.ok_or_else(|| ApiError::bad("The drive was formatted, but its new ID wasn't found. Unplug it and plug it in again."))?;
    cfg.disks.push(DiskCfg { uuid: uuid.clone(), name: label, mount: true, share: true, ..Default::default() });
    save_cfg(&app, &cfg)?;
    apply(&app, Some(&uuid)).await?;
    util::ok()
}

#[derive(Deserialize)]
pub struct UsbReq {
    host: bool,
    #[serde(default)]
    at_boot: Option<bool>,
}

/// Switch the USB port between host (drives, cameras) and device (USB network to a computer).
pub async fn usb(State(app): State<AppState>, Json(r): Json<UsbReq>) -> ApiResult<serde_json::Value> {
    let mut cfg = load_cfg(&app);
    cfg.usb_host = r.at_boot.unwrap_or(r.host) && r.host;
    save_cfg(&app, &cfg)?;
    run_helper(&app, Some(Op::UsbRole { host: r.host })).await?;
    if r.host {
        // Give the drive a moment to appear, then mount remembered ones.
        tokio::time::sleep(Duration::from_secs(3)).await;
        apply(&app, None).await?;
    }
    util::ok()
}

#[derive(Deserialize)]
pub struct SambaReq {
    enabled: bool,
}

pub async fn samba(State(app): State<AppState>, Json(r): Json<SambaReq>) -> ApiResult<serde_json::Value> {
    if r.enabled && !Path::new("/usr/sbin/smbd").exists() {
        return Err(ApiError::bad("Install file sharing first."));
    }
    let mut cfg = load_cfg(&app);
    cfg.samba = r.enabled;
    save_cfg(&app, &cfg)?;
    apply(&app, None).await?;
    util::ok()
}

#[derive(Deserialize)]
pub struct PasswordReq {
    password: String,
}

/// Set the file-sharing password of the owner account (Samba keeps its own passwords).
pub async fn samba_password(State(app): State<AppState>, Json(r): Json<PasswordReq>) -> ApiResult<serde_json::Value> {
    let n = r.password.chars().count();
    if !(8..=127).contains(&n) || r.password.contains(['\n', '\r', '\0']) {
        return Err(ApiError::bad("Use 8 to 127 characters, on one line."));
    }
    if !Path::new("/usr/sbin/smbd").exists() {
        return Err(ApiError::bad("Install file sharing first."));
    }
    run_helper(&app, Some(Op::Password { password: r.password })).await?;
    util::ok()
}

/// Install Samba (and avahi-daemon, so Macs and Linux find the stick by name), then turn
/// sharing on.
pub async fn samba_install(State(app): State<AppState>) -> ApiResult<serde_json::Value> {
    let mut want = vec!["samba"];
    if !Path::new("/usr/sbin/avahi-daemon").exists() {
        want.push("avahi-daemon");
    }
    crate::apt::install_names(&app, &want).await?;
    let mut cfg = load_cfg(&app);
    cfg.samba = true;
    save_cfg(&app, &cfg)?;
    apply(&app, None).await?;
    util::ok()
}
