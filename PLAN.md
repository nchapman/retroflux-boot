# Retroflux Boot — plan

Retroflux Boot (`retroflux-boot`) is the device integration project for
**Retroflux Handheld** (`retroflux-handheld`), from startup through shutdown.
Today it handles launch, payload updates, recovery and boot screens. The
frontend lives in the sibling `retroflux` workspace. Boot consumes the binary
and depends on `retroflux-ui`; the frontend doesn't manage updates.

**Target: [a device contract for Handheld](docs/architecture.md).** Study
stock firmware to understand the hardware. Keep Linux, drivers and proven
mechanisms; design consistent behavior instead of inheriting each menu's
policy. This project supplies the device surface and platform backends.
Handheld supplies the player experience and game lifecycle. The proposed
session interface isn't part of today's packages.

**Build the reference implementation on [BaseOS on the RG40XX V](docs/baseos.md).**
We want the least ready-made frontend behavior so we can see exactly what
Retroflux must provide. Use the OS's generic handoff, not a stock override
or a fork. Test portability first on the [TrimUI Brick](docs/brick.md).
Keep the same V on
[stock Anbernic](docs/rg40xxv.md) as an independent compatibility target.
For stock ports, prove Apps behavior before replacing a menu.

**Existing packages, not the new runtime:** boot packages target the Brick (`tg5040`) and **RG35XX Plus**
(`rg35xxplus`), not the V. [Miyoo Mini and Mini Plus](docs/miyoo.md)
share a simulation-only `miyoo` scaffold. On one Brick, four temporary card
hooks tested direct boot and fallback without installing a package. No package
is ready for installation. See the [hardware plan](#10-staged-hardware-plan).

## 1. Shape

**[Standalone reference path](docs/baseos.md#standalone-boot-and-shutdown):** BaseOS → `System/launch_frontend.sh`
→ `retroflux-device-session` → `retroflux-handheld --device`. Shell checks
prerequisites and updates the payload. The runtime supervises one frontend,
not one process per game. Shell resolves the trial and requests shutdown
after the session stops. BaseOS owns OS updates, mounting and final hardware
shutdown. Its init respawns a returning launcher; guard against relaunch loops.
[Card ownership](docs/baseos.md#card-ownership) is separate: keep Retroflux on
verified TF2 or in RAM. Leave TF1 to BaseOS, including its normal writes.

**Existing stock paths:**

```
stock Linux + vendor launcher
  ├─ Apps → model-specific launcher → frontend → return to caller
  └─ boot hook (boot.sh)
       ├─ check prerequisites → update with shui when available
       ├─ payload/launch.sh → frontend
       └─ on return: resolve trial, sync, request shutdown
```

These stock entry points share a **frontend contract**, not a supervisor.
An Apps script must never source `boot/main.sh`, install an update or power
off on exit. Boot fallback is only for failures **before** a frontend
session. A successful first swap is an update signal, not evidence of working
controls, sound, power handling or save integrity.

| Session | What stock provides | What Retroflux Boot should own |
| --- | --- | --- |
| [Brick Apps](docs/brick.md#retroflux-under-stock-apps) | Power reached `mem` under `--local`. A separate fullscreen `--device` run played Pulse and returned to MainUI. | Inherit vendor input, `keymon`, settings and overlay. No second input or Power service. |
| [RG40XX V Apps](docs/rg40xxv.md#clock-launch-and-return) | Kernel controller; `.next` starts `mcuCtrl.dge`. The menu exits and its short-tap behavior is lost. | Keep the versioned ALSA build, 180 s trial limit and existing volume-helper guard. Clean up only our child. Never edit `.next` or restart the menu. |
| [Brick boot](docs/brick.md#standalone-card-trials) | A one-shot hook ran the frontend with stock helpers and matched stock audio settings on 1.1.1. | The packaged hook still handles only the virtual controller. Resolve §10 before shipping. |
| [Mini Plus stock Apps](docs/miyoo.md#next-target-stock-apps-on-the-mini-plus) | Firmware has a post-menu command path with stock keymon and audio setup. Not tested under the native menu. | First choice: observe an ordinary Apps launch, then reuse native SDL and MI_GFX. No replacement helpers or startup hook. |
| [Miyoo boot](docs/miyoo.md) | Observed Mini Plus firmware calling Onion’s `runtime.sh`, before stock UI setup. The Mini and standalone sessions remain unverified. | Simulate the runtime on an empty fixture. No installer, stock fallback, shui or update trials. |
| Anbernic stock boot | The V has a TF1 override; the Plus hasn't been inspected. Don't assume the Apps helpers run at boot. | Keep the override off the test card. Require model-specific evidence for prerequisites, storage and fallback. |

Rules:

- **Shell owns the sequence; shui owns pixels.** shui is a one-shot CLI: draw a
  screen, wait for a button or a child process, exit. No daemon, no IPC files —
  boot shows at most two screens, so the blank-between-screens problem the old
  LessUI daemon solved does not apply.
- **No images.** Nothing of ours is on screen only during a first install,
  before shui exists on the card; the vendor boot logo stays up. Every other
  screen is drawn by shui with the same toolkit, fonts and look as the app.
- **No boot-partition or boot-image writes.** No bootlogo replacement.
- **Group new launchers by vendor** (`platforms/anbernic/`, `platforms/miyoo/`, `platforms/trimui/`),
  with explicit model checks and exceptions in the scripts. Keep the existing
  boot directory names, package IDs and on-card paths stable.
- **Keep firmware knowledge out of the frontend.** Preserve today's launch
  and first-presentation contract (§6). Add device behavior through typed
  capabilities and events, not menu branches for each firmware (§9).
- **Keep hardware tuning out of boot.** No direct CPU, GPIO, mixer,
  radio, module, framebuffer or PMIC tuning in launcher scripts. Where an
  early hook skips required stock initialization, allow the exact verified
  [Brick 1.1.1 mixer sequence](docs/brick.md#standalone-card-trials) before
  playback. Check the firmware and controls first, verify the result and
  return to stock on mismatch. Leave user volume and persistence to stock.
- **Wait only for session prerequisites.** Never gate launch on Wi-Fi,
  association or DHCP. Don't start services just because they appear in a
  process list, or kill processes by name. Require a known owner for each
  action in each launch mode.

## 2. What LessUI taught us (kept / dropped)

Kept for boot packages: the Anbernic `dmenu.bin` on TF1; "the archive finishes the install" so first install and
update are one path; backup → extract → rollback; the Anbernic TF1/TF2 rule;
power off when the app exits, never fall through to stock mid-session; logs on
the card; running the boot script from RAM before modifying the card; shui's
command vocabulary and exit codes.

Dropped: the TrimUI internal launcher shim (→ stock card hook);
7z + bundled 7z binary (→ `tar.gz`, stock busybox `tar`); appended
binary blobs in `dmenu.bin` (→ plain script); `.tmp_update/updater` cpuinfo
dispatch (→ stock calls the runner directly); per-platform splash images and the
asset pipeline (→ shui); bootlogo replacement; shui's daemon and `/tmp` file
IPC (→ one-shot); generated launch.sh with awk-inlined hooks (→ hooks are
plain functions); `LESSUI_*` env names; Makefiles with per-platform branches.

## 3. shui — `shui/` (Rust)

### Dependencies

```toml
[dependencies]
retroflux-ui = { path = "../../retroflux/crates/retroflux-ui", default-features = false, features = ["gles"] }
sdl2 = "0.38"          # same pins as retroflux's workspace
glow = "0.18"
```

That is all it needs from retroflux. `retroflux-ui` renders; the SDL window +
GLES 2 context + glow loader is ~100 lines here (the same setup as
`apps/retroflux-handheld/src/display.rs`, minus video). If the app ever wants to
share that host code, promote it to a retroflux crate then — not now.

Path dependencies into the sibling checkout resolve `workspace = true`
inheritance from retroflux's root, so nothing is duplicated. This repo keeps
its own `Cargo.lock` (`--locked`); shared crates may pin different patch
versions than the app — harmless, they are separate processes. Rust 1.99.0 via
mise, same as retroflux.

### Screens

| Command | Does | Exit |
| --- | --- | --- |
| `shui message TEXT [--subtext TEXT] [--timeout S] [--confirm L] [--cancel L]` | Status, error or confirmation. Buttons make it wait; otherwise returns after `--timeout` (default 2 s) | 0 confirm · 2 cancel · 3 menu · 124 timeout |
| `shui progress TEXT [--subtext TEXT] -- CMD [ARG…]` | Animated bar, "Do not power off", while CMD runs; CMD's stdio passes through | CMD's status |
| `shui list --title T [--confirm L] [--cancel L]`, items on stdin as `value=label` | Selection list; prints the chosen value | 0 select · 2 cancel · 3 menu |

Built from `retroflux-ui` elements: centered `column` of `text` (title),
`paragraph` (subtext, gray), a `row` of pills for buttons (`background` +
`radius`, "A  OK" / "B  Cancel"), and for `progress` a track with a bouncing
fill redrawn on a tick. Inter Tight is embedded in `retroflux-ui`. A small
palette here matches the app's; promote it to `retroflux-ui` if the app wants
to share. `list` is not needed for v1 boot; it exists so a boot menu (hold MENU
→ Retroflux / Stock / Reinstall from archive) is a shell change later. No
`keyboard`.

### Input and desktop loop

SDL joystick with the Brick's button numbers (A, B, MENU — the same values as
`apps/retroflux-handheld/src/input.rs`), keyboard equivalents (Z / X / Esc) for
the desktop, and a per-family table when rg35xxplus arrives.
`mise run shui:run -- message "Update failed" --subtext "Keeping the previous version" --confirm OK`
opens a 1024×768 window — the whole look-and-feel loop happens on the desktop.

### Headless, build, smoke

- `--headless` runs the CLI and state machine without SDL: `message --timeout 1`
  → 124, `progress -- sh -c 'exit 3'` → 3. Unit-tested on the host and run
  under QEMU.
- `tools/build.sh` cross-compiles with the same SDK retroflux uses
  (`union-tg5040-toolchain`, digest-pinned): reuse `../retroflux/target/brick/sdk-*`
  if present, else extract it from the image (`docker create` + `docker cp`,
  never run). Same env (`CC`, `AR`, linker, `PKG_CONFIG_*` for sdl2), rust-lld
  via `-B` because the SDK's GNU ld rejects Rust's AArch64 notes, stripped.
  Output `dist/shui`.
- `mise run shui:smoke`: `qemu-aarch64 -L <sysroot> dist/shui … --headless`
  checks linking, exit codes and the `progress -- CMD` contract. No pixels.

## 4. Shell — `boot/lib.sh` + `platforms/<family>/platform.sh` + `boot/main.sh`

Sections 4–5 describe existing stock packages. The [proposed BaseOS layout](docs/baseos.md#handoff-and-recovery)
has a different entry point, card selection and failure path.

Packaged by `tools/compose.sh`: `cat` the three into one self-contained
`dist/boot-<family>.sh` (POSIX sh; stock is busybox ash). That composed file is
the only thing that ships and the only thing the tests run.

**Boot sequence.** Check for the family's vendor binary before doing any work.
Copy the running script to private temporary storage. Require a positive
family-specific model check. Use the family fallback on a mismatch, missing
storage or no payload, backup or archive. Open the boot log, recover an interrupted
directory swap if necessary, then check session prerequisites. The old shui
wraps extraction when present; otherwise run tar directly. Validate the staged
family, version, executables and matching handoff copy before renaming the
system to `.prev` and the stage into place. Restore the old directory if the
second rename fails. Discard a bad archive to avoid retrying on every boot.

If no payload is available, use the family fallback. Otherwise
export the environment (§6), run optional `auto.sh`, launch once, log the exit,
sync, request `poweroff` and wait for shutdown. Never return to the vendor UI
after a frontend session, even if shutdown fails. Update errors have a 30 s
prompt limit. This is not a watchdog for a hung process.

A current system alongside `.prev` is a trial. Defer further archives and
handoff refresh until it resolves. After the frontend exits, check the private
RAM marker once, not the exit status. After a first presentation, retire the
backup by rename before deleting it. Otherwise restore the old directory for
**next** boot, not a second launch. Loss of power before finalization retries
the trial. Neither rename nor `sync` guarantees FAT durability. First install
has no prior version, so set up its handoff immediately.

### Handoff per family

**tg5040** — `System/starts/retroflux.sh` is the composed script. On stock
1.1.1, `runtrimui.sh` calls this synchronously before the vendor UI stack.
Return to the caller on fallback; never re-exec it. Require the virtual
`TRIMUI Player1` controller before installation or launch. Start the stock
`trimui_inputd` only when absent and bound the wait for an event node. Refresh
the card hook only from the matching `retroflux.sh` copy, never a legacy
firmware installer. No internal firmware writes.

**rg35xxplus** — `dmenu.bin` is the composed script. Require mounted TF1.
Use `/mnt/mmc` directly if it has a system, backup or archive. Otherwise use
`/mnt/sdcard` if mounted, or try mounting TF2 there as vfat then exfat. Never
unmount an existing card or redirect a vendor path with a symlink. Refresh
TF1's `dmenu.bin` via a temporary file.

**miyoo** — simulate `.tmp_update/runtime.sh` on `/mnt/SDCARD`. The observed
Mini Plus firmware retries this script on return; without it the updater
branch deletes the directory after the updater returns. On refusal, wait
rather than retrying or changing the card to force stock. This is not a
recovery solution. Require SStar and a known panel; check
for Mini Plus separately. [The ARMv7 adapter](platforms/miyoo/launch.sh)
supplies the LessUI path and model variables to `retroflux-miyoo --lessui`.
Use `.retroflux/miyoo` for the system but keep frontend preferences under
`.userdata/miyoomini`. No ARM64 shui, handoff refresh or trial updates.
See [the scaffold notes](docs/miyoo.md) for assumptions and blockers.

## 5. On-card layout, archive, zips

```
<STORAGE>/                      /mnt/SDCARD (tg5040, miyoo) · /mnt/mmc or /mnt/sdcard (rg35xxplus)
├── Roms/ Bios/ Saves/          user content — never touched by updates
├── .userdata/<family>/         settings, logs, auto.sh — never touched
├── Retroflux.tar.gz            update archive (consumed on next boot)
└── .retroflux/<family>/        the swap unit; archive root = these contents
    ├── boot.sh                 = dist/boot-<family>.sh
    ├── shui                    from this repo's build (except miyoo)
    ├── PLATFORM  VERSION       package identity and wrong-archive guard
    ├── retroflux.sh, dmenu.bin or runtime.sh   handoff copy, identical to boot.sh
    ├── launch.sh               payload/launch.sh or the Miyoo adapter
    └── retroflux-handheld or retroflux-miyoo, optional lib/
```

`payload/launch.sh`: `cd "$RETROFLUX_SYSTEM"; exec ./retroflux-handheld --device`.
How the frontend is started on a device is this repo's business.

`tools/package.sh` takes the Retroflux Handheld build directory (`retroflux-handheld`,
`lib/`; default `../retroflux/target/brick` from `mise run handheld:build -- brick`
in the sibling workspace) plus `dist/shui` and writes:

| Family | `dist/retroflux-boot-<ver>-<family>.zip` |
| --- | --- |
| tg5040 | `System/starts/retroflux.sh`, `Retroflux.tar.gz`, `README.txt` |
| rg35xxplus | `dmenu.bin`, `Retroflux.tar.gz`, `README.txt` |
| miyoo (scratch only; `../retroflux/target/miyoo`) | `.tmp_update/runtime.sh`, `Retroflux.tar.gz`, `README.txt` |

Proposed Brick install: preserve `System/starts/retroflux.sh`'s relative path
and place the archive at the card root. Subsequent updates use only the archive.
Pre-rename hooks require the old executable name and discard a new archive
as incomplete. Replace the hook along with the archive for that transition.
RG35XX Plus — copy `dmenu.bin` to TF1 root and the archive to TF2 root, boot.
First install is silent (stock logo) because shui arrives inside the archive.

## 6. Environment contract (exported before `launch.sh`)

```
RETROFLUX_DEVICE=brick
RETROFLUX_STORAGE=/mnt/SDCARD
RETROFLUX_SYSTEM=/mnt/SDCARD/.retroflux/tg5040
RETROFLUX_READY=/tmp/retroflux-boot.XXXXXX/ready  # trials only, fresh mktemp directory
```

The launcher uses the system directory; the frontend reads the device and
absolute card root, deriving `Roms/`, `Saves/Retroflux/` and
`.userdata/tg5040/Retroflux/` for compatibility with existing cards. No
LessUI variables are required. An optional `ready\n` write after the first
presentation is best effort: failure logs a diagnostic and conservatively
rolls back at session end, never interrupts play or blocks a waiting launcher.

### Device configuration

**Decide ownership per capability and launch mode.** Document stock behavior,
then delegate, implement, observe or omit the capability. Keep one writer.
The [proposed device session](docs/architecture.md#one-surface-several-implementations)
provides consistent behavior without mirroring the stock menu's private files
or requiring users to launch it.

The current [Retroflux Device](docs/device.md) providers are one-shot proxies
to the running OS. The Brick and RG40XX V providers describe available controls and
read back native state. The optional Apps trial uses shui for Bluetooth before
launching the frontend. The frontend will own in-session device screens.
Standalone boot can restore skipped stock prerequisites (§1), not manage
user preferences. Keep physical device controls separate from frontend
preferences and game mappings. No Miyoo provider yet.

### Device settings on stock firmware — Brick and RG40XX V

**Goal:** use one **Settings → Device** screen in Retroflux without visiting
stock settings or running a separate configuration app. The [reference rollout](docs/architecture.md#delivery-and-acceptance)
starts on BaseOS. The comparison below covers **stock only**. Use the
[existing providers](docs/device.md) as early fixtures, then verify each
stock port under Apps before any boot hook. The target column is planned.

| Row | Brick today | RG40XX V today | Target interaction |
| --- | --- | --- | --- |
| Brightness | Native 0–10, read verified | Stock MENU + Volume ± helper; no reliable live getter | Slider and physical shortcut agree |
| Volume | Native 0–20, read verified | Stock Volume ± helper; no provider slider | Slider and buttons control the active output |
| Wi-Fi | `shmvar` / `hardwareservice` and `wpa_cli` | NetworkManager `nmcli` | Connection summary → toggle, scan, join, reconnect, forget |
| Bluetooth | Native power-on and BlueZ discovery verified | BlueZ discovery verified with radio already on | Connection summary → toggle, scan, pair, connect, disconnect, forget |
| LED lighting | Enable and three levels readable | Stick ring owned by `mcuCtrl.dge` in Apps | One on/off switch; preserve existing levels |
| Sleep after | Stock power policy; no timeout control yet | No verified safe automatic sleep path | Off or a short list of idle intervals, only when enforceable |
| Time zone | Not implemented | Not implemented | Searchable region/city selection and local time preview |
| Device information | Battery and charging state verified | Battery and charging state verified | Read-only model, firmware, Retroflux version and battery |

Wi-Fi status reads work on both. Provider writes for Wi-Fi, brightness,
volume and LEDs have only been simulated. The standalone Brick trial separately
reapplied the saved volume through `hardwareservice`; it didn't test changing
levels through the provider. Bluetooth pairing, audible output and reconnect
still need real accessories. Don't equate a discovered controller with working
in-game input. No codec, RGB effect, mixer, clock-speed or power-policy editor.

#### Ownership and failure behavior

- **This repo:** the proposed `retroflux-device-session` supervises Handheld
  for standalone ports. Adapt verified one-shot `retroflux-device` providers
  and native helpers behind it on stock. Extend `describe` with
  capabilities for supported operations, choices and read-only values. The
  existing `wifi.status` flag alone must not imply that joining is supported.
  Keep existing v1 requests compatible; document new shapes in [device.md](docs/device.md)
  and test them before the adapter depends on them. Serialize writes, enforce
  deadlines and refresh applied values on release, screen entry, wake and
  after errors. A timeout doesn't prove a write was cancelled.
- **Retroflux workspace:** render the screen, keyboard and confirmations.
  Run the client off the UI thread and coalesce pending slider targets.
  Show a retryable error rather than saving an unconfirmed change. Hide unsupported
  rows; show shortcuts instead of fictional sliders. A missing provider must
  not delay startup or block play.
- **One writer per control, per launch mode.** If the OS applies and remembers
  a value, use it directly. If it only applies it, remember the last confirmed
  value. Otherwise own both only after verifying exclusive hardware access.
  Store Retroflux-owned values under the device's `.userdata` tree, scoped by
  model, outside the update swap, frontend preferences and game mappings.
  Validate on load, replace atomically and reapply at session start or wake
  only where needed. Never replay stale settings over stock helpers, patch
  menu files or put credentials in this store. Device policy belongs in the
  runtime, not the updater or launch scripts.

#### Stock compatibility checks by feature

1. **Connect the frontend to the session.** Start with Device information,
   battery and connection status. Exercise the same screen through the adapter
   with both real `describe` shapes and missing, malformed and older providers.
   Verify navigation, Back, focus after refresh and continued play without a
   provider. Keep the pre-launch Bluetooth trial until the replacement works.
2. **Finish physical controls.** On Brick, change and restore brightness,
   volume and lighting in an attended session. Compare native readback with
   the panel, audible output and LEDs. Alternate sliders and buttons; the next
   press must not jump. On the V, verify the helper shortcuts and MENU chord
   during gameplay. Keep Apps shortcut-only where appropriate. For standalone
   mode, prove exclusive display, mixer and MCU ownership before adding V
   sliders or the ring switch. Don't stop stock helpers to make Apps tests pass.
3. **Finish Wi-Fi on both.** Use the existing supplicant on Brick and
   NetworkManager on the V. Prove each can save and forget a network without
   the stock menu. Start with open and personal-password networks. Distinguish
   saved, connected and available networks; handle duplicate names, wrong
   passwords, cancellation and an empty scan. Pass secrets privately, never in
   arguments, logs or responses. Verify reconnect after relaunch and removal
   after forget. Test radio-off and network changes locally, not over Wi-Fi SSH.
4. **Move Bluetooth into Device.** Reuse the shipped BlueZ operations. Test
   with a named headset and controller on each model. Confirm trust, reconnect
   on launch, explicit disconnect and forget. Move the trial's audio selection
   into the session: reopen playback on the confirmed headphone PCM and return
   to speakers on loss. Verify audible sound, volume and uninterrupted gameplay.
   Handle gamepad mapping and hotplug in the frontend, not the radio provider.
   Remove the extra shui prompt only after these paths work in the frontend.
5. **Add time zone, then sleep.** Check available zone data and OS setters.
   If no reliable setter exists, persist a validated zone ID and apply it to
   the Retroflux session; verify local timestamps across a daylight-saving
   boundary without changing the hardware clock. For sleep, first prove the
   [power and wake checks](#11-verification-criteria) per model. Use one idle
   timer, reset on input, and never sleep during saves, updates or an active
   settings operation. Verify pause, wake, input reset, audio and radio recovery.
   Screen blanking isn't suspend. Leave the row out where safe sleep is unresolved.
6. **Sign off separately per model and launch mode.** Run `mise run check`,
   including both Bubblewrap matrices and private D-Bus tests, plus the
   frontend's headless tests. In an attended Apps trial, change settings,
   play, save, quit and relaunch. Verify the intended persistence, fallback on
   missing services, and clean helper teardown. Record firmware, results and
   remaining limitations in [device.md](docs/device.md). Standalone support
   additionally requires the [boot and recovery gates](#10-staged-hardware-plan);
   an Apps pass is not a boot pass.

## 7. Repository

See [README.md](README.md) for setup and [mise.toml](mise.toml) for the task
definitions. CI checks out the sibling frontend at a pinned revision. The
generated boot scripts, cross-build cache and archives are not tracked.

## 8. Testing

- shui: CLI and layout tests, headless process tests, then QEMU smoke against
  the SDK sysroot. Pixels and real input still need verification.
- `tests/run-boot.sh`: only run the composed scripts inside Bubblewrap. Each
  fixture has private firmware, mount points and recording stubs. Exercise
  installation, update and rollback, missing firmware, stock fallback, hooks,
  app exit, Brick input readiness and the Anbernic card policy. Never run device code
  directly on a development host.
- Run the boot matrix twice: host tools and BusyBox `sh`, `strings`, `tar`
  and `gzip`. Other tools may be native or stubs. Exercise `tools/discover.sh`
  separately with populated and sparse read-only Bubblewrap fixtures.
- `mise run docker:test` (local integration): native BusyBox in a scratch
  container, actual Brick ZIP, AArch64 shui and frontend under QEMU with SDK
  libraries. No privileged container, host bind mounts, binfmt or boot scripts.
  See [README.md](README.md) for setup and limits.
- `tests/test-package.sh`: inspect all zip layouts and the nested archives,
  compare with the composed scripts and uncompressed deployment, and verify
  that symlinked sources and destinations are rejected.

## 9. Retroflux-side work

The [Handheld integration plan](docs/architecture.md#what-changes-in-retroflux)
adds an optional device client to the shared handheld session, a portable UI
model, lifecycle acknowledgements and input/audio recovery. Handheld consumes
an inherited connection; it doesn't launch a device helper or detect BaseOS.
Keep SDL, graphics and core ownership in the app. No new boot runtime or
vendor dependency for desktop or mobile.

1. The SDL host implements §6 including optional readiness. The V launchers
   supply `RETROFLUX_DEVICE=rg40xxv` with a [profile](platforms/anbernic/rg40xxv.json)
   in `RETROFLUX_PROFILE`. Boot owns the model mapping; the player only checks
   the matching ID and consumes the declared layout. The
   [RG40XX V Apps trial](docs/rg40xxv.md) uses an isolated
   storage root and returns to the calling menu instead of running boot policy.
   Build it with `mise run handheld:build -- alsa`, not the Brick
   binary: the firmware requires versioned ALSA imports for audio.
2. The [live BaseOS trial](docs/baseos.md#live-trial-on-172) stages Handheld,
   the matching Pulse core, SDL2 and a bounded supervisor with
   `tools/baseos-trial.sh`. Storage defaults to RAM; attended sessions can
   [keep Pulse progress on TF2](docs/baseos.md#keep-pulse-progress-on-tf2).
   With `--standalone`, stage the persistent V launcher and `h700/`
   payload instead. It requests orderly shutdown on clean exit and returns
   to Pause after a saved game shutdown. Neither mode is an update package.
   The stock packager doesn't copy `Cores/`.
3. Later: `Platform::Rg35xxPlus` (input map, Mali GLES via SDL2, bundled
   `libSDL2`) — a frontend port, tracked there; its `platform.sh` and shui
   input table are developed here against a stub payload meanwhile.

### Runtime preferences

The sibling [Handheld renderer](https://github.com/nchapman/retroflux/blob/efa1540df3fbb94ab66b2100bd19b76811a82c52/docs/handheld.md#choose-a-renderer)
already selects by capability, not firmware name. Use OS-provided Vulkan
on BaseOS or any other firmware only when a hardware GPU supports the
required features and can present frames. A working loader or
CPU device (Lavapipe) isn't enough. Log why a renderer was skipped and fall
back to GLES or a native backend such as MI_GFX where available. Don't bundle
GPU drivers or change system graphics configuration.

Leave preferences unset for automatic selection. Launchers may supply defaults
when hardware tests justify them, but preserve user overrides. For example,
`export RETROFLUX_RENDERER="${RETROFLUX_RENDERER:-gles}"` would prefer GLES,
not require it. Keep proposed audio buffering, vsync and rotation preferences
independent of the renderer rather than tying them to firmware flags such as
`--onion` or `--lessui`.

## 10. Staged hardware plan

Host packaging, rollback, shui and headless ARM smoke tests exist. The gates
below are per device and firmware, not a single family-wide sign-off. Use
attended, separately approved trials with isolated games and saves. No boot
changes, power tests or installs are implied by this plan.

### Reference port and portability

1. **RG40XX V on BaseOS.** Follow the [launch and recovery checks](docs/baseos.md#first-acceptance-checks)
   on a dedicated spare card, not the stock Apps card. Live launch, framebuffer
   capture, Pulse, PCM playback and interruption were exercised; confirm panel,
   sound and controls in person. Cold boot and orderly shutdown remain separate
   gates. No stock hook or OS modifications by Retroflux.
2. **Device runtime.** Follow the [acceptance sequence](docs/architecture.md#delivery-and-acceptance):
   physical controls and feedback, coordinated power and lifecycle, then
   connectivity. Exercise failure paths in simulation before attended tests.
3. **Brick portability.** Use stock provider fixtures throughout development,
   then verify the same UI and client on the Brick with its own backends.
   A successful port need not expose every feature. No result transfers to
   stock Anbernic, the Plus or another H700 image without its own checks.

### Additional gates for stock ports

1. **Verify a full Apps session.** Observe a manual launch, game, Quit Game,
   MENU at the library root and a working stock menu afterwards. Check clean
   exit before any deadline, helper lifetimes, save reload and no leftover
   processes. On Brick the fullscreen Apps round trip worked; still check
   save reload and helper lifetimes. On the V keep the [trial](docs/rg40xxv.md#attended-apps-trial-not-a-boot-package)
   unchanged: status 124 verified timeout, not Quit. On the Mini Plus,
   establish the [stock Apps contract](docs/miyoo.md#next-target-stock-apps-on-the-mini-plus)
   before considering an early runtime. Treat rendering, audio buffering and
   storage as separate choices, not properties of a custom firmware.
2. **Separate power policy from gameplay.** On Brick distinguish [LCD off
   from real suspend](docs/brick.md#next-attended-power-checks) in separate
   fullscreen Apps and standalone trials. Keep stock `keymon` as the sole
   Power handler in those trials; [coordinated suspend](docs/architecture.md#power-is-a-negotiated-transition)
   needs a separate ownership and safety decision. If gameplay advances in
   the dark, investigate a pause/resume signal to the shared host, not a
   second suspend request. On the V, [direct `mem` worked](docs/rg40xxv.md#manual-suspend-during-gameplay)
   but taps did nothing in both tested apps. Check for a vendor-supported
   trigger first. Only consider a V-only, session-scoped observer if it can
   coexist with the helper's hold and low-voltage shutdown. Our own release
   event doesn't prove the helper cleared its held flag. Without that proof
   and wake-event suppression, leave taps unsupported. No common listener.
3. **Decide whether boot is viable.** Prefer an entry after stock setup if
   one can be verified without replacing firmware. Otherwise, on Brick map
   every skipped step to a safe prerequisite or an explicit limitation.
   Build on the [one-shot trials](docs/brick.md#standalone-card-trials), not
   a clone of `runtrimui.sh`. Check audio across saved levels. For now,
   [start networking in the background](docs/brick.md#background-networking-trial)
   using stock services and read-only preferences. Revisit ownership with
   settings writes; verify saved Wi-Fi off, late association and lease renewal.
   Account for settings, warning display and its dependencies, thermal
   protection and shutdown during updates.
   On the V resolve MCU and volume-helper ownership outside `.next`, use
   `/run` for private RAM files and verify fallback to the original binary.
   If essential policy can't be preserved, keep that device Apps-only.
4. **Prove boot and recovery on a spare card.** First verify prerequisites
   and return to stock without an update. Then separately test cold install,
   fullscreen input and sound, Quit to orderly shutdown, update progress,
   failed-trial rollback and removal of our hook. Confirm user data survives.
   Don't count on SSH, USB or a second launcher for recovery.

## 11. Verification criteria

- **Sleep:** never during a save or update. Compare boot ID, suspend counters,
  kernel `mem` duration and resume, frontend/helper PIDs and active PCM. Check
  video, input, volume and **audible** recovery, no unintended second sleep
  and clean exit. A running PCM or a disconnected SSH session isn't sufficient. Stop
  on failed wake or unexpected shutdown. Don't force low battery or thermal
  trips, or infer tested shutdown behavior from static analysis.
- **Frontend:** keep save recovery ([#21](https://github.com/nchapman/retroflux/issues/21)),
  audio transitions ([#20](https://github.com/nchapman/retroflux/issues/20))
  and any required game pause/input reset in Retroflux. Don't delete saves,
  change mixer settings or suspend the frontend process to mask problems.
- **New models:** inspect stock first. Verify model tokens, launcher and
  fallback, commands, `tar` with gzip, executable mounts, temporary storage,
  helpers, input, display and audio. The Plus needs its own frontend port,
  shui input map and TF1-only and TF1+TF2 tests; don't relax its model guard
  or reuse the V's results as proof.

## 12. Decisions (change here if you disagree)

| | Choice | Alternative |
| --- | --- | --- |
| shui lives | here, `shui/` crate, path dep on `../retroflux/crates/retroflux-ui` | git dep at a pinned rev (how the emulator ports pin the SDK) for releases |
| Window/GLES setup | ~100 lines in shui | promote the app's `display.rs` to a retroflux crate and share |
| First install | silent; shui arrives in the archive | extract shui first so it can show progress |
| Family ids | `tg5040`, `rg35xxplus`, `miyoo` (handoff/toolchain/storage keys); model checks are separate | `brick/` — cosmetic rename |
| No payload | use the verified fallback for that entry point; BaseOS has no stock menu to return to | one-shot recovery or orderly shutdown |
| Project names | Retroflux Boot for launch and recovery; Retroflux Handheld for the SDL frontend | Device names identify build targets, not apps |
