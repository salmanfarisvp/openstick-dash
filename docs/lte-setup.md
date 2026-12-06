# Setting up LTE: mobile data, signal and texts

This guide gets an OpenStick stick online over 4G LTE and explains what the **Mobile** page shows. The examples use Indian operators (it was set up on Jio), but the steps are the same everywhere; only the APN changes.

- [1. Put the SIM in](#1-put-the-sim-in)
- [2. Check the modem sees the SIM](#2-check-the-modem-sees-the-sim)
- [3. Set the APN](#3-set-the-apn)
- [4. Read the signal](#4-read-the-signal)
- [5. Wi-Fi and mobile data together](#5-wi-fi-and-mobile-data-together)
- [6. Texts (SMS) and VoLTE](#6-texts-sms-and-volte)
- [7. Troubleshooting](#7-troubleshooting)

---

## 1. Put the SIM in

Power the stick off, insert the SIM (most sticks take a standard **mini-SIM**; use an adapter for a nano-SIM), and power it on. Give the modem about a minute after boot.

If the SIM has a PIN, either remove the PIN on a phone first (simplest), or unlock it on the stick each boot:

```sh
sudo mmcli -i 0 --pin=1234
```

## 2. Check the modem sees the SIM

Open **Mobile** in the dashboard. The **Network** card should show your operator (for example *IND-JIO*), the technology (*4G LTE*) and *registered* or *connected*. The **SIM and modem** card shows the SIM's operator and the phone number when the SIM stores it.

![Mobile page](img/mobile.png)

From SSH, the same check is:

```sh
mmcli -L              # lists the modem, e.g. /org/freedesktop/ModemManager1/Modem/0
mmcli -m any          # state, operator, signal, access technology
```

| What you see | Meaning |
|---|---|
| `state: registered` | On the network; mobile data isn't connected yet. Go to step 3. |
| `state: connected` | Mobile data is up. |
| `state: locked` | The SIM wants its PIN (step 1). |
| `state: failed`, `sim-missing` | The SIM isn't seen: reseat it, check its orientation. |
| No modem listed | Wait a minute after boot; then `sudo systemctl restart ModemManager`. |

## 3. Set the APN

The APN (access point name) tells the operator's network how the stick connects.

### In the dashboard

**Mobile → Mobile data → Set up mobile data** (or **Change APN** if a connection exists already). Pick your operator or type the APN, then **Connect**. The dashboard creates a NetworkManager connection named *Mobile data*, set to connect automatically at every boot.

Common APNs:

| Operator (India) | APN |
|---|---|
| Jio | `jionet` |
| Airtel | `airtelgprs.com` |
| Vi (Vodafone Idea) | `www` |
| BSNL | `bsnlnet` |

Elsewhere, search for "<operator> APN" or check the phone's mobile network settings; the same APN works on the stick. Leave the username and password empty unless your operator says otherwise.

Changing the APN of a connection that is up doesn't drop it: the new APN is used the next time it connects. To use it right away, turn **Mobile data** off and on.

### From SSH

The same with `nmcli`:

```sh
# first time: create the connection
sudo nmcli connection add type gsm ifname '*' con-name "Mobile data" gsm.apn jionet \
     connection.autoconnect yes
sudo nmcli connection up "Mobile data"

# later: change the APN
sudo nmcli connection modify "Mobile data" gsm.apn airtelgprs.com
```

Check it worked:

```sh
nmcli -f NAME,TYPE,DEVICE connection show --active    # "Mobile data  gsm  wwan0..."
ping -c 3 -I wwan0 1.1.1.1
```

The **Mobile data** switch on the Mobile page turns the connection on and off. Texts keep working when data is off, except on Jio, where they need VoLTE (section 6).

## 4. Read the signal

The **Network** card rates the three LTE numbers in plain words:

| Value | What it measures | Excellent | Good | Fair | Weak |
|---|---|---|---|---|---|
| **RSRP** | Signal strength from the tower | ≥ −80 dBm | −80 to −90 | −90 to −100 | < −100 |
| **RSRQ** | Signal quality (strength versus load and interference) | ≥ −10 dB | −10 to −15 | −15 to −20 | < −20 |
| **SNR** | Signal versus noise: drives the speed | ≥ 20 dB | 13 to 20 | 0 to 13 | < 0 |

**Improving it:** these sticks have small internal antennas, so position matters a lot. A window, a higher shelf or a USB extension cable (to get the stick away from the computer's noise) often gains 10 dB. Watch RSRP and SNR on the page while you move it. The values refresh every 10 seconds.

## 5. Wi-Fi and mobile data together

When the stick is on Wi-Fi *and* mobile data, NetworkManager prefers Wi-Fi for its own traffic (route metric 600 for Wi-Fi versus 700 for mobile). That's why **Data used** on the Overview can read 0 B while mobile data is connected: nothing needed it. Unplugged from Wi-Fi, the stick falls back to mobile data by itself.

To share mobile data with your devices, use **Wi-Fi → Hotspot**. The stick has one Wi-Fi radio, so while the hotspot runs it leaves your Wi-Fi network.

## 6. Texts (SMS) and VoLTE

Texts are in **Messages**: conversations, live arrival, and sending with a length and SMS-count counter. Every text is also archived on the stick, so history survives the SIM's small message store filling up.

**Most operators** still carry texts the classic way, so nothing else is needed.

**Jio has no 2G or 3G network**, so texts only go through **VoLTE (IMS)**. These modems ship with a generic profile that leaves IMS off, so out of the box a Jio SIM gets data but can't send texts. Switching IMS on means loading the modem's own Jio carrier profile, setting up an `ims` data profile and starting the IMS helper. It must be redone at every boot, because the modem forgets the profile on a cold start. The full story and the scripts are in the companion write-up, *"Sending SMS on Jio from a $10 MSM8916 4G pocket router"*, in the OpenStick dashboard kit. It installs a service called **`openstick-volte`**.

The dashboard works with that setup:

- The **VoLTE (IMS)** card shows whether IMS is *Registered*. It reads the modem directly over QMI, so it needs `qmicli` (`libqmi-utils`).
- **Restart VoLTE** re-runs `openstick-volte.service`. It takes about two minutes, during which data and texts pause.
- Without `openstick-volte`, the card simply shows the IMS state the modem reports.

> On Jio the APN must stay **`jionet`** for VoLTE to work.

## 7. Troubleshooting

| Problem | What to do |
|---|---|
| Registered but no data | Check the APN (section 3). Then `nmcli connection up "Mobile data"` and read its error. |
| Data connected but no internet | `ip route` should list a default route on `wwan0`. Try `ping -I wwan0 1.1.1.1`: if that works but names don't resolve, it's DNS (`resolvectl status`). |
| *Mobile data* switch is greyed out | There is no mobile data connection yet: use **Set up mobile data**. |
| Signal 0 % or *searching* | Antenna position (section 4), or the stick doesn't support your operator's LTE bands: check its spec sheet. |
| Texts don't send on Jio | The VoLTE card must say **Registered** (section 6). |
| Modem disappeared after a restart | Take mobile data down **before** restarting ModemManager or the modem; otherwise the `wwan` interfaces can break until a reboot. |

Useful commands:

```sh
mmcli -m any --signal-get                # detailed signal (after: mmcli -m any --signal-setup=10)
journalctl -u ModemManager -n 50         # modem log
journalctl -u NetworkManager -n 50       # connection log
```
