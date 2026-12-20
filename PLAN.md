# Retroflux Embedded — plan

*(Working name. The directory is still `retroflux-bootstrap`; rename when ready —
nothing here depends on the path.)*

Everything that runs on a handheld **around** the emulator: getting control at
boot, updating, the device's own screens, and later hardware services.
Retroflux stays what it is — an emulation frontend and its crates. This project
consumes its binary and depends on `retroflux-ui`; retroflux never learns what
an update or boot message is.

First two families: **TrimUI Brick** (`tg5040`) and **Anbernic RG35XX Plus**
(`rg35xxplus`). Host scaffold and ARM smoke tests implemented. Hardware verification is still pending.

## 1. Shape

```
stock firmware
  └─▶ boot.sh (shell, one per family)              ← owns the sequence
        handoff · storage · device detect · update · hardware prep · run frontend · power off
        │
        └─ calls shui (Rust, this repo, retroflux-ui) whenever a screen is needed   ← owns pixels
              message · progress · list
        └─ execs payload/launch.sh → retroflux-brick (built by retroflux, untouched)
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
- **Retroflux changes only where it reads its environment** (§9).

## 2. What LessUI taught us (kept / dropped)

Kept: the vendor handoff mechanisms (`trimui/app/MainUI` + `runtrimui.sh` shim;
`dmenu.bin` on TF1); "the archive finishes the install" so first install and
update are one path; backup → extract → rollback; the Anbernic TF1/TF2 rule;
power off when the app exits, never fall through to stock mid-session; logs on
the card; running the bootstrap from RAM before modifying the card; shui's
command vocabulary and exit codes.

Dropped: 7z + bundled 7z binary (→ `tar.gz`, stock busybox `tar`); appended
binary blobs in `dmenu.bin` (→ plain script); `.tmp_update/updater` cpuinfo
dispatch (→ shim execs the runner directly); per-platform splash images and the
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
Copy the running script to RAM, set up storage, detect the device and open the
boot log. Recover an interrupted directory swap if necessary. The old shui
wraps extraction when present; otherwise run tar directly. Validate the staged
family, version, executables and any extra handoff copy before renaming the
system to `.prev` and the stage into place. Restore the old directory if the
second rename fails. Discard a bad archive to avoid retrying on every boot.

If no payload is available, exec stock with the original arguments. Otherwise
refresh the handoff, export the environment (§6), run optional `auto.sh`, prepare
hardware, run the frontend, log its exit and power off. Missing hardware features
are best effort; updates explicitly check each critical step.

### Handoff per family

**tg5040** — `trimui/app/MainUI` is the composed script. The handoff preserves
`runtrimui-original.sh`, installs a small embedded shim beside it by rename,
and removes only our matching installer file from the card. The shim waits
for the card and execs `.retroflux/tg5040/boot.sh`, tries the previous copy if
interrupted between renames, or falls back to stock.

**rg35xxplus** — `dmenu.bin` is the composed script. Try to mount TF2 as vfat,
then exfat. Use TF1 through a symlink if TF2 is unavailable or TF1 contains
the family system or archive. Leave a busy TF2 mounted. Refresh TF1's
`dmenu.bin` from the installed payload via a temporary file.

## 5. On-card layout, archive, zips

```
<STORAGE>/                      /mnt/SDCARD (tg5040) · /mnt/sdcard (rg35xxplus)
├── Roms/ Bios/ Saves/          user content — never touched by updates
├── .userdata/<family>/         settings, logs, auto.sh — never touched
├── Retroflux.tar.gz            update archive (consumed on next boot)
└── .retroflux/<family>/        the swap unit; archive root = these contents
    ├── boot.sh                 = dist/boot-<family>.sh
    ├── shui                    from this repo's build
    ├── PLATFORM  VERSION       wrong-archive guard; shown by the frontend
    ├── dmenu.bin               rg35xxplus: fresh copy for post_update
    ├── launch.sh               = payload/launch.sh (this repo)
    └── retroflux-brick  lib/ … payload, from the retroflux build
```

`payload/launch.sh`: `cd "$(dirname "$0")"; exec ./retroflux-brick --device`.
How the frontend is started on a device is this repo's business.

`tools/package.sh` takes the retroflux payload directory (`retroflux-brick`,
`lib/`; default `../retroflux/target/brick`) plus `dist/shui` and writes:

| Family | `dist/retroflux-<ver>-<family>.zip` |
| --- | --- |
| tg5040 | `trimui/app/MainUI`, `Retroflux.tar.gz`, `README.txt` |
| rg35xxplus | `dmenu.bin`, `Retroflux.tar.gz`, `README.txt` |

Install: Brick — copy `trimui/` and the archive to the card root, boot.
RG35XX Plus — copy `dmenu.bin` to TF1 root and the archive to TF2 root, boot.
First install is silent (stock logo) because shui arrives inside the archive.

## 6. Environment contract (exported before `launch.sh`)

```
RETROFLUX_PLATFORM=tg5040        RETROFLUX_DEVICE=brick         RETROFLUX_VERSION=…
SDCARD_PATH=$STORAGE             SAVES_PATH=$SDCARD_PATH/Saves   BIOS_PATH=$SDCARD_PATH/Bios
USERDATA_PATH=$SDCARD_PATH/.userdata/$RETROFLUX_PLATFORM         LOGS_PATH=$USERDATA_PATH/logs
RETROFLUX_PATH=$SDCARD_PATH/$SYSTEM_DIR
PATH=$RETROFLUX_PATH/bin:$PATH   LD_LIBRARY_PATH=$RETROFLUX_PATH/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
```

LessUI-compatible `Roms/`, `Saves/`, `.userdata/<family>/` so a card set up for
the LessUI tool pak keeps its saves and settings.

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
  app exit, the Brick shim and the Anbernic card policy. Never run device code
  directly on a development host.
- `tests/test-package.sh`: inspect both zip layouts and the nested archives,
  compare with the composed scripts and uncompressed deployment, and verify
  that symlinked sources and destinations are rejected.

## 9. Retroflux-side work

1. `Storage::lessui()` → read `SDCARD_PATH` + `RETROFLUX_DEVICE`; flag
   `--lessui` → `--device`. ~10 lines. The only required change.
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
2. **Brick on hardware**: `tg5040` hooks ported from LessUI's
   `boot.sh`/`init.sh`; package against `../retroflux/target/brick`. Exit on a
   stock Brick: fresh install boots Retroflux; archive update shows progress and
   works; Quit powers off; deleting `.retroflux/tg5040/` boots stock; logs on card.
3. **RG35XX Plus**: after the frontend port — `rg35xxplus/platform.sh`, shui
   input table, packaging on a Plus with TF1+TF2 and TF1-only.

Later, same repo: boot menu via `list` (hold MENU), a keymon-like hardware
service, boot-time clock/RTC handling.

## 11. Verify on hardware (first contact)

- Brick: stock runs `trimui/app/MainUI`; `/usr/trimui/bin` writable then; stock
  busybox `tar` handles gzip; `poweroff` vs LessUI's AXP register sequence; is a
  reboot after a fresh install still needed once the runner starts the frontend
  directly (LessUI rebooted; we expect not).
- Brick: are `trimui_inputd` / `hardwareservice` needed for SDL input and rumble?
  Start with them on, then try without.
- Brick: shui's SDL/GLES init from the shim path (the app's display path on
  real hardware is itself not yet verified — shui shares that risk, nothing extra).
- rg35xxplus: stock init execs `dmenu.bin`; `tar` with gzip; TF2 exfat fallback.
- Both: `tar.gz` size is fine once cores are included (7z would bring back a
  bundled binary — last resort).

## 12. Decisions (change here if you disagree)

| | Choice | Alternative |
| --- | --- | --- |
| shui lives | here, `shui/` crate, path dep on `../retroflux/crates/retroflux-ui` | git dep at a pinned rev (how the emulator ports pin the SDK) for releases |
| Window/GLES setup | ~100 lines in shui | promote the app's `display.rs` to a retroflux crate and share |
| First install | silent; shui arrives in the archive | extract shui first so it can show progress |
| Family ids | `tg5040`, `rg35xxplus` (SoC; handoff/toolchain/storage key on it); `DEVICES` is the product promise | `brick/` — cosmetic rename |
| No payload | fall through to stock (recovery) | power off |
| Name | Retroflux Embedded — local repository initialized; rename when ready | keep `retroflux-bootstrap` |
