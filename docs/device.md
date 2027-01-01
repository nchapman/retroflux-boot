# Retroflux Device: one-shot settings provider

`mise run compose` produces `dist/retroflux-device-brick` and
`dist/retroflux-device-rg40xxv`. Use only the matching model's script as
`retroflux-device` alongside the frontend. Bluetooth also needs the adjacent
AArch64 `retroflux-bt` from `mise run bluetooth:build`. The Brick package
includes both; the V is an Apps trial, not the RG35XX Plus boot target.
Boot doesn't invoke the providers. The optional Bluetooth trial runs before
the frontend; it isn't an in-game settings screen.

This document describes the **existing stock v1 tools**. The [proposed
runtime](architecture.md#how-the-projects-connect) supervises Handheld and
adds a separate event and lifecycle contract. Use the stock tools as fixtures
and adapters where verified. The first [BaseOS backend](baseos.md) needs its
own service and ownership checks; don't select the stock V script just because
the model matches. No streaming protocol or Handheld integration ships with v1.

## Settings ownership

Choose per setting and launch mode. Use the firmware audit to establish the
safe mechanism and who else can write the value. Delegate to a reliable
service, implement our own backend with exclusive access, expose observations
only or omit the control. If a mechanism only applies a value, Retroflux can
remember the confirmed result. Keep device settings
separate from frontend preferences and game mappings.

Stock UI compatibility is a side effect, not a requirement. Don't mirror
values into private menu files. Give shortcuts and sliders the same writer
so they agree even when the stock menu never runs.

## Protocol v1

Invoke directly with separate arguments, never evaluate shell text. One JSON
object on stdout on success; diagnostics on stderr. Exit 1 means unsupported,
unavailable (including an unknown ID) or failed. Exit 2 means bad arguments
or an invalid value for a known control. Missing providers and
unknown controls should not prevent play. Call off the UI thread with a deadline;
serialize changes and refresh from the provider after errors or external changes.
Enforce the deadline on the whole child process group: stock Brick has no
`timeout` utility to bound its native helpers.

| Arguments | Result |
| --- | --- |
| `describe` | Current groups and controls plus availability of dedicated status commands |
| `get ID` | `{"id":"brightness","value":4}` |
| `set ID VALUE` | Same shape, only after confirming the OS reports the requested value |
| `battery status` | `{"percent":83,"status":"Discharging"}` (Linux power supply status) |
| `wifi status` | `{"connected":true}` (connection, **not** internet reachability) |
| `bluetooth status` | `{"enabled":true,"devices":[]}`; includes known BlueZ devices while powered |
| `bluetooth scan` | Same after eight seconds of discovery; includes cached devices |
| `bluetooth pair ADDRESS` | Pair, trust and connect; return updated status |
| `bluetooth connect ADDRESS` | Trust and connect an already paired device; return updated status |
| `bluetooth disconnect ADDRESS` / `bluetooth forget ADDRESS` | Disconnect or remove via BlueZ; return updated status |

Example `describe` on the V:

```json
{
  "version": 1,
  "capabilities": {"battery.status": true, "wifi.status": true},
  "groups": [
    {"id": "network", "label": "Network", "settings": [
      {"id": "wifi.enabled", "label": "Wi-Fi", "type": "toggle", "value": true}
    ]}
  ]
}
```

Render groups in order. Use IDs, not labels, for requests. `toggle` accepts
`true` or `false`; `range` takes a decimal integer without leading zeroes,
with inclusive `min`, `max` and `step` (currently 0-based, step 1). Native
units are device-specific. The provider omits unreadable or invalid settings
and empty groups. `wifi.enabled` is the radio switch, independent of association;
a dedicated Wi-Fi screen can use it alongside `wifi status`. No scanning,
credentials, joining or forgetting networks in this first version. Switching
Wi-Fi off can disconnect SSH. Do not test writes remotely over that link.

## Bluetooth Apps trial

Build `retroflux-handheld` with both the `brick` and [versioned `alsa`](rg40xxv.md#build-handheld-for-the-rg40xx-v)
variants in the sibling repo. With the
[CI-pinned UI](../.github/workflows/check.yml) available to shui, run
`mise run bluetooth:apps` here. The command prints a fresh directory under
`dist/` with separate `brick/` and `rg40xxv/` trees. No card writes or boot
hooks. The Brick entry is `Apps/Retroflux/launch.sh`; the [V trial](rg40xxv.md#attended-apps-trial-not-a-boot-package)
keeps its entry and three-minute limit, including menu time. Preserve existing
trial data. Supply your own game in the app's `Roms/` directory. Run from the
stock Apps menu, not over SSH on top of a running menu.

1. Turn Bluetooth on, put the accessory in pairing mode, then choose **Scan
   for devices**. Select a device and verify its address before pairing.
   BlueZ owns bonds. The per-request agent supports Just Works only, not PINs
   or numeric comparison. Allow up to 45 seconds for pairing plus connection
   time. A failed connect can leave a successful bond; refresh before retrying.
2. Choose **Start Retroflux** to hand over the screen. The trial remembers
   the last audio and non-audio choices in `.bluetooth-audio` and
   `.bluetooth-input`. It retries only paired, trusted devices on launch or
   re-enable. Disconnect/forget in this screen clears the matching choice.
   No wake watcher or in-game hot switching. Pairing a controller does not
   add an external gamepad mapping to the sibling frontend.
3. Start with headphone volume low. The trial reuses BlueALSA or runs the
   firmware's A2DP source as a child until exit. For already connected
   headphones, choose **Use for game audio**. Only a matching playback PCM
   switches the frontend's `ALSA_CONFIG_PATH`; otherwise the normal output
   remains selected. No global ALSA changes. Check actual playback, volume,
   reconnect and return to speakers in an attended session.

`get bluetooth.enabled` and `set bluetooth.enabled true|false` control the
radio. Brick uses `hardwareservice`'s `bluetooth_turn_on`/`bluetooth_turn_off`
requests and checks rfkill and BlueZ; the V uses `Adapter1.Powered`. The
native helper uses GIO with a single system-bus connection per request. It
never becomes the default agent. A device entry looks like:

```json
{"address":"AA:BB:CC:DD:EE:FF","name":"Buds","paired":true,"trusted":true,"connected":true,"audio":true}
```

`audio` indicates the A2DP sink UUID, not playback readiness. Pass the full
colon-separated address, never a display name.

**Hardware checks (stock menus running, over SSH).** The Brick started
with rfkill off and no BlueZ adapter. `set bluetooth.enabled true` succeeded;
rfkill, `shmvar btswitch` and BlueZ agreed. The firmware started BlueALSA
with `-p a2dp-source`. The V was already powered; a temporary BlueALSA child
registered the same profile. Both helpers confirmed manager readiness and
both adapters advertised the Audio Source UUID. Concurrent scans returned
21 entries on Brick and 34 on the V, with `Discovering=false` afterwards.
The Brick ran from RAM because no card was mounted. Neither trial has yet
verified the interactive screen, pairing, playback or reconnect on hardware.

`mise run bluetooth:test` uses a private D-Bus with fake BlueZ and BlueALSA
interfaces. It requires a C compiler, GIO headers, `dbus-daemon` and PyGObject
for `/usr/bin/python3` (Ubuntu: `build-essential libglib2.0-dev dbus python3-gi`).

## Native interfaces and evidence

- **[Brick](brick.md), stock 1.1.1.** Require the stock `keymon` and
  `hardwareservice` session for controls. The early card hook normally lacks
  them. Read `shmvar` by name. Publish complete requests in `/tmp/system`
  without replacing pending files, wait for consumption, then check shared
  state. A timeout is not cancellation: the service may act later. Never edit
  `system.json`, write shared memory or manipulate LEDs or mixers directly.
  The audited `hardwareservice` (SHA-256
  `3ad9551c41ffd6fc37e30ae5d80893a24f78794315d0191261d0bf44108dbeca`)
  handles Wi-Fi at `0x401b3c`/`0x401d24`, volume and brightness at
  `0x401e70`/`0x401f14` (maxima 20 and 10), LED levels at
  `0x4021ac`/`0x4022a8`/`0x402330` (top, shoulders, Fn; maximum 10)
  and lighting enable at `0x40243c`. Association uses `wpa_cli` on `wlan0`;
  status may be unavailable when the supplicant is stopped. The native
  Wi-Fi toggle resets networking; don't use it just to obtain a lease.
  [Standalone startup](brick.md#background-networking-trial) reads existing
  preferences and requests missing services in the background. Revisit the
  handoff to live controls when testing provider writes.
- **[RG40XX V](rg40xxv.md).** NetworkManager's `nmcli` provides Wi-Fi device
  status and a radio toggle when networking is enabled. Don't turn global
  networking on or off, modify the menu's binary settings, or assume the MCU
  and volume helpers provide a configuration API.
- **Both.** Read capacity and status from the `axp2202-battery` power supply.
  The composed scripts returned `describe`, `get wifi.enabled`, `wifi status`
  and `battery status` on both devices over SSH. Outside the Bluetooth
  enable test above, no live **provider** writes were tested. A separate
  [Brick boot trial](brick.md#standalone-card-trials) reapplied the saved
  volume through the stock service and verified the resulting mixer state.
  Its two stock mixer initialization commands are not provider operations.
  Shared-state readback does not establish a physical effect or persistence
  after a menu transition or reboot. Confirm these separately in an attended
  Apps session before relying on changes.

## RG40XX V: reuse the buttons before adding sliders

These constraints apply to the **Apps trial** while stock helpers are active.
A standalone frontend need not reproduce the menu handoff or its save format.

Read-only audit on the [V image](rg40xxv.md) (`20260521`). The stock menu
exits for Apps. Its settings screen isn't a service. The [trial launcher](../platforms/anbernic/Retroflux.sh)
already follows Clock's `volumeCtrl.dge` convention; `.next` owns `mcuCtrl.dge`.
Don't run a second instance of either. The paths below are observations, not
instructions to write sysfs, drive the mixer or take over the serial port.

- **Volume ±:** the installed `/mnt/mod/ctrl/volumeCtrl.dge` (identical to
  `/usr/bin/volumeCtrl.dge`) reads `openbor_volume` under
  `/sys/class/power_supply/axp2202-battery/` at startup. Levels 0–10 map to
  `0,5,10,16,19,21,23,25,27,29,31` on card 0's `lineout volume` (vendor
  `tinymixer get 2`, ALSA numid 3). Don't infer the user's level from the mixer:
  under `dmenu.bin` the shared level was 0 while the mixer read 31.
- **MENU + Volume ±:** the same helper reads `brightness` in that directory
  on first use. Levels 0–7 map to LCD values `5,10,20,50,70,140,200,255` via
  `/dev/disp`; the helper skips applying the change on HDMI. The default
  input map matches the V's device tree (MENU 312, Volume + 115, − 114).
- **Shared levels aren't setters.** The helper caches both indices, applies
  changes itself and writes the indices back. The menu exports levels and
  re-reads them on the `/tmp/boot.ini` return path. A parallel setter risks
  the next button press jumping to the helper's cached value. First compare
  these two read-only attributes before/after button presses in an attended
  Apps session and after menu return. Check for a conflicting MENU action.
  If confirmed, expose status or shortcut hints, not writable sliders.
- **Stick RGB:** the menu held `/dev/ttyS5`. `mcuCtrl.dge` checks and loads
  `/mnt/data/dmenu/mculed_attr.ini` once at startup (180 bytes of binary
  settings plus CRC, not text). It uses cached settings for wake and joystick
  effects. No live configuration interface found. Don't send competing lighting
  commands while this helper is running. The mod's `mod_set/set.py`
  `handle_led` controls `work_led` and launch flags, **not** stick lighting.

Static references (SHA-256 prefixes and ARM addresses): `volumeCtrl.dge`
`3b42a5380059` at `0x110ac`, `0x11218`, `0x11e9c`, `0x114f4`, `0x13564`;
`dmenu.bin` `9a1b4dfff023` at `0x125a4`, `0x1261c`, `0x29a1a`, `0x2a4d8`;
`mcuCtrl.dge` `54857a37f0bc` at `main`, `setMcuLed_prepare`,
`mcuLed_wakeup_to_device` and `init_serial`. No physical button or LED
changes tested. These observations do not establish RG35XX Plus behavior.

### Saved settings versus live controls

The [cbepx Stock OS mod's H700 profile](https://github.com/cbepx-me/Anbernic-H700-RG-xx-StockOS-Modification/blob/9511ace9e40a6aea4d4cbf2d6a4215c3541ac2f4/Modify_System_Settings/mod_set/dmenu_attr.py#L464-L480)
matches the size and checksum of our 140-byte `/mnt/data/dmenu/dmenu_attr.ini`
capture. This is the menu's **saved** state, not the separate RGB file or a
live settings service. Compare the three readings from the menu session:

| Setting | Saved index | Shared index | Hardware reading |
| --- | --- | --- | --- |
| Brightness | 0 at `0x18` (UI level 1) | 5 | LCD backlight 5, matching index 0, not index 5 (140) |
| Volume | 0 at `0x24` | 0 | Lineout 31; not a measure of menu sound level |

Don't report the shared index as current brightness under the menu. It can
lag the running menu, and the file can lag an app. Neither alone tells us
what's on screen.

### Offline round-trip experiments (V, `20260521`)

**In the Apps trial, let the stock helper and menu handle changes.** Don't copy
levels back from a Retroflux preference file on exit. In particular, restoring
an app's *starting* levels would discard the user's *new* choices.

Replayed selected Thumb routines from the binaries above in Unicorn 2.1.4,
using copies of the two settings files. File operations and the shared
attributes ran in memory; display, mixer and serial calls were recorded, not
sent to hardware. The replay selected the normal Apps path, not a full boot,
SDL session, real input timing or power cycle.

| Point in the replay | Menu indices (brightness, volume) | Shared indices | Saved indices |
| --- | --- | --- | --- |
| Start without `/tmp/boot.ini` | 0, 0 | 0, 0 | 0, 0 |
| Raise both once in the menu | 1, 1 | 0, 0 | 0, 0 |
| Menu exits to app | — | 1, 1 | 1, 1 |
| Raise both once through `volumeCtrl.dge` | — | 2, 2 | 1, 1 |
| Menu loads with `/tmp/boot.ini` | 2, 2 | 2, 2 | 1, 1 |
| Next menu exit to app | — | 2, 2 | 2, 2 |

- **Return is not a save.** The loader (`0x12428`, `0x12598`) kept the saved
  indices for comparison, then imported each valid shared index independently.
  Missing or above-maximum values left the corresponding saved level alone.
  A file-only change lost to valid shared values. Starting without the marker
  before another save lost the app changes instead. Never manage that marker.
- **Round trip:** for all 88 starting pairs, stepped both up or both down
  (176 cases, including endpoints). Used the menu's button block (`0x132bc`),
  helper default key map and dispatch (`0x11750`, `0x11218`), and menu exit
  (`0x29874` → main loop → `0x2992c`). After the next save (`0x29834`), all
  pairs reloaded with the marker absent. No unrelated menu payload bytes
  changed. The panel and mixer requests matched the tables above.
- **Two writers:** after the helper reached `(2,2)`, replacing shared values
  with `(5,8)` and stepping both up yielded `(3,3)`, not `(6,9)`. With HDMI
  reported active, a brightness step advanced the cache but not the shared
  index; the next LCD step skipped a level. Don't promise continuous readback.
- **Input timing:** pressing MENU and + in separate samples, releasing + then
  MENU, changed brightness. Sampling both presses together and releasing +
  first changed volume instead. Test the chord separately from a MENU tap.

**RGB follows a different path.** Starting from the captured mode 7, the
menu's lighting key handler (`0x2a9ec`) previewed brightness 50 → 51 and speed
20 → 21. Leaving the lighting page (`0x2a650`) saved only those fields
(`0xa0`, `0xa4`) and the checksum. A fresh menu and fresh helper wake produced
the new frame; an already loaded helper replayed the old one. Across the eight
mode indices, menu startup and helper wake frames differed for mode 4 (off
versus solid in this fixture). Disabled lighting made helper preparation
return early. In separate tests, the menu and MCU helper both requested
**file removal** on a bad checksum; the menu wrote defaults. Keep both binary files under native ownership.

**Next attended test:** note the native levels, open Clock, compare shared
indices and hardware readings before input, step each once, then exit normally.
Compare the menu's displayed levels and saved file separately. Open Clock again
and verify the new starting levels, then reverse the steps and return. No
helper restarts, firmware edits or power tests are needed.

### What alternative firmware reuses

[BaseOS](https://github.com/pvaibhav/BaseOS/blob/9ec61bc4e829acc2b619063d4eb0bc12c6fd8de5/rootfs/src/charger-wait.c#L18-L35)
reads and restores LCD brightness through `/dev/disp` during charger boot.
No Brick-style runtime settings service was apparent in its rootfs. [NextUI](https://github.com/LoveRetro/NextUI/blob/b6ec1343c0a2636ddaf2502fde52cff237c67377/workspace/h700/libmsettings/msettings.c)
and [spruceOS](https://github.com/spruceUI/spruceOS/blob/d2bdcdf0c7bdb011326a02b0997b81fec5fae62a/spruce/scripts/platform/h700/AnbernicXXCommon.sh#L677-L745)
manage their own levels and drive the display and mixer directly. Their scales
are not the stock indices.

[muOS](https://github.com/MustardOS/internal/blob/a05b4843093eb5e0e1abc0044b74c727a325eab6/script/device/rgb.sh#L506-L593)
and [NextUI](https://github.com/LoveRetro/NextUI/blob/b6ec1343c0a2636ddaf2502fde52cff237c67377/workspace/h700/platform/led.c#L6-L27)
show that the MCU itself runs solid color, three breathing rates and two
variable-speed rainbow modes. No animation daemon is necessary. [NextUI's V tests](https://github.com/pvaibhav/NextUI/wiki/H700-port-08-Testing-status/d2319f5a1b94400bfe915dadb864e88ad9a68d71)
report one populated ring and a free serial port. That's a useful option for a
frontend with exclusive control, not evidence that we can share the port with
`mcuCtrl.dge` or preserve joystick-reactive effects in an Apps session.

## Provider tests

Run `mise run boot:test -- tg5040 rg40xxv` and `mise run boot:busybox -- tg5040 rg40xxv`
for the sandboxed command contract and simulated native writes. Never run a
device script directly on the host.
