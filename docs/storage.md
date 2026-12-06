# External drives and file sharing

Plug a USB drive, SSD or hard disk into the stick and reach it from every computer and phone at home, over **Samba** (SMB): the same file sharing Windows, macOS, Linux, iOS and Android use.

- [1. What you need](#1-what-you-need)
- [2. Switch the USB port to host mode](#2-switch-the-usb-port-to-host-mode)
- [3. Add the drive](#3-add-the-drive)
- [4. Turn on file sharing](#4-turn-on-file-sharing)
- [5. Connect from your devices](#5-connect-from-your-devices)
- [6. Time Machine backups (Mac)](#6-time-machine-backups-mac)
- [7. Unplugging safely](#7-unplugging-safely)
- [8. What to expect](#8-what-to-expect)
- [9. How it works](#9-how-it-works)
- [10. Doing it by hand](#10-doing-it-by-hand)
- [11. Troubleshooting](#11-troubleshooting)

![Storage page](img/storage.png)

---

## 1. What you need

- **A USB drive.** USB flash drives, SSDs (such as a Samsung T7 or a SATA SSD in a USB case) and hard disks all work.
- **Power.** The stick's port gives little current, enough for a flash drive but not for most SSDs and hard disks. Use one of:
  - a **powered USB hub** (a hub with its own power adapter), with the stick plugged into the hub's upstream port through an OTG adapter or a USB-C/USB-A adapter;
  - a USB-C dock or adapter with **power pass-through**, powered from a charger. This also keeps the stick charged.
- **An adapter for the stick's plug** if needed: a micro-USB or USB-C OTG adapter, depending on the stick.

While the port runs in host mode for a drive, the stick can't also be a USB network link to a computer, so you reach it over Wi-Fi.

## 2. Switch the USB port to host mode

Out of the box the port is in **device** mode: the stick acts as a USB network adapter for a computer (that's the `192.168.5.1` address).

On **Storage → USB port**, click **Use the port for drives**. Leave **Stay in host mode after a restart** on if the drive lives on the stick permanently.

Switch back with **Back to device mode** whenever you want the USB network link again. The camera page, if you use it, also switches the port to host mode.

## 3. Add the drive

Plug the drive in. Within a few seconds it shows under **Drives** with its partitions:

- **Use this drive:** for a drive that already holds files. Give it a short name, such as *SSD* or *Media*, and leave **Share it on the network** on. Nothing on the drive is changed. It is mounted at `/srv/storage/<name>`.
- **Erase and format…:** for a new drive, or one in a format the stick can't use. This deletes everything on it and makes one **ext4** partition, the best choice for a drive that stays on the stick. Your computers don't need to read ext4 themselves: they reach the files over file sharing. You tick a confirmation box first, and only USB drives can be formatted, never the stick's own storage.

Formats the stick can use:

| Filesystem | Works | Notes |
|---|---|---|
| **ext4** | ✅ best | Keeps file permissions and Mac metadata; needed for Time Machine |
| btrfs, f2fs, ext2/3 | ✅ | |
| **exFAT** | ✅ | How most new SSDs and big flash drives come. No Time Machine. |
| FAT32 (vfat) | ✅ | Files up to 4 GB |
| NTFS | ⚠️ | Needs `sudo apt install ntfs-3g` first, and it's slow on the stick. Better to copy the files off and format. |
| APFS, HFS+ | ❌ | Mac-only formats: format the drive |

Each added drive has these switches:

| Switch | What it does |
|---|---|
| **Mounted** | Off unmounts it: safe to unplug. On mounts it again. |
| **Shared** | Shows it on the network as a share with the drive's name. |
| **Read-only share** | Computers can open files but not change or delete them. |
| **Time Machine** | Lets Macs back up to it (ext4 drives only). |

Added drives are **remembered**: they mount and share by themselves at boot and whenever they're plugged in. **Forget** undoes that; it unmounts the drive and never deletes anything on it.

## 4. Turn on file sharing

The first time, click **Install file sharing**. This installs two Debian packages:

- **`samba`**: the file server.
- **`avahi-daemon`**: lets Macs, Linux and phones find the stick by name (`openstick-debian.local`), and lists it in the Finder sidebar.

They're about 60 MB of downloads. Then **set a password**. Computers ask for it when they connect, with the user name shown (normally **`user`**). It is separate from the stick's login password; choose a different one.

The switch at the top of **File sharing** turns Samba on and off. When it's off, Samba isn't running at all and uses no memory.

## 5. Connect from your devices

The **File sharing** card lists every share with its addresses and copy buttons. Below, `192.168.1.50` stands for your stick's address and `SSD` for the drive's name.

### macOS

Finder → **Go → Connect to Server…** (⌘K) → `smb://192.168.1.50/SSD` → **Connect**. Choose **Registered User** and enter `user` and the file-sharing password. Tick *Remember this password in my keychain*.

With avahi running, the stick also appears in the Finder sidebar under **Locations → Network** as *openstick-debian*.

To reconnect automatically at login, drag the mounted share into **System Settings → General → Login Items**.

### Windows

File Explorer → address bar → `\\192.168.1.50\SSD` → Enter. Enter `user` and the password, and tick *Remember my credentials*.

To give it a drive letter: right-click **This PC → Map network drive…** → folder `\\192.168.1.50\SSD` → tick *Reconnect at sign-in*.

The stick doesn't show up by itself under **Network** in Windows, which needs a separate discovery service. Typing the address always works.

### iPhone and iPad

**Files** app → **⋯** (top right) → **Connect to Server** → `smb://192.168.1.50` → **Registered User**, `user`, password. The drive then stays listed under **Shared** in the Files app.

### Android

Most phones' **Files** apps can't open network shares. Use a free app that can, such as *Material Files* (open source), *CX File Explorer* or *Solid Explorer*: add an **SMB** server with host `192.168.1.50`, user `user` and the password.

### Linux

In GNOME Files or Dolphin, open `smb://192.168.1.50/SSD`. To mount it permanently:

```sh
sudo apt install cifs-utils
sudo mount -t cifs //192.168.1.50/SSD /mnt/ssd -o username=user,uid=$(id -u),gid=$(id -g)
```

### TVs and media players

Kodi, VLC, Infuse and most smart-TV players can play straight from an SMB share. Add a network source `smb://192.168.1.50/SSD` with the same user and password.

## 6. Time Machine backups (Mac)

1. Format the drive to ext4 on the stick, or use an ext4 drive. exFAT and FAT drives can't hold Time Machine backups.
2. On the drive, turn on **Time Machine** (and keep **Shared** on).
3. On the Mac: **System Settings → General → Time Machine → Add Backup Disk** and pick the share.

The first backup over the stick's Wi-Fi is slow (section 8); let it run overnight. Later backups only send changes.

## 7. Unplugging safely

Turn **Mounted** off, wait for *safe to unplug*, then pull the drive. If a computer still has a file open, the stick says the drive is in use: close the file, or eject the share on the computer, and try again.

If a drive is pulled while mounted, the stick cleans up the mount by itself. Files being written at that moment can be lost.

## 8. What to expect

The stick is a small, low-power computer. File sharing is meant for convenience, not speed:

- **The limit is usually Wi-Fi.** These sticks have a single-stream 2.4 GHz radio, so expect a few megabytes per second over Wi-Fi. That's fine for documents, photos, music and streaming video, but slow for copying hundreds of gigabytes. For big transfers, copy with the drive plugged straight into your computer.
- **Memory.** Samba takes about 20 MB of RAM while a computer is connected. These sticks have about 320 MB usable, so that fits alongside the dashboard (about 8 MB), but turn sharing off when you don't use it.
- **Security.** Shares answer only on the home network: localhost, 10/8, 172.16/12, 192.168/16, link-local and IPv6 private addresses. They never answer over the mobile network. Guests are refused; the account and password are always needed. Only SMB 2.1 and newer are allowed (no SMB1).

## 9. How it works

The dashboard runs as an unprivileged user, so the parts that need root are done by a small helper, `openstick-dash storage-apply`. It is the same program, run by systemd as **`openstick-dash-storage.service`**.

```
 dashboard (user openstick-dash)                 helper (root, oneshot)
 ─────────────────────────────────               ──────────────────────────────────
 writes /var/lib/openstick-dash/storage/         reads config.json / op.json
   config.json   wanted state (drives, shares)   checks every value
   op.json       one-off: format, password, USB  mounts under /srv/storage/<name>
 starts openstick-dash-storage.service  ───────► writes /etc/samba/smb.conf
 reads result.json, state.json  ◄──────────────  starts/stops smbd, sets the password
```

The helper also runs at boot, and whenever a USB drive is plugged in or out (`/etc/udev/rules.d/90-openstick-dash-storage.rules`). That's how remembered drives come back by themselves.

**Safety checks in the helper:**
- It only touches drives connected over USB; the stick's own storage is never listed.
- Names are limited to letters, digits, space, `-` and `_`.
- `smb.conf` is built from a fixed template.
- Files in the data directory are opened without following symlinks.

**Samba settings:**
- When you turn sharing on, the helper takes over `/etc/samba/smb.conf`.
- Debian's original is kept as `smb.conf.before-openstick-dash`.
- Edits made to `smb.conf` by hand are overwritten on the next change.

**Mount options:**
- `noatime,nosuid,nodev` for all drives.
- exFAT and FAT drives are also mounted as owned by `user`, so they're writable over the share.
- A freshly formatted drive's top folder is handed to `user`.

## 10. Doing it by hand

The same steps as shell commands, if you'd rather not use the dashboard:

```sh
# USB port to host mode
echo host | sudo tee /sys/class/usb_role/*/role

# find the drive
lsblk -o NAME,SIZE,FSTYPE,LABEL,UUID,TRAN

# mount it (use the UUID from lsblk)
sudo mkdir -p /srv/storage/ssd
sudo mount -o noatime UUID=1234-ABCD /srv/storage/ssd

# Samba
sudo apt install samba avahi-daemon
sudo smbpasswd -a user
sudo tee -a /etc/samba/smb.conf <<'EOF'
[SSD]
   path = /srv/storage/ssd
   valid users = user
   read only = no
EOF
sudo systemctl restart smbd
```

Don't mix the two: once sharing is turned on in the dashboard, it owns `smb.conf`.

## 11. Troubleshooting

| Problem | What to do |
|---|---|
| The drive doesn't show up | Is the port in **host mode**? Does the drive get enough power (a powered hub)? Run `dmesg \| tail -20` on the stick right after plugging in: `over-current` or repeated `reset` lines mean too little power. |
| "The stick can't use … drives" | The format isn't supported (section 3): format it, or install `ntfs-3g` for NTFS. |
| "It is in use" when unmounting | A computer or a program on the stick has a file open. Eject the share on your computers, or run `sudo fuser -vm /srv/storage/<name>` to see what's holding it. |
| A computer can't connect | Is **File sharing** on and *Running*? Is the password set? Are you on the home network (not a VPN)? Try the IP address instead of the `.local` name. Logs: `/var/log/samba/log.<computer>` and `journalctl -u smbd`. |
| Access denied on a FAT/exFAT drive | Sign in as the user shown on the page (normally `user`). |
| The helper reported an error | `journalctl -u openstick-dash-storage -n 50` shows what it did. |
