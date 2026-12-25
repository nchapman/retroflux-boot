# Retroflux Device: one-shot settings provider

`mise run compose` produces `dist/retroflux-device-brick` and
`dist/retroflux-device-rg40xxv`. Each is a standalone POSIX shell script. Use
only the matching model's script as `retroflux-device` alongside the frontend.
The Brick package includes it; the RG40XX V is still an Apps trial, not the
RG35XX Plus boot target. Neither boot nor the frontend invokes it yet.
No daemon, startup changes, replacement key monitor or Retroflux settings
file. The OS owns all persistence.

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
  status may be unavailable when the supplicant is stopped.
- **[RG40XX V](rg40xxv.md).** NetworkManager's `nmcli` provides Wi-Fi device
  status and a radio toggle when networking is enabled. Don't turn global
  networking on or off, modify the menu's binary settings, or assume the MCU
  and volume helpers provide a configuration API.
- **Both.** Read capacity and status from the `axp2202-battery` power supply.
  The composed scripts returned `describe`, `get wifi.enabled`, `wifi status`
  and `battery status` on both devices over SSH. **No live writes tested.**
  Shared-state readback does not establish a physical effect or persistence
  after a menu transition or reboot. Confirm these separately in an attended
  Apps session before relying on changes.

Run `mise run boot:test -- tg5040 rg40xxv` and `mise run boot:busybox -- tg5040 rg40xxv`
for the sandboxed command contract and simulated native writes. Never run a
device script directly on the host.
