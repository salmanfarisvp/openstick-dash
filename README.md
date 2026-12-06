# openstick-dash

A small, fast web dashboard for OpenStick 4G sticks (tested on an MF800 running Debian 13), made as a faster replacement for Cockpit.

**Open it at `https://<stick>/`** (for example `https://192.168.68.62/`). Plain `http://` redirects there. Sign in with the stick's own user and password. The certificate is self-signed, so the browser asks once.

![Overview](docs/img/overview.png)

| | |
|---|---|
| **[Install guide](docs/install.md)** | From a stick running OpenStick Debian to the dashboard, step by step, with screenshots |
| **[LTE setup](docs/lte-setup.md)** | SIM, APN, reading the signal, mobile data, texts and VoLTE |
| **[Drives and file sharing](docs/storage.md)** | A USB drive or SSD on the stick, shared to Mac, Windows, Linux, iPhone and Android over Samba |

## Install

On the stick (see [docs/install.md](docs/install.md) for the details and for building from source):

```sh
VER=0.1.0
curl -fLO https://github.com/salmanfarisvp/openstick-dash/releases/download/v$VER/openstick-dash-$VER-arm64.tar.gz
tar xzf openstick-dash-$VER-arm64.tar.gz
sudo sh openstick-dash-$VER-arm64/install-local.sh
```

## What it does

| Page | What you can do |
|---|---|
| **Overview** | Live CPU, memory, traffic, battery, temperature and storage; mobile, VoLTE and Wi-Fi status at a glance; recent messages |
| **Messages** | Conversations, live arrival of new texts, sending with a length and SMS-count counter, delete, retry failed texts, search, "add to contacts" |
| **Contacts** | Add, edit and delete; import a `.vcf` from your phone; export |
| **Mobile** | Operator, technology and signal (RSRP/RSRQ/SNR with plain-language ratings); VoLTE registration and a "Restart VoLTE" button; mobile data switch, APN setup and addresses; SIM and modem details (hidden until you click) |
| **Wi-Fi** | Current network; saved networks (connect, disconnect, auto-join, forget); scan and join; hotspot start/stop, start-at-boot, name and password |
| **Storage** | USB drives and SSDs: USB port host/device mode, mount, rename, format to ext4, remembered drives that mount when plugged in; Samba file sharing with read-only and Time Machine options |
| **Services** | The stick's own services first, then the rest; start, stop, restart, start-at-boot, logs |
| **Updates** | Check for and install Debian updates with live progress; search, install and remove packages |
| **System** | Device details, restart, power off, freeing the modem's SMS slots, the system log, links to Camera, Cockpit and File Browser |

Phones get a bottom tab bar; the layout follows the OS light or dark setting.

| Mobile | Storage | Phone |
|---|---|---|
| ![](docs/img/mobile.png) | ![](docs/img/storage.png) | ![](docs/img/phone-overview.png) |

## How fast

These were measured on the stick over Wi-Fi, from a Mac, with cold loads and the browser cache off.

| | openstick-dash | Cockpit (OpenStick page) |
|---|---|---|
| Page ready with live data | **0.48 s** | 1.7–2.9 s, once not shown within 30 s |
| Data transferred | 54 KB | 378 KB (top frame only) |
| Memory on the stick | **~8 MB** (one process) | ~36 MB (cockpit-ws and 2× cockpit-bridge) |

How it stays fast:
- **No subprocesses for status.** It reads ModemManager, NetworkManager, systemd, PackageKit and logind over D-Bus directly, instead of starting `mmcli` or `nmcli` for each value.
- **Pushed updates.** Live stats and new messages reach the page over Server-Sent Events.
- **A small web app.** It is built with Svelte and is about 45 KB compressed, embedded in the binary.

## Messages are archived

Every text is copied into a SQLite database on the stick (`/var/lib/openstick-dash/dash.db`). History survives the modem's small message store filling up, or being cleared with **System → Free modem slots**. The dashboard also archives texts that other programs on the stick send, such as the SMS bot, even when they delete them from the modem straight away.

## Security

- **Home network only.** It answers loopback, private (10/8, 172.16/12, 192.168/16), link-local and IPv6 ULA addresses. Anything else, including the mobile network (carrier NAT and public IPv6), gets a 403.
- **Login.** Sign-in goes through PAM (`/etc/pam.d/openstick-dash`), with the same passwords as SSH. Only the accounts in `OSD_USERS` may sign in. A failed attempt waits 1.5 s.
- **Sessions.** A random 256-bit token is kept in an `HttpOnly; Secure; SameSite=Strict` cookie. Sessions last 30 days and survive restarts. Every change also needs an `x-osd` header, which other sites can't send.
- **Not root.** The service runs as the `openstick-dash` system user:
  - Its only capability is binding port 443.
  - The polkit rule `50-openstick-dash.rules` grants only the modem, network, unit, package and reboot actions it needs.
  - Mounting drives and Samba settings go through a separate root helper (`openstick-dash-storage.service`) that only takes validated requests; see [docs/storage.md](docs/storage.md#9-how-it-works).
  - systemd sandboxing is on (`ProtectSystem=strict`, `NoNewPrivileges`, `MemoryMax=96M`).
- **Response headers.** It sends a strict Content-Security-Policy, `X-Frame-Options: DENY` and `nosniff`.

## Build and install

You need Docker Desktop and Node 20 or newer on the Mac. The binary is built natively in an arm64 Debian 13 container, so it matches the stick's glibc.

```sh
./build.sh                 # web app + binary  -> target/aarch64/openstick-dash
./build.sh backend         # binary only
./build.sh deploy          # build, then install on user@192.168.68.62 (asks for the sudo password)
./build.sh package         # build, then make the release tarball in dist/
sh deploy/install.sh user@HOST   # install an existing build on another stick
```

`deploy/install.sh` copies the build to the stick and runs `deploy/install-local.sh` there, which is also what the release tarball runs. [docs/install.md](docs/install.md#what-the-installer-does) lists every file it installs.

For UI work, `cd web && npm run dev` serves the app on the Mac and forwards `/api` to the stick. Set `STICK=https://host` to use another stick.

### Settings (`/etc/default/openstick-dash`)

| Variable | Default | Meaning |
|---|---|---|
| `OSD_LISTEN` | `[::]:443` | Address and port (IPv4 and IPv6) |
| `OSD_USERS` | `user` | Comma-separated accounts allowed to sign in |
| `OSD_DATA` | `/var/lib/openstick-dash` | Database and certificate |
| `OSD_TLS` | `1` | `0` serves plain http (for testing only) |
| `OSD_STORAGE_LOOP` | unset | `1` lists loop devices as drives (testing the Storage page without a drive) |

## Layout

```
src/            Rust backend (axum, tokio, zbus, rusqlite)
  main.rs       config, routes, static files, TLS, http→https redirect
  auth.rs       PAM login, sessions, home-network-only guard
  sms.rs        archive, conversations, sending, contacts, vCard
  modem.rs      ModemManager status, VoLTE (qmicli over QRTR), mobile data
  net.rs        Wi-Fi status (NetworkManager D-Bus), scan/join/hotspot (nmcli)
  system.rs     live stats, services (systemd D-Bus), logs, power (logind)
  apt.rs        PackageKit transactions with live progress
  storage.rs    drives and Samba: API side
  helper.rs     drives and Samba: the root helper (openstick-dash storage-apply)
  events.rs     Server-Sent Events
web/            Svelte 5 app (Vite)
docs/           install, LTE and storage guides, screenshots
deploy/         systemd unit, polkit rule, PAM file, defaults, installer
build/          Dockerfile of the arm64 build image
```

## Not done yet

- **Untested from the dashboard:** installing or removing packages (and so installing file sharing), mobile data on/off, Restart VoLTE, joining a new Wi-Fi network, and changing hotspot settings. They use the same permission path as the tested actions. The drive features (format, mount, rename, unmount, forget, USB port mode) were tested on the stick with a loop device, not yet with a real SSD.
- **No terminal page.** SSH is still the way in for anything not covered.
- **No LED controls.** Writing to `/sys/class/leds` needs root, so it would need a udev rule first.

## Licence

MIT. See [LICENSE](LICENSE).
