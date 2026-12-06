//! `openstick-dash storage-apply`: the root half of the Storage page.
//!
//! Runs as openstick-dash-storage.service (root, oneshot): at boot, when a USB drive is
//! plugged in or out (udev), and when the dashboard asks. It reads the wanted state from
//! <data>/storage/config.json and an optional request from op.json, then
//!   - switches the USB port to host mode if asked,
//!   - formats a USB drive if asked (whole drive, one ext4 partition),
//!   - mounts the remembered drives under /srv/storage and unmounts the rest,
//!   - writes /etc/samba/smb.conf and starts or stops Samba,
//!   - sets the Samba password if asked,
//! and writes result.json and state.json back.
//!
//! The data directory belongs to the unprivileged dashboard user, so every input is
//! validated here: only USB drives, only names from a fixed character set, files opened
//! without following symlinks, and smb.conf built from a fixed template.

use crate::storage::{
    clean_name, external, mount_path, parse_lsblk, share_name, unix_fs, valid_uuid, write_json, Blk, DiskCfg,
    HelperResult, HelperState, Op, StorageCfg, LSBLK_ARGS, MOUNT_ROOT,
};
use anyhow::{bail, Context};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const SMB_CONF: &str = "/etc/samba/smb.conf";
const SMB_BACKUP: &str = "/etc/samba/smb.conf.before-openstick-dash";

pub fn main() -> i32 {
    let data = std::env::var("OSD_DATA").unwrap_or_else(|_| "/var/lib/openstick-dash".into());
    let dir = Path::new(&data).join("storage");
    if std::fs::create_dir_all(&dir).is_err() {
        eprintln!("can't create {}", dir.display());
        return 1;
    }
    let res = match run(&dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("storage-apply: {e:#}");
            HelperResult { ok: false, message: format!("{e:#}"), uuid: None }
        }
    };
    if let Err(e) = write_json(&dir.join("result.json"), &res, 0o644) {
        eprintln!("can't write result: {e:#}");
        return 1;
    }
    0
}

/// Read a file the dashboard wrote, refusing symlinks.
fn read_nofollow(p: &Path) -> Option<Vec<u8>> {
    let mut f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(p).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut buf = vec![];
    Read::by_ref(&mut f).take(64 * 1024).read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn run(dir: &Path) -> anyhow::Result<HelperResult> {
    let mut cfg: StorageCfg = read_nofollow(&dir.join("config.json"))
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    // Names end up in smb.conf and in paths: drop anything the dashboard wouldn't write.
    cfg.disks.retain(|d| valid_uuid(&d.uuid) && clean_name(&d.name).as_deref() == Some(d.name.as_str()));
    let op_path = dir.join("op.json");
    let op: Option<Op> = read_nofollow(&op_path).and_then(|b| serde_json::from_slice(&b).ok());
    let _ = std::fs::remove_file(&op_path);

    let owner = Owner::lookup(if cfg.owner.is_empty() { "user" } else { &cfg.owner })?;
    let mut res = HelperResult { ok: true, ..Default::default() };

    if cfg.usb_host && crate::storage::usb_role().as_deref() == Some("device") {
        let _ = set_usb_role(true);
        std::thread::sleep(Duration::from_secs(3));
    }
    let mut password = None;
    match op {
        Some(Op::UsbRole { host }) => {
            set_usb_role(host)?;
            res.message = format!("USB port set to {} mode", if host { "host" } else { "device" });
        }
        Some(Op::Format { device, label }) => res.uuid = Some(format(&device, &label, &owner)?),
        Some(Op::Password { password: p }) => password = Some(p),
        None => {}
    }

    let mut errors = HashMap::new();
    let mounted = apply_mounts(&cfg, &owner, &mut errors)?;
    let samba = apply_samba(&cfg, &owner, &mounted);
    if let Some(p) = password {
        set_samba_password(&owner, &p)?;
        res.message = "File-sharing password set".into();
    }
    let st = HelperState { samba_users: samba_users(), errors, time: now() };
    write_json(&dir.join("state.json"), &st, 0o644)?;
    samba?;
    Ok(res)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

// ---------- commands ----------

fn cmd(prog: &str, args: &[&str]) -> anyhow::Result<String> {
    cmd_in(prog, args, None)
}

fn cmd_in(prog: &str, args: &[&str], input: Option<&str>) -> anyhow::Result<String> {
    let mut c = Command::new(prog);
    c.args(args).env("LC_ALL", "C").stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().with_context(|| format!("can't run {prog}"))?;
    if let Some(i) = input {
        child.stdin.take().unwrap().write_all(i.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr);
        let e = if e.trim().is_empty() { String::from_utf8_lossy(&out.stdout) } else { e };
        let e = crate::util::clean_error(&e);
        let e = e.strip_prefix(&format!("{prog}: ")).unwrap_or(&e).trim_end_matches('.').to_string();
        bail!("{prog}: {e}");
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn lsblk() -> anyhow::Result<Vec<Blk>> {
    Ok(external(parse_lsblk(&cmd("lsblk", LSBLK_ARGS)?)?))
}

struct Owner {
    name: String,
    uid: u32,
    gid: u32,
}

impl Owner {
    fn lookup(name: &str) -> anyhow::Result<Self> {
        let ok = !name.is_empty()
            && name.len() <= 32
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
            && !name.starts_with('-');
        if !ok {
            bail!("Bad account name.");
        }
        let uid = cmd("id", &["-u", name])?.trim().parse().context("uid")?;
        let gid = cmd("id", &["-g", name])?.trim().parse().context("gid")?;
        if uid == 0 {
            bail!("Drives can't belong to root.");
        }
        Ok(Self { name: name.into(), uid, gid })
    }
}

// ---------- USB port ----------

fn set_usb_role(host: bool) -> anyhow::Result<()> {
    let entry = std::fs::read_dir("/sys/class/usb_role")
        .ok()
        .and_then(|mut d| d.next())
        .and_then(|e| e.ok())
        .context("This stick has no switchable USB port.")?;
    std::fs::write(entry.path().join("role"), if host { "host" } else { "device" })
        .context("Couldn't switch the USB port")?;
    Ok(())
}

// ---------- format ----------

fn format(device: &str, label: &str, owner: &Owner) -> anyhow::Result<String> {
    let name = device.strip_prefix("/dev/").unwrap_or("");
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
        bail!("That isn't a USB drive.");
    }
    let devs = lsblk()?;
    let disk = devs.iter().find(|d| d.path == device).context("That isn't a USB drive.")?;

    // Unmount everything on it first.
    let mut mps: Vec<&str> = disk.children.iter().filter_map(|c| c.mountpoint.as_deref()).collect();
    mps.extend(disk.mountpoint.as_deref());
    for mp in mps {
        cmd("umount", &[mp]).with_context(|| format!("{mp} is in use, so the drive can't be formatted"))?;
    }
    for c in &disk.children {
        let _ = cmd("wipefs", &["-a", &c.path]);
    }
    cmd("wipefs", &["-a", device])?;
    cmd_in("sfdisk", &["--quiet", "--wipe", "always", device], Some("label: gpt\n,,L\n"))?;
    let part = if name.ends_with(|c: char| c.is_ascii_digit()) { format!("{device}p1") } else { format!("{device}1") };
    let _ = cmd("udevadm", &["settle", "--timeout=10"]);
    for _ in 0..50 {
        if Path::new(&part).exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !Path::new(&part).exists() {
        bail!("The new partition didn't appear. Unplug the drive and plug it in again.");
    }
    // ext4 labels hold 16 bytes; the name is re-checked because op.json came from the dashboard.
    let lbl: String = clean_name(label).unwrap_or_else(|| "Storage".into()).chars().take(16).collect();
    cmd("mkfs.ext4", &["-F", "-q", "-m", "0", "-L", &lbl, "-E", &format!("root_owner={}:{}", owner.uid, owner.gid), &part])?;
    let _ = cmd("udevadm", &["settle", "--timeout=10"]);
    let uuid = cmd("blkid", &["-s", "UUID", "-o", "value", &part])?.trim().to_string();
    if !valid_uuid(&uuid) {
        bail!("Couldn't read the new filesystem's ID.");
    }
    Ok(uuid)
}

// ---------- mounts ----------

fn volumes(devs: &[Blk]) -> HashMap<String, Blk> {
    let mut m = HashMap::new();
    for d in devs {
        for v in d.volumes() {
            if let Some(u) = &v.uuid {
                m.insert(u.clone(), v.clone());
            }
        }
    }
    m
}

/// Mounts under /srv/storage: (source device, mount point).
fn our_mounts() -> Vec<(String, String)> {
    let Ok(s) = std::fs::read_to_string("/proc/self/mounts") else { return vec![] };
    s.lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (src, mp) = (f.next()?, f.next()?);
            let mp = mp.replace("\\040", " ");
            mp.starts_with(&format!("{MOUNT_ROOT}/")).then(|| (src.to_string(), mp))
        })
        .collect()
}

fn mount_options(fstype: &str, o: &Owner) -> Option<(String, String)> {
    let ids = format!("uid={},gid={}", o.uid, o.gid);
    Some(match fstype {
        "ext4" | "ext3" | "ext2" | "btrfs" | "f2fs" => (fstype.into(), "noatime,nosuid,nodev".into()),
        "vfat" => ("vfat".into(), format!("noatime,nosuid,nodev,{ids},fmask=0113,dmask=0002,utf8=1,shortname=mixed")),
        "exfat" => ("exfat".into(), format!("noatime,nosuid,nodev,{ids},fmask=0113,dmask=0002,iocharset=utf8")),
        "ntfs" if Path::new("/usr/bin/ntfs-3g").exists() => ("ntfs-3g".into(), format!("noatime,nosuid,nodev,{ids},umask=0002")),
        _ => return None,
    })
}

/// Mount what's wanted, unmount what isn't. Returns the UUIDs mounted in the right place.
fn apply_mounts(cfg: &StorageCfg, owner: &Owner, errors: &mut HashMap<String, String>) -> anyhow::Result<HashSet<String>> {
    let vols = volumes(&lsblk()?);
    let wanted: HashMap<&str, (&DiskCfg, PathBuf)> = cfg
        .disks
        .iter()
        .filter(|d| d.mount && valid_uuid(&d.uuid))
        .map(|d| (d.uuid.as_str(), (d, mount_path(d))))
        .collect();

    // 1. Unmount: gone drives (lazy), forgotten drives, and renamed ones.
    let by_path: HashMap<String, &Blk> = vols.values().map(|v| (v.path.clone(), v)).collect();
    for (src, mp) in our_mounts() {
        // /proc/self/mounts shows the resolved device (/dev/sda1) or the by-uuid link.
        let real = std::fs::canonicalize(&src).map(|p| p.display().to_string()).unwrap_or(src.clone());
        let keep = by_path
            .get(&real)
            .and_then(|v| v.uuid.as_deref())
            .and_then(|u| wanted.get(u))
            .is_some_and(|(_, p)| p.display().to_string() == mp);
        if !keep {
            let gone = !by_path.contains_key(&real);
            let r = if gone { cmd("umount", &["-l", &mp]) } else { cmd("umount", &[&mp]) };
            match r {
                Ok(_) => {
                    let _ = std::fs::remove_dir(&mp);
                }
                Err(e) => {
                    if let Some(u) = by_path.get(&real).and_then(|v| v.uuid.clone()) {
                        let msg = if e.to_string().contains("busy") {
                            "It is in use. Close the files open on it (on the stick or over file sharing) and try again.".to_string()
                        } else {
                            format!("Couldn't unmount it ({e}).")
                        };
                        errors.insert(u, msg);
                    }
                }
            }
        }
    }

    // 2. Mount.
    let vols = volumes(&lsblk()?);
    let mut mounted = HashSet::new();
    for (uuid, (d, path)) in &wanted {
        let Some(v) = vols.get(*uuid) else { continue }; // not plugged in
        let want = path.display().to_string();
        match v.mountpoint.as_deref() {
            Some(mp) if mp == want => {
                mounted.insert(uuid.to_string());
                continue;
            }
            Some(mp) => {
                errors.insert(uuid.to_string(), format!("It is already mounted at {mp}."));
                continue;
            }
            None => {}
        }
        let fs = v.fstype.clone().unwrap_or_default();
        let Some((t, opts)) = mount_options(&fs, owner) else {
            let what = if fs.is_empty() { "no filesystem".to_string() } else { fs.clone() };
            errors.insert(uuid.to_string(), format!("The stick can't use {what} drives. Format it first."));
            continue;
        };
        if let Err(e) = std::fs::create_dir_all(path) {
            errors.insert(uuid.to_string(), format!("Couldn't create {want}: {e}"));
            continue;
        }
        let dev = format!("/dev/disk/by-uuid/{uuid}");
        match cmd("mount", &["-t", &t, "-o", &opts, &dev, &want]) {
            Ok(_) => {
                mounted.insert(uuid.to_string());
                if unix_fs(&fs) {
                    adopt_root(path, owner);
                }
            }
            Err(e) => {
                let _ = std::fs::remove_dir(path);
                let hint = if fs == "ntfs" { " NTFS drives need the ntfs-3g package." } else { "" };
                errors.insert(uuid.to_string(), format!("Couldn't mount {} ({e}).{hint}", d.name));
            }
        }
    }
    Ok(mounted)
}

/// A fresh Linux filesystem's top folder belongs to root; hand it to the owner so the
/// share is writable. Only when it is still empty, so existing drives keep their owners.
fn adopt_root(path: &Path, o: &Owner) {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.uid() != 0 {
        return;
    }
    let empty = std::fs::read_dir(path)
        .map(|d| d.flatten().all(|e| e.file_name() == "lost+found"))
        .unwrap_or(false);
    if empty {
        let _ = std::os::unix::fs::chown(path, Some(o.uid), Some(o.gid));
    }
}

// ---------- Samba ----------

fn samba_installed() -> bool {
    Path::new("/usr/sbin/smbd").exists()
}

fn samba_users() -> Vec<String> {
    if !samba_installed() {
        return vec![];
    }
    cmd("pdbedit", &["-L"])
        .map(|s| s.lines().filter_map(|l| l.split(':').next()).map(String::from).collect())
        .unwrap_or_default()
}

fn smb_conf(cfg: &StorageCfg, owner: &Owner, mounted: &HashSet<String>) -> String {
    let mut s = String::from(
        "# Written by openstick-dash (Storage page). Changes made here are overwritten.\n\
         # Debian's original file is kept as smb.conf.before-openstick-dash.\n\
         [global]\n\
         \x20  server string = OpenStick\n\
         \x20  workgroup = WORKGROUP\n\
         \x20  server role = standalone server\n\
         \x20  security = user\n\
         \x20  passdb backend = tdbsam\n\
         \x20  map to guest = never\n\
         \x20  restrict anonymous = 2\n\
         \x20  disable netbios = yes\n\
         \x20  smb ports = 445\n\
         \x20  server min protocol = SMB2_10\n\
         \x20  # Home network only, like the dashboard (no mobile network, no carrier NAT).\n\
         \x20  hosts allow = 127.0.0.0/8 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 ::1 fe80::/10 fc00::/7\n\
         \x20  hosts deny = ALL\n\
         \x20  load printers = no\n\
         \x20  printing = bsd\n\
         \x20  printcap name = /dev/null\n\
         \x20  disable spoolss = yes\n\
         \x20  logging = file\n\
         \x20  log file = /var/log/samba/log.%m\n\
         \x20  max log size = 1000\n\
         \x20  # macOS: faster Finder, no ._ files, Time Machine.\n\
         \x20  vfs objects = fruit streams_xattr\n\
         \x20  fruit:metadata = stream\n\
         \x20  fruit:model = MacSamba\n\
         \x20  fruit:posix_rename = yes\n\
         \x20  fruit:veto_appledouble = no\n\
         \x20  fruit:nfs_aces = no\n\
         \x20  fruit:wipe_intentionally_left_blank_rfork = yes\n\
         \x20  fruit:delete_empty_adfiles = yes\n",
    );
    let vols = lsblk().map(|d| volumes(&d)).unwrap_or_default();
    for d in &cfg.disks {
        if !(d.share && d.mount && mounted.contains(&d.uuid)) {
            continue;
        }
        let fs = vols.get(&d.uuid).and_then(|v| v.fstype.clone()).unwrap_or_default();
        let unix = unix_fs(&fs);
        s.push_str(&format!(
            "\n[{share}]\n   comment = {name} on OpenStick\n   path = {path}\n   valid users = {o}\n   force user = {o}\n   \
             read only = {ro}\n   browseable = yes\n   create mask = 0664\n   directory mask = 0775\n",
            share = share_name(&d.name),
            name = d.name,
            path = mount_path(d).display(),
            o = owner.name,
            ro = if d.readonly { "yes" } else { "no" },
        ));
        if !unix {
            // FAT and exFAT keep no extended attributes.
            s.push_str("   vfs objects =\n   ea support = no\n");
        } else if d.timemachine {
            s.push_str("   fruit:time machine = yes\n");
        }
    }
    s
}

fn apply_samba(cfg: &StorageCfg, owner: &Owner, mounted: &HashSet<String>) -> anyhow::Result<()> {
    if !samba_installed() {
        return Ok(());
    }
    if cfg.samba {
        if Path::new(SMB_CONF).exists() && !Path::new(SMB_BACKUP).exists() {
            std::fs::copy(SMB_CONF, SMB_BACKUP)?;
        }
        let conf = smb_conf(cfg, owner, mounted);
        if std::fs::read_to_string(SMB_CONF).ok().as_deref() != Some(conf.as_str()) {
            let tmp = format!("{SMB_CONF}.tmp");
            std::fs::write(&tmp, &conf)?;
            std::fs::rename(&tmp, SMB_CONF)?;
        }
        let _ = cmd("systemctl", &["disable", "--now", "nmbd.service"]);
        cmd("systemctl", &["enable", "smbd.service"])?;
        cmd("systemctl", &["reload-or-restart", "smbd.service"]).context("Samba didn't start")?;
    } else {
        let _ = cmd("systemctl", &["disable", "--now", "smbd.service", "nmbd.service"]);
    }
    Ok(())
}

fn set_samba_password(o: &Owner, password: &str) -> anyhow::Result<()> {
    if !samba_installed() {
        bail!("Install file sharing first.");
    }
    if password.contains(['\n', '\r', '\0']) || password.chars().count() < 8 {
        bail!("Use at least 8 characters, on one line.");
    }
    cmd_in("smbpasswd", &["-s", "-a", &o.name], Some(&format!("{password}\n{password}\n")))?;
    cmd("smbpasswd", &["-e", &o.name])?;
    Ok(())
}
