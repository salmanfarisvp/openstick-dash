# Installing openstick-dash

This guide goes from a stick running OpenStick Debian to the dashboard open in your browser. It takes about ten minutes.

- [1. What you need](#1-what-you-need)
- [2. Get the stick on your Wi-Fi](#2-get-the-stick-on-your-wi-fi)
- [3. Install](#3-install): [A. release download](#a-install-a-release-on-the-stick) or [B. build from source](#b-build-from-source-on-your-computer)
- [4. First sign-in](#4-first-sign-in)
- [5. A tour](#5-a-tour)
- [6. Next steps](#6-next-steps)
- [7. Settings, updating and removing](#7-settings-updating-and-removing)
- [8. Troubleshooting](#8-troubleshooting)

---

## 1. What you need

| | |
|---|---|
| **A 4G stick or pocket router with an MSM8916 chip** | For example the MF800, UFI001C/UFI003 or a JZ02 stick. It is developed on an MF800 (HM-MIFIB V12 board). |
| **[OpenStick](https://github.com/OpenStick/OpenStick) Debian 13 (trixie) on it** | The `arm64` image with NetworkManager and ModemManager, which is what OpenStick ships. Flashing is covered by the OpenStick project. |
| **SSH access** | Over USB the stick is usually at `192.168.5.1` or `192.168.68.1`. The default user is `user`, password `1`. |
| **A SIM card** (optional) | For mobile data and texts. See [lte-setup.md](lte-setup.md). |

The dashboard doesn't need anything else on the stick. It uses the services OpenStick already runs: ModemManager, NetworkManager, systemd, PackageKit and polkit.

> **Change the default password** before putting the stick on any network: `passwd` on the stick. The dashboard signs in with this same password.

## 2. Get the stick on your Wi-Fi

Plug the stick into your computer and SSH in over USB:

```sh
ssh user@192.168.5.1          # or user@192.168.68.1 on older images
```

Join your Wi-Fi (the dashboard can do this later too, but you need a network to reach it first):

```sh
sudo nmcli device wifi connect "Your Wi-Fi" password "your-wifi-password"
ip -4 -br addr show wlan0     # note the address, e.g. 192.168.1.50
```

From now on use that Wi-Fi address. Over USB works too.

> **Tip:** give the stick a fixed address in your router (a "DHCP reservation"), so the dashboard is always at the same address.

## 3. Install

### A. Install a release on the stick

The release contains the binary and the installer. There's nothing to build. On the stick:

```sh
cd /tmp
VER=0.1.0
curl -fLO https://github.com/salmanfarisvp/openstick-dash/releases/download/v$VER/openstick-dash-$VER-arm64.tar.gz
curl -fLO https://github.com/salmanfarisvp/openstick-dash/releases/download/v$VER/openstick-dash-$VER-arm64.tar.gz.sha256
sha256sum -c openstick-dash-$VER-arm64.tar.gz.sha256
tar xzf openstick-dash-$VER-arm64.tar.gz
sudo sh openstick-dash-$VER-arm64/install-local.sh
```

The last line prints the address:

```
openstick-dash is running: https://192.168.1.50/
```

**No internet on the stick yet?** Download the two files on your computer, then copy them over and run the same last three commands:

```sh
scp openstick-dash-0.1.0-arm64.tar.gz* user@192.168.5.1:/tmp/
```

### B. Build from source on your computer

You need **Docker** (Docker Desktop on a Mac) and **Node 20 or newer**. The binary is built inside an arm64 Debian 13 container, so it matches the stick's system exactly. On an Apple-silicon Mac this runs natively; on an x86 PC Docker emulates arm64, which is slower but works.

```sh
git clone https://github.com/salmanfarisvp/openstick-dash.git
cd openstick-dash
./build.sh deploy user@192.168.1.50
```

The first build downloads the Rust toolchain and crates, which takes a few minutes. Later builds take under a minute. `deploy` copies the build to the stick and asks for the stick's sudo password. To skip the prompt, set `OSD_SUDO_PASS`.

Other build commands:

```sh
./build.sh               # build only -> target/aarch64/openstick-dash
./build.sh backend       # Rust only, reusing the last web build
./build.sh package       # build + release tarball in dist/
sh deploy/install.sh user@HOST   # install the last build on a stick
```

### What the installer does

`install-local.sh` makes these changes, and only these:

| Change | Why |
|---|---|
| Creates the system user `openstick-dash` | The web server doesn't run as root |
| `/usr/local/bin/openstick-dash` | The program: web server, API and the web app in one file (about 5 MB) |
| `/etc/systemd/system/openstick-dash.service` | Starts it at boot, sandboxed, with at most 96 MB of memory |
| `/etc/systemd/system/openstick-dash-storage.service` | The small root helper for USB drives and Samba ([storage.md](storage.md)) |
| `/etc/polkit-1/rules.d/50-openstick-dash.rules` | Lets the `openstick-dash` user manage the modem, network, services, packages and power, and nothing else |
| `/etc/pam.d/openstick-dash` | Sign-in with the stick's normal accounts |
| `/etc/udev/rules.d/90-openstick-dash-storage.rules` | Mounts remembered USB drives when they are plugged in |
| `/etc/default/openstick-dash` | Settings. Created once and never overwritten |
| `/srv/storage/` | Where USB drives are mounted |

It is safe to run again: that's also how you update.

## 4. First sign-in

1. Open **`https://<stick-address>/`** in a browser, for example `https://192.168.1.50/`. Plain `http://` redirects there.
2. **Accept the certificate once.** The stick makes its own certificate, so the browser warns the first time:
   - **Chrome and Edge:** *Advanced* → *Proceed to 192.168.1.50 (unsafe)*.
   - **Safari:** *Show Details* → *visit this website* → *Visit Website*.
   - **Firefox:** *Advanced…* → *Accept the Risk and Continue*.
   - **iPhone/iPad Safari:** *Show Details* → *visit this website*.

   The connection is still encrypted; the warning only means no public authority vouched for the certificate.
3. Sign in as **`user`** with the stick's password (the one you use for SSH).

You stay signed in for 30 days, also across restarts.

**Add it to your phone's home screen** (Safari: *Share* → *Add to Home Screen*; Chrome: *⋮* → *Add to Home screen*). It then opens full screen like an app, with a bottom tab bar.

## 5. A tour

**Overview:** everything at a glance. It updates live, every two seconds.

![Overview, dark](img/overview.png)

It follows your device's light or dark setting:

![Overview, light](img/overview-light.png)

**Mobile:** signal quality in plain words, VoLTE status, mobile data, APN, SIM and modem details. See [lte-setup.md](lte-setup.md).

![Mobile](img/mobile.png)

**Wi-Fi:** saved networks, scan and join, and the stick's own hotspot. It warns you before a change that would cut off the connection you're using.

![Wi-Fi](img/wifi.png)

**Storage:** USB drives and SSDs, shared to your computers and phones over Samba. See [storage.md](storage.md).

![Storage](img/storage.png)

**Services:** the stick's own services first, with start, stop, restart, start-at-boot and logs.

![Services](img/services.png)

**Updates:** Debian updates with live progress, and package search, install and remove.

![Updates](img/updates.png)

On a phone:

| Overview | Mobile | Storage |
|---|---|---|
| ![](img/phone-overview.png) | ![](img/phone-mobile.png) | ![](img/phone-storage.png) |

## 6. Next steps

- **Mobile data and texts:** [lte-setup.md](lte-setup.md).
- **USB drive or SSD as network storage:** [storage.md](storage.md).
- **Cockpit:** if you installed Cockpit before, it keeps working on port 9090. The two don't interfere. Remove it when you no longer need it: `sudo apt purge "cockpit*" && sudo apt autoremove`.

## 7. Settings, updating and removing

### Settings

These live in `/etc/default/openstick-dash`; run `sudo systemctl restart openstick-dash` after a change.

| Variable | Default | Meaning |
|---|---|---|
| `OSD_LISTEN` | `[::]:443` | Address and port (IPv4 and IPv6). With port 443 the dashboard also redirects port 80. |
| `OSD_USERS` | `user` | Comma-separated accounts allowed to sign in. The first also owns USB drives and signs in to the shares. |
| `OSD_DATA` | `/var/lib/openstick-dash` | Message archive, contacts, sessions, certificate, storage settings |
| `OSD_TLS` | `1` | `0` serves plain http (testing only) |
| `OSD_STORAGE_LOOP` | unset | `1` lists loop devices as drives, for testing the Storage page without a drive |

**Port 443 taken?** If another web server already uses it, set `OSD_LISTEN=[::]:8443` and open `https://<stick>:8443/`.

### Updating

Run the installer again, with option A or option B. Settings, messages, contacts and drives are kept.

### Removing

```sh
sudo systemctl disable --now openstick-dash openstick-dash-storage
sudo rm /usr/local/bin/openstick-dash /etc/systemd/system/openstick-dash*.service \
        /etc/polkit-1/rules.d/50-openstick-dash.rules /etc/pam.d/openstick-dash \
        /etc/udev/rules.d/90-openstick-dash-storage.rules /etc/default/openstick-dash
sudo systemctl daemon-reload
sudo userdel openstick-dash
sudo rm -rf /var/lib/openstick-dash     # the message archive and contacts too
```

If you used file sharing, Debian's own Samba settings are kept as `/etc/samba/smb.conf.before-openstick-dash`. Move that back, or `sudo apt purge samba`.

## 8. Troubleshooting

| Problem | What to do |
|---|---|
| The page doesn't load | Check `systemctl status openstick-dash` and `journalctl -u openstick-dash -n 50` on the stick. |
| **403 "home network only"** | You came from an address that isn't on a home network (for example over the mobile network or a VPN). That's on purpose. Use the stick's Wi-Fi or USB address. |
| The sign-in is refused | Only accounts in `OSD_USERS` may sign in. A wrong password waits 1.5 s before answering. |
| The certificate warning comes back | The certificate is tied to the stick. If you deleted `/var/lib/openstick-dash/cert.pem`, a new one is made and the browser asks again. |
| A service shows *failed* | Click it in **Services** and open its log. On some images, `dnsmasq` and the one-time `resize-f2fs` show as failed; that is harmless. |
