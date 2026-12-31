# TrimUI Brick: stock firmware 1.1.1

Evidence from **one Brick**: stock MainUI inspection, a temporary logging-only
card hook and a [Retroflux Apps session](#retroflux-under-stock-apps). Stock
startup continued normally after the probe. The packaged boot runner hasn't
run on this device. Recheck the hook on other firmware versions.

## Where to enter and how to return

`procd` is PID 1. `/etc/inittab` starts the OpenWrt init sequence. The last
observed startup entry, `/etc/rc.d/S99runtrimui`, points to the service that
draws the stock splash and calls `/usr/trimui/bin/runtrimui.sh` in the
foreground. SSH, udev, networking and MTP have earlier init entries; that
doesn't guarantee they're ready when the card hook runs.

| `runtrimui.sh` lines | Stock behavior on this firmware |
| --- | --- |
| 10–55 | Adds `/usr/trimui/bin` to `PATH`, configures board power, rumble and the switch, and handles a firmware recovery condition. |
| 76–90 | Waits up to six half-second intervals for the card, then marks each `/mnt/SDCARD/System/starts/*.sh` executable and runs it synchronously. |
| 92–126 | Creates `/tmp/trimui_inputd`, configures LEDs, Bluetooth, USB and Wi-Fi policy. |
| 129–207 | Enters the vendor UI/update loop. A `trimui/` directory on the card selects an alternate **whole application tree**, not just a launcher. |
| 209–254 | Applies mixer settings and chooses the UDISK image or built-in UI. The latter uses `/usr/trimui/lib` and starts vendor helpers before MainUI. |
| 256–273 | Optionally restarts the input daemon, then dispatches an encrypted game or runs `/tmp/cmd_to_run.sh` in the foreground and cleans up. The outer loop continues. |

We package the composed script as `System/starts/retroflux.sh`. It is an
ordinary child of the stock shell. On fallback **exit**, don't exec the parent
again. On a Retroflux session the parent remains blocked; later `.sh` files
and the stock steps after line 90 do **not** run. Use a dedicated test card,
not a card with another launcher. The hook is refreshed on the card by rename
from the installed `retroflux.sh`; the staging name ends in `.new`, not `.sh`.
The archive must contain that named copy matching `boot.sh`. This prevents
an older development build's firmware installer from becoming a startup hook
on update or rollback. It is a format check, not a signature.
No internal firmware patch, `trimui/app/MainUI`, or boot partition change is
needed. Removing just our hook while powered off disables autostart and leaves
user data intact. This isn't a migration procedure for previously modified
firmware.

### What ran at the card hook

The one-shot probe ran under `runtrimui.sh` from `/` at 7.13 seconds of
uptime and finished its snapshot at 7.18 seconds. The card was mounted
read-write. The framebuffer, PowerVR drivers, DRM render node, ALSA playback
node and `axp2202-pek` power key were already present. `TRIMUI Player1`,
`trimui_inputd`, `keymon`, `hardwareservice`, `trimui_osdd` and MainUI were
absent at the hook and present after stock startup. We removed the probe,
its log and the two empty directories it created. No internal firmware changed.

## What a stock Apps launch inherits

On the built-in branch, `runtrimui.sh` requests the following helpers in
order, in the background, using `pgrep` to skip existing processes. This is
**not** a readiness check. It starts the first six from `/usr/trimui/bin`,
then switches to `/usr/trimui/osd` for `trimui_osdd` and MainUI. The running
processes used `LD_LIBRARY_PATH=/usr/trimui/lib`.

| Helper | Evidence on this build |
| --- | --- |
| `keymon` | Opens the power key, initializes shared settings and runs the [power and battery workers](#holds-and-low-battery). Its volume and brightness paths invoke stock notification scripts. |
| `trimui_inputd` | Supplies the virtual controller. Its GPIO polling thread skips normal event processing while `/tmp/system_suspend` exists (`0x401000`–`0x40101c`). That doesn't pause an emulator. |
| `trimui_scened` | Watches the switch GPIO and invokes `scene.sh` and the Fn notification scripts. `/usr/trimui/scene/` was empty. |
| `trimui_btmanager` | Requested by the launcher; the Bluetooth path in `hardwareservice` can also start it. Don't assume it runs continuously. |
| `hardwareservice` | Polls `/tmp/system/` for requests including Wi-Fi, Bluetooth, rumble, LEDs, volume and brightness. The latter two handlers update shared settings (`0x401e70`–`0x401f74`). |
| `musicserver` | Had the read end of the music widget FIFO `/tmp/trimui_music/widget_cmd` open. |
| `trimui_osdd` | Held the write end of that FIFO, the virtual controller, framebuffer, display and G2D devices. The stock layout binds MENU+SELECT. The binary has input grab/release paths; widget scripts send commands to `hardwareservice`. |

`/proc/sysvipc/shm` identified `keymon` as creator of a 92-byte segment
(key `0x4e4f4d4b`). Its mapping and `libshmvar.so` appeared in `keymon`,
`hardwareservice`, `trimui_osdd` and MainUI. `keymon` calls `InitKeyShm` and
loads settings from `/mnt/UDISK/system.json` before starting its workers
(`0x401e80`–`0x401efc`, `0x406818`). This establishes shared state, **not**
that every consumer is required for Power. Conversely, an overlay without
its command receivers isn't equivalent to the stock overlay. Don't write the
segment, inject widget commands or start another copy of these services.

`premainui.sh` clears two D-pad overrides before MainUI. After MainUI exits,
`preload.sh` resets the CPU policy and removes `/tmp/stay_alive` and
`/tmp/stay_awake` **before** app dispatch. Leave this sequence and the
vendor command file to the parent. An Apps launcher should set its own
working directory, run the frontend once and return. The script explains how
Apps can inherit the helpers without competing with a live menu; we haven't
captured the temporary command file for Retroflux.

### Why starting `keymon` early isn't a passive probe

Static analysis of the [audited binary](#stock-keymon-screen-off-first-kernel-suspend-later)
shows side effects beyond handling Power:

- Before opening input devices, it checks `/usr/trimui/fnkeys/f1key_launch`
  and `f2key_launch` and passes the first line of each readable file to
  `system()` (`0x401e14`, `0x403c40`–`0x403d20`). Neither file was present
  on this Brick when checked in MainUI. Check the target device
  before changing start order. Don't restart `keymon` as a readiness test.
- With no device argument it scans `/dev/input` and watches for changes
  (`0x401ff0`–`0x4020a8`, `0x402f28`, `0x404fb0`). This explains how it can
  start before `trimui_inputd`. A power-key reader and a working SDL
  controller are separate checks.
- The volume-button path updates shared state, calls the mixer directly,
  requests an overlay notification and can write `/mnt/UDISK/system.json`
  (`0x404744`–`0x40478c`, `0x405718`, `0x4075d8`). A fallback can rewrite
  the whole settings file (`0x404d3c`, `0x407858`). The overlay displays
  feedback; it isn't what applies the volume. Isolating Retroflux saves on
  the card does **not** isolate stock settings. Leave persistence to stock.

## Why the early hook starts only the input helper

The fullscreen frontend needs a controller at initialization. On the running
stock system:

- `trimui_inputd` ran from `/usr/trimui/bin` and held `/dev/uinput`. Its binary
  names `TRIMUI Player1` and the `/tmp/trimui_inputd` settings directory.
- `event3` and `js0` pointed to the same **virtual** input device named
  `TRIMUI Player1`. MainUI had that event device open. The other event devices
  were the keyboard, AXP power key and audio jack. Numbers can change.
- `keymon` and `trimui_osdd` also had input devices open. The presence of these
  readers doesn't establish that they create the controller.

The [Brick platform hook](../platforms/tg5040/platform.sh) checks for a named
sysfs event with a corresponding `/dev/input` node. If missing, it checks
`pidof`, starts the stock input helper only if absent and waits up to about
three seconds for the actual controller. If unavailable, return to stock
without consuming an update. We don't kill existing services, start the full
vendor UI stack or write mixer, CPU, GPIO or power settings. A ready node is
not proof of correct button mappings or SDL access.

## Runtime evidence

| Area | Observed |
| --- | --- |
| OS | `/etc/version` 1.1.1, `/etc/openwrt_version` 4.0.0, Linux 4.9.191 AArch64, device tree `sun50iw10`. The `Trimui Brick` string in `/usr/trimui/bin/MainUI` matched the boot predicate. |
| Storage | `/mnt/SDCARD` vfat, `/mnt/UDISK` ext4, `/tmp` tmpfs; mounted read-write without `noexec`. The probe wrote a log, not a package or update. |
| Shell | BusyBox 1.27.2. A pipe-only tar/gzip test listed `/etc/version` as a regular member and compared its extracted stdout byte-for-byte. This did not unpack a release onto FAT. |
| Trial tools | `mktemp`, `pidof`, `cmp`, `strings`, `tar`, `gzip`, `sync` and `poweroff` were in the vendor search path; `timeout`, `setsid` and `stat` were not. Don't copy the RG trial's timeout wrapper verbatim. |
| Thermal | CPU, GPU and DDR thermal zones enabled; two passive and one critical CPU trip points exposed, plus an AXP2202 battery zone. No load or trip test. |
| Libraries | `/lib/ld-linux-aarch64.so.1`, glibc 2.33, `/usr/trimui/lib/libSDL2-2.0.so.0` (2.30.8), `/usr/lib/libasound.so.2`. Both local release ELFs request this loader and GLIBC versions through 2.28; the named dependencies are present. This is not a loader test on stock. |
| Video | `fb0` mode 1024×768 at 60 Hz, 32 bpp. `1024,16384` is the **virtual** size. `pvrsrvkm` and `dc_sunxi` loaded; MainUI mapped PowerVR WSEGL, EGL and GLESv2 and held `/dev/dri/renderD128` and `/dev/disp`. Don't assume Mali or a KMS connector. |
| Audio | ALSA card `audiocodec`; MainUI held the playback PCM and control device. The early hook precedes the stock mixer commands. |
| Power | `ondemand` governor, frequencies 408–2000 MHz; AXP2202 battery and USB power supplies, `freeze` and `mem` sleep states. `/sbin/poweroff` is BusyBox. The init shutdown sequence includes `K99umount`. One stock Apps suspend verified below; no register access or shutdown test. |

### Vulkan device creation (no presentation)

A temporary AArch64 probe in RAM loaded stock `/usr/lib/libvulkan.so.1`
while MainUI ran. The loader and the single integrated **PowerVR Rogue
GE8300** both reported **Vulkan 1.3.225** (Rogue DDK 1.19@6345021). Resolve
`vkEnumerateInstanceVersion` through `vkGetInstanceProcAddr(NULL, …)`;
the loader didn't export it directly.

- Created a Vulkan 1.0 instance and logical device without optional extensions.
  Retrieved queue 0 from family 0 (two queues, graphics + compute + transfer).
  One device-local heap reported 1,022,291,968 bytes, including host-visible
  memory types. This isn't a free-memory budget. Maximum 2D dimension: 4096.
- Enumerated 12 instance and 87 device extensions, including `VK_KHR_surface`,
  `VK_KHR_display`, `VK_EXT_headless_surface` and `VK_KHR_swapchain`.
  No draw, queue submission, surface, swapchain or panel access was tested.
- Query the physical device count first, then pass that capacity. The first
  probe passed capacity eight, saw eight reported and crashed inspecting a
  second entry. Two count-first runs found one device and exited cleanly.
  MainUI kept its PID and the temporary probe was removed after each run.

## Power and suspend investigation

**Power triggered real `mem` suspend and wake with Retroflux under stock
Apps.** Unlike the [RG40XX V](rg40xxv.md#open-power-during-an-apps-session),
the Brick didn't need a direct kernel request for this test. Don't add a
second Power handler to the Apps launcher. The [early card hook](#what-ran-at-the-card-hook)
runs **before** stock `keymon` starts, so the same behavior isn't guaranteed
there.

With stock MainUI running, both `keymon` and MainUI held `axp2202-pek`
(`event1` on this boot, advertising only `KEY_POWER`, code 116). `trimui_osdd`
held the virtual controller and `trimui_inputd` held `/dev/uinput`. The PMIC's
`power/wakeup` was enabled and its power-key device tree node specified both
wake edges. `/sys/kernel/debug/suspend_stats` was readable without a debug
mount or settings change.

### Retroflux under stock Apps

The owner launched Retroflux from MainUI, pressed Power during active Game Boy
play and reported that suspend and wake worked as expected.
`/mnt/SDCARD/Apps/Retroflux/launch.sh` ran a pre-rename build of Retroflux
Handheld with `--local` against its own `test` directory. It didn't start a
power helper. This was **not** a boot-hook or `--device` trial.

- The boot ID stayed the same. Successful suspends went from 0 to 1, with
  zero failures. The kernel logged `PM: Suspending system (mem)`, `Suspended
  for 26.149 seconds`, display resume and `PM: suspend exit`.
- Wi-Fi disconnected 10.28 seconds before kernel suspend entry, consistent
  with the delay below. It reconnected with the same IP address this time.
- Stock `keymon`, `trimui_inputd`, `hardwareservice` and `trimui_osdd` kept
  their PIDs. By the follow-up snapshot MainUI was back with a new PID and
  Retroflux had exited. We couldn't compare the game's PID or PCM across wake.
- The Game Boy session log recorded one stall and three audio xruns, with no
  underruns, drops or timeouts. The log doesn't timestamp the xruns, so we
  can't attribute them to wake. Audible recovery remains unconfirmed.

### Stock `keymon`: screen off first, kernel suspend later

`/usr/trimui/features.json` set `suspend` to 1. Static inspection of the running
build of `/usr/trimui/bin/keymon` (SHA-256
`d8a66000b03027d16230692e9fb522b737b04887ed629ea63b7a496d1143b892`)
shows two distinct stages. These are code paths, not measured timings:

1. **Short release.** The handler checks for a press under 1500 ms. From the
   awake state it can turn off the LCD, take down Wi-Fi and create
   `/tmp/system_suspend`. Another short press can reverse this without a
   kernel sleep (`0x404624`–`0x4046a0`, `0x404c48`–`0x404e18`).
2. **Delayed suspend.** A worker checks roughly once per second. In the
   LCD-off state, with `/tmp/stay_alive` absent and more than 10,000 ms
   elapsed, it prepares the radios, creates `/tmp/system_suspended_once` and
   requests `mem` through `/sys/power/state`. It creates
   `/tmp/wakeup_from_suspend` after the request returns (`0x403270`–`0x4035f0`).
   None of these files proves kernel success. Don't create or remove them.

The LCD-off path stops `udhcpc`. Both wake paths can restart Wi-Fi and request
another DHCP lease (`0x4028a0`, `0x402138`, `0x403704`, `0x404e08`). SSH can
drop even without kernel suspend. Check the current address on the handheld
before reconnecting; an address change alone doesn't tell us why it changed.

### Holds and low battery

The same `keymon` build contains at least two shutdown paths. These are static
findings, **not** instructions to exercise either path:

- The held-key worker compares elapsed monotonic time with 1499 and 5999 ms
  (`0x402c84`–`0x402cf4`, `0x402dfc`–`0x402ee4`). From 1.5 seconds it can
  look up `cmd_to_run.sh` and invoke `kill_apps.sh`, which walks descendants
  and uses `SIGKILL`. It can also hide the overlay. From 6 seconds it touches
  `/tmp/poweroff_flag` and requests `poweroff`. A hold isn't a clean Quit or
  a save opportunity. The early hook has no stock Apps command tree.
- With battery status not `Charging` and USB offline, the routine worker
  periodically reads AXP2202 `capacity`. At 10% or less it has LED and
  on-screen warning paths; at 1% or less it goes straight to the flag and
  `poweroff` (`0x402980`–`0x402ad4`, `0x402bf8`–`0x402c30`, `0x4057c0`,
  `0x405860`, `0x405fa0`). The notification script writes a toast for
  `trimui_osdd`. Shutdown code alone doesn't establish visible warnings.

Neither `poweroff` call site waits for a frontend save or calls `sync`
itself. The system shutdown sequence is separate; don't assume our normal
post-exit cleanup or trial finalization runs on these paths.

These are reasons to retain stock policy under Apps and to evaluate stock
`keymon` first at any earlier entry point. They don't establish safe startup
before the vendor's mixer, USB, radio and LED setup or safe shutdown during
an update.

LessUI is a comparison, not evidence of stock behavior. At `0a55d5c1`, its
[tg5040 startup](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/all/paks/LessUI/platforms/tg5040/init.sh#L66-L92)
runs stock `keymon` briefly, starts `trimui_inputd` and `hardwareservice`,
then launches its own `keymon.elf`. Its [common sleep path](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/all/common/api.c#L3035-L3050)
calls `PWR_fauxSleep`; the [Brick backlight code](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/tg5040/platform/platform.c#L328-L338)
sets brightness to zero. Neither establishes a need to emulate sleep.

### Next Apps checks, not yet run

1. With permission, observe a manual launch while Retroflux is still open.
   Check its parent, helper PIDs, input readers and sleep flags. Verify clean
   MENU exit at the library root and return to MainUI. Repeat with an isolated
   fullscreen `--device` build before drawing conclusions about boot.
2. **Screen off only:** in a separate attended test, compare a visible game
   timer or repeatable animation before and after a few seconds dark. Check
   for no new kernel suspend. Did play continue while controls were unavailable?
   The frontend pauses on SDL focus loss; we don't know whether that occurs.
3. **Real sleep:** separately allow 20–30 seconds dark. Keep Retroflux open
   across both snapshots. Record charging state, boot ID, frontend and helper
   PIDs, active PCM and suspend counters. Require kernel `mem` entry, duration
   and resume. Check video, audible playback, controls, volume and no immediate
   re-sleep. A dark screen or SSH loss alone doesn't count.

Use isolated saves, never during a write. Each power test requires separate
approval. Stop on failed wake or unexpected shutdown; don't test long holds
or deliberately discharge the battery.

## Remaining on-device checks

1. Resolve the [boot prerequisites](../PLAN.md#10-staged-hardware-plan) first.
   The input-only hook skips the stock workers and warnings described above.
   Use a backed-up spare card with recovery by removing it. Don't depend on
   SSH or USB surviving early boot.
2. Verify archive extraction and controller readiness with the packaged hook
   on a cold boot. The logging probe only tested entry and return to stock.
3. Check first presentation, buttons, sound at safe volume, power key, battery
   protection and thermal behavior.
4. Verify Quit actually powers off, removal restores stock and a failed update
   recovers. Don't substitute raw PMIC writes for a failed shutdown test.

`mise run check` exercises the hook and failure paths in Bubblewrap with
read-only mock firmware. `mise run docker:test` uses the observed library
**paths** with SDK versions (glibc 2.28 and SDL 2.26.1), not the stock binaries,
kernel, input devices or GPU. Neither test establishes hardware support.
