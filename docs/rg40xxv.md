# Anbernic RG40XX V: launcher and hardware audit

**Stock firmware audit.** The [BaseOS reference port](baseos.md) targets the
same hardware on a different OS. These launcher, helper and graphics findings
apply only to the inspected stock environment.

**On stock, use the Apps menu first.** This image also has a TF1 launcher override,
but the menu appears to handle some hardware policy itself. Verify what
replaces it during an app session before replacing it at boot.

Read-only SSH observations from one handheld before, during and after a
manual launch of the bundled Clock app. No Retroflux binary or boot hook
was run. `/mnt/vendor/oem/board.ini` contains
`RG40xxV` without a trailing newline. The UI contains `RG40xxV` and `V1.1.1`;
`/mnt/vendor/oem/version.ini` says `20260521`. These identifiers match
[Anbernic's release listing](https://anbernic.com/pages/system-update).

The owner had freshly flashed the card. The launcher calls
`/mnt/mod/ctrl/autostart`, and `/mnt/mod/ctrl/configs/ver.cfg` says `3.9.8`.
These paths describe the installed software, not the origin of the image.
We haven't compared the files with the original download. Don't assume a
separate mod was installed or that every build includes these helpers.

## Who launches what

The running process tree agreed with the firmware scripts:

```text
systemd → launcher.service (generated from /etc/init.d/launcher.sh)
           ├─ cexpert
           └─ launcher.sh → loadapp.sh → dmenu_ln → dmenu.bin
```

- `/etc/init.d/launcher.sh` mounts the vendor partition, starts `cexpert`
  and runs `/mnt/vendor/ctrl/loadapp.sh` in the background. The service
  has `Restart=no`; the **shell loop** below is what brings the menu back.
- `loadapp.sh` prepares storage, distinguishes charging from normal boot,
  handles networking and calls `mmc_new.sh add` before `/mnt/mod/ctrl/autostart`.
  It then loops over `/mnt/vendor/ctrl/dmenu_ln` (lines 210–231). Don't rerun
  the initialization scripts: they include partition resize and format paths.
- `dmenu_ln` is a Bash script. Normally it runs `/mnt/vendor/bin/dmenu.bin`
  from `/` as root with `LD_LIBRARY_PATH=/usr/lib32:/usr/lib:/mnt/vendor/lib`.
  It prefers `/mnt/mmc/dmenu.bin` if that file exists. Alternate UI and video
  flags can override the selection. None were present during inspection.
- The wrapper usually discards stdout and stderr. On success it runs
  `sh /tmp/.next` if present. On failure it sleeps 30 seconds. Then the
  outer loop can run the wrapper again. **Simply exiting a TF1 override
  does not select the stock UI.** For fallback, exec the original vendor
  binary with its original environment, not the wrapper. An ordinary app
  should instead return to its caller. Don't create or edit `.next`.

The UI names both `/mnt/mmc/Roms/APPS` and `/mnt/sdcard/Roms/APPS`.
TF1 contains six launch scripts, including `Clock.sh`. Each starts
`/mnt/mod/ctrl/volumeCtrl.dge` if installed and stops the helper on exit.
They set `PYSDL2_DLL_PATH=/usr/lib`. This is evidence for how these apps
run, not a requirement to copy their process-wide kill commands.

## Clock launch and return

The original `dmenu.bin` exited. Its parent `dmenu_ln` ran `sh /tmp/.next`
from `/`. The generated file started `/mnt/vendor/bin/mcuCtrl.dge` in the
background, then ran `/mnt/mmc/Roms/APPS/Clock.sh` in the foreground.
The **app script**, not `.next`, started `volumeCtrl.dge` alongside Python.
The MCU helper had the controller open; the volume helper had both the
controller and power key open. This doesn't establish what either does on
low battery or suspend.

| Observation | Menu before | Clock | Menu after |
| --- | --- | --- | --- |
| Foreground process | `dmenu.bin` | AArch64 `python3` | New `dmenu.bin` |
| `mcuCtrl.dge` / `volumeCtrl.dge` | Neither | Both | Neither |
| `fb0` virtual size and depth | 1280×1024, 16 bpp | 640×960, 32 bpp | 1280×1024, 16 bpp |
| Speaker PCM | Open by menu | Closed | Open by new menu (`SETUP`) |

After exit, `loadapp.sh` retained its PID, but both `dmenu_ln` and the menu
had new PIDs. Clock's processes and `.next` were gone. The snapshots don't
identify who removed `.next` or stopped the MCU helper. Reopening the PCM
isn't proof of audible playback.

For a first Apps test, **return to the caller**. Don't start a second MCU
helper, relaunch the menu, force a framebuffer mode or use the
[boot runner](../boot/main.sh), which requests poweroff on frontend exit.

## Hardware ownership

- **Input:** `ANBERNIC-keys` comes from the kernel GPIO driver. `event1` and
  `js0` share the same sysfs device. There was no userspace virtual controller
  to start. The other devices were `axp2202-pek` and `dierct-keys-polled`.
  Match names, not event numbers. The Clock app's `input.py` uses raw event
  codes; `/mnt/vendor/deep/retro/autoconfig/udev/ANBERNIC-keys.cfg` describes
  a hat, buttons and axes. Neither establishes SDL button indices.
- **Power and volume:** `dmenu.bin` had the power key and controller open.
  `systemd-logind` also held the power key, but `logind.conf` sets
  `HandlePowerKey=ignore`. The UI contains low-battery shutdown messages and
  references the vendor power script, which defers to `/mnt/mod/ctrl/pwr_new.sh`.
  That script distinguishes the UI, RetroArch and other processes. The app
  helper has [its own shutdown paths](#open-power-during-an-apps-session).
  No `volumeCtrl.dge` process was running at the menu.
- **Video:** the menu held `/dev/fb0`, `/dev/disp` and `/dev/ion`. HDMI was
  disconnected. `fb0` advertised 640×480 and 1280×1024 modes; virtual size
  was 1280×1024 at 16 bpp. The saved `/mnt/mod/ctrl/configs/fb.cfg` begins with
  640×480 visible, 640×960 virtual, 32 bpp. Don't infer the SDL drawable size
  or pixel format from either snapshot. `/dev/mali0` and `mali_kbase` were
  present, with no DRM device nodes observed.
- **Audio:** the menu held `/dev/snd/pcmC0D0p` (`audiocodec`). ALSA also
  lists HDMI playback on card 2. Device presence doesn't establish mixer state.

## Runtime and storage implications

Ubuntu 22.04 LTS, Linux 4.9.170 AArch64, glibc 2.35, `/bin/sh` → `dash`.
The menu is **32-bit ARM** using SDL 1.2. That doesn't force a 32-bit port:
the AArch64 loader, ALSA, SDL2, EGL and GLESv2 libraries are installed.
Both `/usr/lib` and `/usr/lib/aarch64-linux-gnu` have AArch64 SDL2 builds
with Mali framebuffer driver strings. Both exported all 33 distinct SDL
symbols imported by the local `shui` and `retroflux-handheld` builds combined.
However, `/usr/lib` EGL and GLESv2 depend directly on `libmali.so.0`, while
the multiarch copies use `libGLdispatch`. Clock had `/dev/fb0` and
`/dev/mali0` open and mapped `/usr/lib/libSDL2-2.0.so.0.12.0`,
`/usr/lib/libEGL.so.1.4.0`, `/usr/lib/libGLESv2.so.2.1.0` and
`/usr/lib/libmali.so.0.20.0`. Its SDL renderer can fall back to software;
these mappings don't prove Retroflux can create its own GLES context.

TF1 mounted `/dev/mmcblk0p1` at `/mnt/mmc` (writable VFAT, no `noexec`);
partitions 5, 6 and 7 were ext4 at `/`, `/mnt/vendor` and `/mnt/data`.
`/mnt/sdcard` existed but **was not mounted**. `mmc_new.sh` considers
`mmcblk1` and `mmcblk2`, partitioned or not, and handles VFAT, exFAT and NTFS.
`cexpert` references its add/remove paths. Prefer an existing mount over
trying to mount a guessed block device. `/tmp` is on the root filesystem;
`/run` is tmpfs. The [common runner](../boot/lib.sh) currently assumes
`/tmp` is RAM and leaves its temporary copy there.

The [Plus hook](../platforms/rg35xxplus/platform.sh) only recognizes
`RG35xxPlus`. It would fall back on this unit. Don't use the Plus package
as an RG40XX V build or drop the model check to force a launch.

### Vulkan: CPU only on this firmware

A headless AArch64 probe in `/run` created a Vulkan 1.0 instance through
loader 1.3.204. It enumerated **one CPU device**, `llvmpipe (LLVM 13.0.1,
128 bits)` (Mesa Lavapipe, API 1.2.204). Logical device creation and queue
retrieval succeeded, but the graphics/compute/transfer queue belongs to the
CPU, not the Mali-G31. No rendering or presentation was attempted. The
menu kept its PID and the temporary probe was removed.

The kernel reported Mali-G31 r0p0, `mali_kbase` r20p0-01rel0 and `/dev/mali0`.
Neither `/usr/lib` nor `/usr/lib32`'s `libmali.so.0.20.0` exported `vk*`
symbols. The stock AArch64 ICD manifests covered Lavapipe, Broadcom,
Freedreno and Radeon, not Mali. Keep GLES for the V. Unlike the
[Brick](brick.md#vulkan-device-creation-no-presentation), successful Vulkan
initialization here doesn't establish a hardware path.

## Build Handheld for the RG40XX V

The V has a 640×480 display and uses the same SDL host as the Brick, but
needs versioned ALSA imports. The Brick binary can call legacy channel
queries that leave the channel count unset. Use the `alsa` build for both
stock Apps and the [BaseOS trial](baseos.md#host-staging).

In the Handheld checkout, follow the SDK prerequisites in `docs/handheld.md`.
From a trusted stock RG40XX V image (tested with the Ubuntu 22.04 runtime),
copy these AArch64 files from `/usr/lib/aarch64-linux-gnu/`, following
symlinks, into `target/alsa/runtime/` under the names shown:

```text
ld-linux-aarch64.so.1  libasound.so.2  libc.so.6  libdl.so.2
libgcc_s.so.1          libm.so.6       libpthread.so.0
```

Run `mise run handheld:build -- alsa`. To reuse the previous trusted V
runtime in place, run this instead from the Handheld checkout:

```sh
RETROFLUX_ALSA_RUNTIME="$PWD/target/rg40xxv/runtime" mise run handheld:build -- alsa
```

Keep the runtime files local, out of Git and off the card. The device
provides them. Use `target/alsa/retroflux-handheld` and its sibling `Cores/`
with the V launcher, which supplies the direct Linux launch settings.

## Attended Apps trial (not a boot package)

**Exit with MENU at the library root.** Power shut down the handheld during
an app session. Don't rely on it for suspend or on the trial timeout for
saving progress.

For the [trial launcher](../platforms/anbernic/Retroflux.sh), set
`RETROFLUX_HANDHELD_CORES` to a trusted directory containing the AArch64
`retroflux_gb_libretro.so` before [building Handheld](#build-handheld-for-the-rg40xx-v).
Install these files on TF1 (build paths relative to the Handheld checkout):

| Source | Destination relative to `/mnt/mmc` |
| --- | --- |
| `target/alsa/retroflux-handheld` | `.retroflux/rg40xxv-trial/retroflux-handheld` |
| `target/alsa/Cores/` | `.retroflux/rg40xxv-trial/Cores/` |
| Your Game Boy sample (not included) | `.retroflux/rg40xxv-trial/Roms/Tobu Tobu Girl.gb` |
| [Boot profile](../platforms/anbernic/rg40xxv.json) | `.retroflux/rg40xxv-trial/profile.json` |
| `platforms/anbernic/Retroflux.sh` | `Roms/APPS/Retroflux.sh` |

For a fresh trial, use an empty directory and install the menu entry last.
For an existing trial, update the executable, cores, profile and launcher together. The new
launcher expects `retroflux-handheld`. Keep the trial's saves and library.

No `dmenu.bin`, update archive or extra libraries are needed. The trial uses its own `Roms`,
`.userdata` and `Saves` under that directory. The staged Game Boy core
runs `.gb` and `.gbc` files directly. The sample filename is an example;
the launcher doesn't add games. Start with the volume low. Each launch has a
three-minute timeout in case input fails. The launcher records `session.log`
and the frontend writes `ready` after presenting. Both are per-run, not a
history. To uninstall, remove only the menu entry and trial directory;
keep the directory if you want the trial saves.

`mise run boot:test -- rg40xxv` exercises the actual launcher with a fake
frontend and helper in Bubblewrap. It doesn't exercise the physical display.

## First attended run

The original Brick-linked build presented Tobu Tobu Girl on a 640×480
Mali-G31 surface (SDL 2.0.12, `mali`). SDL reported `ANBERNIC-keys` with
17 buttons, four axes and one hat. The owner confirmed gameplay, but audio
startup failed with `output has no channels` even with the volume helper
running. The stock menu used 44.1 kHz signed 16-bit stereo. The stock ALSA
library provides both legacy and current versions of the channel queries;
the Brick SDK imports them without a version. Relinking against the stock
library restored audio startup on an integer-only null output under QEMU.
That test doesn't establish audible output on the handheld.

## RG-specific build on hardware

The owner confirmed audible Game Boy playback and working volume buttons.
The speaker PCM ran at 48 kHz, stereo `S32_LE`. One 10.47-second interval
logged 59.7 fps, no stalls, underruns, drops or xruns. The trial exited with
status 124 at the deadline and the stock menu was running again. That tests
the timeout path, not a clean exit via MENU.

Two findings belong to the shared frontend, not the shell:

- [Battery save recovery](https://github.com/nchapman/retroflux/issues/21):
  after a shutdown, a zero-byte `.srm` blocked launch. The exact cause is
  unknown. After manual removal of that empty file, the game started and a
  later save was the expected 8192 bytes. Never prune saves in the launcher:
  the runtime knows the expected size, and an empty `.srm.lock` is normal.
- [Audio transitions](https://github.com/nchapman/retroflux/issues/20):
  a pop was audible entering the pause menu. Don't reset the mixer or restart
  the volume helper on menu transitions.

## Open: Power during an Apps session

**A short Power press suspended the stock menu, but not Clock or Retroflux.**
Direct kernel suspend worked in both the [library](#manual-suspend-from-the-retroflux-library)
and [gameplay](#manual-suspend-during-gameplay) without frontend changes.
The missing behavior in Apps is the short-press trigger. No listener is
installed. In contrast, [Retroflux under stock Apps on the Brick](brick.md#retroflux-under-stock-apps)
suspended from the button with stock `keymon` running.

### Short-press tests

We compared `/sys/kernel/debug/suspend_stats` and kernel logs before and after
one attended test in each context. `/proc/sys/kernel/random/boot_id` stayed
the same throughout.

| Foreground | Successful suspends | Failed suspends | Result |
| --- | --- | --- | --- |
| Stock menu | 0 → 1 | 0 | Woke on the next tap; menu PID changed between snapshots |
| Bundled Clock | 1 → 1 | 0 | No visible change; same app and volume helper PIDs |
| Retroflux library, no game | 1 → 1 | 0 | No visible change; same app and volume helper PIDs |

The kernel logged `PM: Suspending system (mem)`, `Suspended for 12.351 seconds`
and `PM: suspend exit` for the menu test. Neither app produced a new suspend
entry, even though each app and its volume helper had the power key open.
The menu test was on charger power. We haven't measured idle drain or wake
reliability.

This kernel advertises
`freeze mem` in `/sys/power/state`, with no `mem_sleep` selector or
`relative_sleep_states` boot argument. Under the [Linux 4.9 ABI](https://github.com/torvalds/linux/blob/v4.9/Documentation/power/states.txt),
`freeze` is suspend-to-idle and `mem` is suspend-to-RAM. The PMIC's
`power/wakeup` is enabled and its power-key device tree node specifies both
wake edges. In contrast, [LessUI's `PWR_fauxSleep`](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/all/common/api.c#L3206-L3241)
keeps userspace running and polls for wake every 200 ms.

**Stock menu.** `/mnt/vendor/ctrl/pwr_new.sh` delegates to
`/mnt/mod/ctrl/pwr_new.sh`. Its `sleep_down` writes `mem` to `/sys/power/state`.
With `power.key=2` and HDMI disconnected, a plain press selects sleep after a
chord check. The chord can instead shut down a recognized frontend such as
`dmenu.bin`. Don't treat this script as an unconditional suspend command.

**Apps.** The menu exits before the app starts, logind ignores Power and the
Retroflux launcher requests neither suspend nor shutdown. The Apps helper
`/mnt/mod/ctrl/volumeCtrl.dge` matches `/usr/bin/volumeCtrl.dge` (SHA-256
`3b42a538005999346d9cd8777f164cf57d2cebe352c3cbdc76f62208e410910b`).
Static inspection of this ARM Thumb build shows:

- The helper opens `event0` (here `axp2202-pek`, advertising only
  `KEY_POWER`, code 116). Press records a timestamp and sets a held flag;
  release clears it (`0x11a3a`–`0x11a96`). No short-release path to the
  menu script or kernel suspend was found.
- The main loop checks for a hold **over 2000 ms** using `gettimeofday`
  and requests `poweroff` (reason 1, `0x111be`–`0x11212`). This could explain
  the reported shutdown, but the press duration and cause weren't recorded.
- The same loop checks `voltage_now` and USB `online` roughly once a second.
  With USB offline, more than 20 consecutive readings at or below 3420 mV
  after rounding down to 10 mV also request `poweroff` (reason 2,
  `0x110f8`–`0x111bc`). This is not a live low-battery test.

### Manual suspend from the Retroflux library

On a separate boot, we requested `mem` directly through `/sys/power/state`
once with the library open and no game running. The kernel logged 17.459 seconds
suspended, display resume and suspend exit. Successes rose from 0 to 1 with
no failures. The boot ID and the Retroflux, volume helper and MCU helper PIDs
were unchanged.

The owner launched the Game Boy sample after wake. Retroflux logged 59.7 fps
over 5.73 seconds with no stalls, audio underruns, drops or xruns. Audio opened
**after** wake. This verifies library resume and subsequent game launch, not
suspend during gameplay, recovery of an open audio stream or short-press entry.

### Manual suspend during gameplay

In a new Apps session on the same boot, we requested `mem` once while Tobu
Tobu Girl was playing. The kernel reported 55.951 seconds suspended, display
resume and suspend exit. Successes rose from 1 to 2 with no failures. The
boot ID and all three process IDs were unchanged across this cycle. The owner
reported that the game came right back.

The speaker PCM was `RUNNING` before suspend and immediately after resume
with the same owner thread but a new trigger time. The session log reported
2172 frames in 38.60 seconds, one stall, one audio underrun and one xrun, with
no drops or timeouts. Those totals don't locate the events at wake or establish
whether there was an audible glitch. Neither manual test exercised short-press
entry or a save in progress.

### Proposed Apps handling, not enabled

Keep the helper and trial deadline. A session-scoped listener could observe
`axp2202-pek` **without grabbing it**. Act only on a matching short press
and release, never on key-down: the helper's wall
clock can advance across suspend while it still thinks Power is held. Verify
it has processed release before suspending, discard wake events and require a
fresh press. Leave long holds and low battery to the vendor. Don't enable this
until we've checked for competing handlers and a safe resume path.

First test any listener at the library with a backed-up card. Check that one
tap causes exactly one `mem` cycle, wake doesn't immediately retrigger sleep,
and video, input, volume and MENU exit still work. Test active audio separately.
Don't test during a save. Verify low-battery handling
and safe shutdown before a TF1 override. Test recovery and TF2 separately on
backed-up cards. Compare the launcher and helpers with a verified vendor image
before generalizing to other builds.
