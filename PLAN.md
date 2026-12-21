# Retroflux Embedded — plan

*(Working name. The directory is still `retroflux-bootstrap`; rename when ready —
nothing here depends on the path.)*

Everything that runs on a handheld **around** the emulator: getting control at
boot, updating, and the device's own screens. Stock Linux owns PID 1,
services, drivers, networking, power management and hardware policy.
Retroflux stays what it is — an emulation frontend and its crates. This project
consumes its binary and depends on `retroflux-ui`; retroflux never learns what
an update or boot message is.

First two families: **TrimUI Brick** (`tg5040`) and **Anbernic RG35XX Plus**
(`rg35xxplus`). Host scaffold and ARM smoke tests implemented. A logging-only
[Brick firmware 1.1.1 hook](docs/brick.md#what-ran-at-the-card-hook) ran and
returned to stock. Neither packaged boot path has been verified on hardware.

## 1. Shape

```
stock firmware
  └─▶ boot.sh (shell, one per family)              ← owns the sequence
        handoff · device detect · storage · session prerequisites · update · run frontend · request shutdown
        │
        └─ calls shui (Rust, this repo, retroflux-ui) whenever a screen is needed   ← owns pixels
              message · progress · list
        └─ execs payload/launch.sh → retroflux-brick --device (built by retroflux)
```

Rules:

- **Shell owns the sequence; shui owns pixels.** shui is a one-shot CLI: draw a
  screen, wait for a button or a child process, exit. No daemon, no IPC files —
  boot shows at most two screens, so the blank-between-screens problem the old
  LessUI daemon solved does not apply.
- **No images.** Nothing of ours is on screen only during a first install,
  before shui exists on the card; the vendor boot logo stays up. Every other
  screen is drawn by shui with the same toolkit, fonts and look as the app.
- **No boot-partition or boot-image writes.** No bootlogo replacement.
- **One directory per family.** `platforms/<family>/` holds its facts, hooks and
  handoff files. Adding a family touches nothing else.
- **Retroflux knows only its environment and first presentation** (§9).
- **No system tuning at launch.** No CPU, GPIO, mixer, radio, module,
  framebuffer or PMIC changes. Start only the Brick's vendor input helper
  if needed; see the evidence in [the firmware audit](docs/brick.md).

## 2. What LessUI taught us (kept / dropped)

Kept: the Anbernic `dmenu.bin` on TF1; "the archive finishes the install" so first install and
update are one path; backup → extract → rollback; the Anbernic TF1/TF2 rule;
power off when the app exits, never fall through to stock mid-session; logs on
the card; running the bootstrap from RAM before modifying the card; shui's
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
`apps/retroflux-brick/src/display.rs`, minus video). If the app ever wants to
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
`apps/retroflux-brick/src/input.rs`), keyboard equivalents (Z / X / Esc) for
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

Packaged by `tools/compose.sh`: `cat` the three into one self-contained
`dist/boot-<family>.sh` (POSIX sh; stock is busybox ash). That composed file is
the only thing that ships and the only thing the tests run.

**Boot sequence.** Check for the family's vendor binary before doing any work.
Copy the running script to private temporary storage. Require a positive
vendor model string (`Trimui Brick` or `RG35xxPlus`); otherwise return to
stock without touching the card. Select storage and return to stock if there
is no payload, backup or archive. Open the boot log, recover an interrupted
directory swap if necessary, then check session prerequisites. The old shui
wraps extraction when present; otherwise run tar directly. Validate the staged
family, version, executables and matching handoff copy before renaming the
system to `.prev` and the stage into place. Restore the old directory if the
second rename fails. Discard a bad archive to avoid retrying on every boot.

If no payload is available, resume stock via the family hook. Otherwise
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

## 5. On-card layout, archive, zips

```
<STORAGE>/                      /mnt/SDCARD (tg5040) · /mnt/mmc or /mnt/sdcard (rg35xxplus)
├── Roms/ Bios/ Saves/          user content — never touched by updates
├── .userdata/<family>/         settings, logs, auto.sh — never touched
├── Retroflux.tar.gz            update archive (consumed on next boot)
└── .retroflux/<family>/        the swap unit; archive root = these contents
    ├── boot.sh                 = dist/boot-<family>.sh
    ├── shui                    from this repo's build
    ├── PLATFORM  VERSION       package identity and wrong-archive guard
    ├── retroflux.sh or dmenu.bin   named handoff copy, identical to boot.sh
    ├── launch.sh               = payload/launch.sh (this repo)
    └── retroflux-brick  lib/ … payload, from the retroflux build
```

`payload/launch.sh`: `cd "$RETROFLUX_SYSTEM"; exec ./retroflux-brick --device`.
How the frontend is started on a device is this repo's business.

`tools/package.sh` takes the retroflux payload directory (`retroflux-brick`,
`lib/`; default `../retroflux/target/brick`) plus `dist/shui` and writes:

| Family | `dist/retroflux-<ver>-<family>.zip` |
| --- | --- |
| tg5040 | `System/starts/retroflux.sh`, `Retroflux.tar.gz`, `README.txt` |
| rg35xxplus | `dmenu.bin`, `Retroflux.tar.gz`, `README.txt` |

Proposed Brick install: preserve `System/starts/retroflux.sh`'s relative path
and place the archive at the card root. Subsequent updates use only the archive.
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
- `tests/test-package.sh`: inspect both zip layouts and the nested archives,
  compare with the composed scripts and uncompressed deployment, and verify
  that symlinked sources and destinations are rejected.

## 9. Retroflux-side work

1. The SDL host implements §6 including optional readiness. Sibling `a0ccb9a`
   adds `RETROFLUX_DEVICE=rg40xxv` alongside `brick`, preserving `--lessui`
   and `--local`. The [RG40XX V Apps trial](docs/rg40xxv.md) uses an isolated
   storage root and returns to the calling menu instead of running boot policy.
   Build it with `mise run rg40xxv:build` (sibling `4283b87`), not the Brick
   binary: the firmware requires versioned ALSA imports for audio.
2. Optional: a package task that stages just `retroflux-brick` + `lib/` for
   this repo (today `brick-package.sh` makes a LessUI tool pak).
3. Later: `Platform::Rg35xxPlus` (input map, Mali GLES via SDL2, bundled
   `libSDL2`) — a frontend port, tracked there; its `platform.sh` and shui
   input table are developed here against a stub payload meanwhile.

## 10. Phases

0. **Scaffold**: repo, tasks, shell (`compose.sh`, both `platform.sh`, `lib.sh`,
   `main.sh`), `package.sh`, `deploy.sh`, tests with stub shui and payload;
   `shui` crate skeleton with `cli.rs`, `--headless`, unit tests.
   Exit: `mise run check` green.
1. **shui screens**: window + GLES + joystick, `message`/`progress`/`list`,
   desktop loop, cross-build, QEMU smoke. Exit: each screen looks right at
   1024×768; `shui:smoke` passes.
2. **Brick on hardware**: verify the minimal stock handoff and
   package against `../retroflux/target/brick`. Exit on a
   stock Brick: fresh install boots Retroflux; archive update shows progress and
   works; Quit powers off; removing our startup hook boots stock; logs on card.
3. **RG35XX Plus**: after the frontend port — `rg35xxplus/platform.sh`, shui
   input table, packaging on a Plus with TF1+TF2 and TF1-only.

Later: boot menu via `list` (hold MENU). Investigate missing hardware
behavior only after measuring the stock firmware.

## 11. Verify on hardware (first contact)

- Both: run `tools/discover.sh` manually on stock firmware first. Verify model
  tokens, command availability (`mktemp`, `cmp`, `strings`, `tar`, `poweroff`),
  mount execution flags, stock daemons and input/display/audio interfaces.
- Brick: Power triggered a verified `mem` cycle with [Retroflux under stock
  Apps](docs/brick.md#retroflux-under-stock-apps). Preserve stock handling
  there. Evaluate `keymon` dependencies separately for the early card hook,
  which runs before both `keymon` and MainUI.
- Anbernic: the [RG40XX V audit](docs/rg40xxv.md) found a TF1 override in
  `dmenu_ln` on build `20260521`. Game Boy playback, sound and volume buttons
  worked under Apps. [Real suspend](docs/rg40xxv.md#open-power-during-an-apps-session)
  worked from the stock menu and by direct request in the Retroflux library
  and during gameplay. Short taps did nothing in Clock or Retroflux. Resolve
  Apps power handling before replacing the menu. Independently check the
  Plus launcher, `tar` with gzip and TF2 mounts.
- Both: `tar.gz` size is fine once cores are included (7z would bring back a
  bundled binary — last resort).

## 12. Decisions (change here if you disagree)

| | Choice | Alternative |
| --- | --- | --- |
| shui lives | here, `shui/` crate, path dep on `../retroflux/crates/retroflux-ui` | git dep at a pinned rev (how the emulator ports pin the SDK) for releases |
| Window/GLES setup | ~100 lines in shui | promote the app's `display.rs` to a retroflux crate and share |
| First install | silent; shui arrives in the archive | extract shui first so it can show progress |
| Family ids | `tg5040`, `rg35xxplus` (handoff/toolchain/storage keys); model checks are separate | `brick/` — cosmetic rename |
| No payload | fall through to stock (recovery) | power off |
| Name | Retroflux Embedded — local repository initialized; rename when ready | keep `retroflux-bootstrap` |
