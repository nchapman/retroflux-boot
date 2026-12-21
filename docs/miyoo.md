# Miyoo Mini and Mini Plus — boot scaffold

**Simulated cards only. Do not extract the ZIP onto a device.** It would
replace Onion's `.tmp_update/runtime.sh` or take precedence over LessUI's
`updater` before any guard could help. There is no verified way back to
stock from this hook. For now, use the existing Onion App for attended
frontend work on the Plus.

## What the Mini Plus firmware calls

Read-only inspection of one Mini Plus running Onion `v4.4.0-beta-20260120-07505ea5`.
The active shell was `/bin/sh /customer/main`, working directory `/`.
`/customer` was read-only SquashFS; `main` was not a card bind mount
(file MD5 `9058da444cc79e158abb2110bac4dd0d` for comparison across firmware).
The process tree confirms the **runtime branch only**. The alternatives and
return behavior below come from reading that script, not switching cards,
stopping processes or rebooting.

Before dispatch, `main:62–85` starts a boot sound, sets
`LD_LIBRARY_PATH=/lib:/config/lib:/customer/lib`, calls `axp_test poweron`,
waits for the card and attempts module loads. It then loops (`87–260`):

| Condition, in order | Firmware behavior |
| --- | --- |
| `/tmp/.try_upgrade_file` | Separate firmware update path. Can unpack into `.tmp_update`, run `updater` and remove the directory. Not our installation mechanism. |
| `.tmp_update/` exists and contains `runtime.sh` | Makes it executable and calls it synchronously by absolute path (`109–112`). On return, repeats dispatch, **not** a fall-through to stock. |
| `.tmp_update/` exists without `runtime.sh` | Starts `updateui`, runs `updater` through `tee` and removes **all of `.tmp_update`** after return (`113–121`), regardless of success. Removing only `runtime.sh` is not a safe disable switch. |
| No `.tmp_update/` or pending update | Stock UI branch (`123–189`): conditional LCD init, CPU minimum, audio settings, optional `audioserver`/`libpadsp.so`, `keymon`, then `MainUI`. Tries the card's `miyoo354` tree before the internal fallback. |

The runtime does **not** inherit that last branch's session. Nor does the
presence of `/customer/app/MainUI` mean the internal executable is running.
The observed tree was:

```text
linuxrc → /customer/main → /mnt/SDCARD/.tmp_update/runtime.sh
                          ├─ .tmp_update/bin/batmon
                          ├─ .tmp_update/bin/keymon
                          ├─ miyoo/app/audioserver
                          └─ miyoo/app/MainUI  (bind: .tmp_update/bin/MainUI-354-clean)
```

## Native components versus Onion policy

The installed runtime matched [Onion `07505ea5`, build tree](https://github.com/OnionUI/Onion/blob/07505ea58c7bba698d6b9220ff43946a43cac76b/static/build/.tmp_update/runtime.sh)
by MD5 (`5ec0892dd3d178f74534e33cc7bc76a1`). The `dist` script differs.
Live evidence below comes from mount info, process parents, executables,
open files, mapped libraries, selected environment variables and `cmp`.

- **Board and storage.** Linux 4.9.84, SStar ARMv7 with NEON, `axp_test`
  present, Onion `DEVICE_ID=354`. `/mnt/SDCARD` was executable VFAT;
  `/tmp` was 50,144 KiB tmpfs. Onion added a 128 MiB card swap file. Do not
  budget for it at boot. BusyBox 1.20.2 advertises gzip tar; `cmp`, `mktemp`
  and `/bin/sleep` exist. This was not a native archive extraction test.
- **Display.** `fb0` advertised 640×480, virtual 640×960, 32 bpp. MainUI had
  `/dev/fb0` and `/dev/mi_gfx` open. Onion `init_system` (`771–808`) loads
  settings, reads `/proc/ls` for LCD init, delays, starts audio and programs
  PWM brightness. **Do not read `/proc/ls` as a passive probe.** Card SDL
  1.2 matched `/customer/lib/libSDL-1.2.so.0` byte-for-byte. This does not
  establish support for the LessUI blitter or correct rotation.
- **Audio.** Card `audioserver` and `libpadsp.so` also matched their
  `/customer` copies byte-for-byte. The running server had `/dev/dsp` and
  `/dev/mi_ao` open. Onion computes its own volume (`915–918`), checks for
  the server and launches MainUI with `LD_LIBRARY_PATH` set to
  `/mnt/SDCARD/miyoo/lib:/config/lib:/lib` and the card's `libpadsp.so`
  preloaded and mapped (`200–226`). Stock checks `audiofix` and uses a
  different volume calculation. Same binaries, different startup policy.
- **Input and power.** The active MainUI and `keymon` differed from their
  internal counterparts. Onion's [keymon](https://github.com/OnionUI/Onion/blob/07505ea58c7bba698d6b9220ff43946a43cac76b/src/keymon/keymon.c)
  held `soc:gpio_keys` (`event0`) and `fb0`; [batmon](https://github.com/OnionUI/Onion/blob/07505ea58c7bba698d6b9220ff43946a43cac76b/src/batmon/batmon.c)
  held `fb0`. Source shows keymon handling volume, PMIC hold timing and
  sleep (normally stopping selected processes, muting, blanking and changing
  CPU policy). Batmon samples battery state and draws warnings. This is not
  evidence of kernel suspend or native keymon behavior. Onion's
  [shutdown script](https://github.com/OnionUI/Onion/blob/07505ea58c7bba698d6b9220ff43946a43cac76b/static/build/.tmp_update/bin/shutdown)
  tears down its session and distinguishes Plus poweroff from Mini reboot.
  Neither path was exercised.

## Next target: stock Apps on the Mini Plus

**Prefer a late launch that inherits native services over starting them
ourselves.** The runtime scaffold is not the proposed first hardware test.
On a separate stock card, establish what an ordinary Apps launch inherits
before deciding whether anything needs replacing.

### Native handoff evidence

- After MainUI exits, `/customer/main:191–258` rechecks audio policy, handles
  server stop/restart and volume, then runs `/root/gameloader` if
  `/tmp/.cmdenc` exists, otherwise `/tmp/cmd_to_run.sh` if present. It removes
  the command script, performs cleanup and loops. **Let the vendor create
  and consume these files.** The internal MainUI contains strings for
  `/mnt/SDCARD/App`, `config.json`, `launch`, `noaudiofix` and conditional
  preload commands. Check the actual App environment; the preload on the
  MainUI invocation alone does not establish what a child launch receives.
- The [stock Power handler](#power-button-and-sleep) can request a forced
  exit. Do not test holds during gameplay or start a second key monitor
  alongside Onion's.

### What the frontend needs

At sibling revision `36b366c`, see `apps/retroflux-handheld/src/miyoo/`:

- **640×480 MI_GFX presentation** (`sdl.rs`, `gfx.c`, `gfx.rs`): native SDL
  1.2 opens a 32-bit display and provides input. The renderer draws RGB565
  into DMA memory. SigmaStar rotates 180° and expands into a hidden 32-bit
  page; a worker pans completed pages. Both vendor libraries are present
  under `/config/lib`. The live menu's 2,560-byte stride matches, but its
  640×960 virtual mode does not prove a third page is available. The host
  checks capacity, requests 640×1440 and normally restores the original mode.
- **SDL audio** (`audio.rs`): requests 48 kHz native signed 16-bit stereo
  with 512-frame callbacks and uses the obtained rate. The 64 ms queue
  target is a frontend setting, not a new audio service. Let stock own
  server selection, preload and hardware volume. Verify audible output;
  initialization failure can leave the game running muted.
- **Launch and storage** (`main.rs`): the current CLI couples this combination
  to `--onion DIR`, `DEVICE_ID=354` and `RETROFLUX_MIYOO_VIDEO=gfx`. The
  scaffold's `--lessui` instead selects 16-bit SDL flips and a 32 ms queue;
  setting the video variable there does nothing. Give the native session
  its own explicit frontend contract rather than impersonating another
  launcher. Keep test games, preferences and saves isolated.

The existing App log recorded MI_GFX and 48 kHz playback with zero reported
underruns. Its executable differs from the current sibling build. This is
neither a stock Apps result nor a test of the latest binary.

### Attended validation order

1. On a separately approved stock fixture with no `.tmp_update`, record
   the menu and App parent chain, working directory, helper lifetimes,
   selected library paths, preload and framebuffer geometry. Plan for
   local capture: the SSH session on this card comes from Onion.
2. Confirm the App returns to a working menu without replacing MainUI or
   managing services. Then exercise the native frontend, normal quit, save
   reload, frame restoration, controls, audio and volume.
3. Resolve forced exit, battery warnings and power ownership separately.
   Only add a workaround for a demonstrated stock gap. If an early hook
   loses essential policy, stay Apps-only.

## Power button and sleep

**A dark screen does not establish a paused game.** On this running Plus,
`/sys/power/state` read successfully but returned zero bytes. `mem_sleep`
and `wakeup_count` were absent. No kernel suspend state was advertised;
don't assume the Brick or Anbernic `mem` path works here. No power events
were generated during inspection.

**Stock:** static analysis of `/customer/app/keymon` (MD5
`5d6279c69cec936b4379fa98af805db4`), not the process running under Onion.
The Power handler (`0x119b8`, duration helper `0x13fa8`) measures monotonic
milliseconds. These are code thresholds, not observed button timings:

- Release below 800 ms, unless `/tmp/stay_awake` exists: check PWM duty
  (`0x11bf8`, `0x13664`). The off path (`0x11ddc`) sets duty to zero, mutes
  audio and disables button reporting. The other path restores brightness,
  buttons and volume from shared settings. No process pause or kernel
  suspend request was found here. Both PWM and button control nodes exist.
- Non-release events at 3,000–9,999 ms call `/customer/kill_apps.sh`
  (`0x11d1c`). It walks descendants of a `cmd_to_run` process and attempts
  SIGKILL on the last PID. At 10,000 ms or more the handler requests `sync`
  and `axp_test poweroff`. Actual repeat delivery and targets are untested.
  Neither path guarantees a save or display cleanup.
- A separate idle worker (`0x13a08–0x13bdc`) checks charging, the shared
  hibernate setting and `/tmp/stay_awake`. With an active timeout it can
  request poweroff once idle time exceeds the timeout plus 60 seconds.
  This isn't a fixed countdown from every manual tap.

**Onion:** the active card `keymon` is different. At inspection,
`system.json` had `hibernate: 0`, `audiofix: 1`; `.disableStandby` and
`/tmp/stay_awake` were absent. In the matching source, a normal short tap
uses `turnOffScreen()` → `suspend_exec(-1)`: no standby timeout with these
settings. It normally stops selected processes with SIGSTOP, mutes, blanks,
changes CPU policy and waits for Power release to restore and SIGCONT.
`deepsleep()` is a shutdown path, not suspend-to-RAM. Apps do not get the
RetroArch-specific save handling. Don't assume a running game was saved.

For an attended test, start at the library, then use disposable gameplay.
Compare process state and game progress across a short tap, confirm audible
resume and input, and check save reload after normal quit. If stock only
blanks, investigate a frontend pause signal before adding any power helper.

## Command checks on the Plus

- The installed App's `config.json` names an existing icon and launcher,
  `autoflip: 0`, `noaudiofix: 0`. BusyBox `sh -n` accepted `launch.sh`;
  its directory, executable and isolated `card/` exist. The `354` guard
  matches the observed menu environment. No App was started over SSH.
- Under `/customer/main`'s PATH, `sh`, `date`, `mkdir`, `mktemp`, `cp`,
  `grep`, `cmp`, `mv`, `rm`, `tar`, `gzip`, `cat`, `sync`, `poweroff` and
  `sleep` resolve. Checked the model, panel and mount predicates, `cmp -s`,
  gzip tar listing and extraction to stdout. Checked option help for
  `mktemp -d`, `mkdir -p`, `rm -rf` and `mv -f`; no card extraction,
  replacement, sync or shutdown. The scaffold's `/bin/sleep 3600` only
  delays a shell; it does not put the device to sleep.

## Why LessUI can use `updater`

[LessUI `0a55d5c1`](https://github.com/lessui-hq/LessUI/tree/0a55d5c1f1235572426329d68437fb7da944d24b)
stages `miyoo/app` and `miyoo354/app`. Its `MainUI` shim dispatches by CPU;
`skeleton/BOOT/miyoo/app/miyoomini.sh` installs `.tmp_update` and invokes
`updater`. `skeleton/BOOT/common/updater` **execs** the SStar target built
from `workspace/miyoomini/install/boot.sh`. That script loops over the
launcher and requests reboot, rather than relying on a normal return to
preserve the directory. We do not copy the installer, firmware edits,
launcher loop or shutdown policy.

`workspace/all/paks/LessUI/platforms/miyoomini/{pre-init,init}.sh` handles
LCD, backlight, charger detection and helpers. The Plus uses the internal
audio server and preload; the original Mini has a separate conditional path.
LessUI starts its own `keymon.elf` and uses `batmon.elf` when charging.
`workspace/miyoomini/{Makefile,platform/Makefile.copy}` builds and ships a
custom SDL 1.2. Setting `GFX_FLIPWAIT` and `GFX_BLOCKING` does not supply it.
Our installed development App uses `--onion` with `RETROFLUX_MIYOO_VIDEO=gfx`,
not the scaffold's `--lessui` path. See `../retroflux/docs/miyoo-mini.md`.

## Exercise on Linux

```sh
mise run boot:test -- miyoo
mise run boot:busybox -- miyoo
```

Both tests unpack the ZIP with a recording frontend and run the packaged
runtime in Bubblewrap. They cover four simulated model/panel combinations,
first install, deferred updates and the shutdown request. On refusal the
[platform](../platforms/miyoo/platform.sh) waits instead of returning to a
retry loop, deleting the handoff, running another UI or requesting poweroff.
The sandbox stops that wait. **This can leave a real device with a blank
screen and no power helper.** It is not recovery.

To inspect a real payload with the sibling checkout and its SDK prerequisites:

```sh
(cd ../retroflux && mise run miyoo:build)
mise run package -- miyoo
scratch=$(mktemp -d)
mise run deploy -- miyoo --path "$scratch"
```

`dist/retroflux-boot-dev-miyoo.zip` contains `.tmp_update/runtime.sh`,
`Retroflux.tar.gz` and `README.txt`. Deployment requires an empty directory.
The system at `.retroflux/miyoo` includes `retroflux-miyoo` and optional
`lib/`, not the SDK, Onion App, ROMs or AArch64 `shui`. Boot logs go under
`.userdata/miyoo/logs`. The [launcher](../platforms/miyoo/launch.sh) uses
`Roms`, `Saves/Retroflux` and `.userdata/miyoomini/Retroflux`, passing
`miyoomini` or `miyoominiplus`, optionally suffixed `560p`. This does not
target the A30 or Flip.

## Before any device boot trial

1. Establish an independent recovery procedure on a spare card. Verify the
   actual firmware branch and model markers separately for each Mini and
   panel. `tools/discover.sh` reports selected markers, not control flow.
2. Identify a supported owner for display, charging, battery warnings,
   controls, audio and shutdown before launching anything. The Plus has
   `/lib/ld-linux-armhf.so.3` and glibc 2.28; still verify SDL rotation,
   audio and save integrity in an attended session. Never start another
   frontend over SSH or take over Onion's framebuffer.
3. Keep upgrades disabled until the ARMv7 frontend can acknowledge first
   presentation. Test interrupted installs and rollback on fixtures first.
   A graphical updater would need an ARMv7 software-rendered `shui`.
