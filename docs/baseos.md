# BaseOS on the Anbernic RG40XX V

**First reference target, not an installation guide.** We reviewed upstream
[BaseOS v1.7.2](https://github.com/pvaibhav/BaseOS/tree/v1.7.2) (`420a9df`).
A [disposable live trial](#live-trial-on-172) reached the library and ran Pulse
through BaseOS's own frontend handoff. This is not a persistent boot package.
The [RG40XX V Apps trials](rg40xxv.md) used a different OS.

## Why start here?

**We chose BaseOS because it provides the least out-of-the-box frontend
behavior of our initial targets.** It handles hardware initialization,
drivers and storage, but ships no menu to decide how the handheld behaves.

Starting on stock firmware could hide gaps in our runtime. If a volume
button works only because a vendor helper handles it, we haven't built a
portable volume control. Starting on BaseOS makes us define that behavior
first. On the Brick we can then decide which parts to delegate.

On the RG40XX V, the stock menu handled a short Power press but Apps didn't,
even though the kernel could suspend. The stock helpers also have potential
hold and low-battery duties. Replacing the menu would make us resolve those
interactions before we could even test our own sleep behavior.

[BaseOS deliberately leaves the frontend to us](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/PRODUCT.md).
It supplies the H700 hardware support and a documented handoff. We can design
what Power, volume and reconnect **mean** in Retroflux without maintaining a
kernel or imitating a stock menu. Target an independently installed BaseOS;
don't fork it, redistribute an image or make it a dependency of other ports.

The [upstream validation matrix](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/docs/06-status-and-lessons.md)
reports V results including GLES, input, audio, Wi-Fi association and suspend
with other frontends. It doesn't establish Retroflux compatibility, Vulkan
presentation on the V, Bluetooth playback or support for every H700 model.

## Card ownership

**BaseOS owns TF1. Retroflux uses verified TF2 or RAM.** The goal is to
leave the BaseOS installation unmodified, not to keep TF1 write counters
at zero. Never install Retroflux files or hooks on TF1, patch the OS or
redirect Retroflux data there if TF2 is missing. Check the device mounted
at `/mnt/sdcard`: BaseOS can mount a TF1 partition at that same path.

BaseOS may write its own files and filesystem metadata during normal
operation, including boot, reboot and shutdown. For example, its
[shutdown helper](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/overlay/usr/share/baseos/power-quiesce.sh)
refreshes `/data/random-seed` on TF1 when `/data` is writable. That's expected.
Use the native BaseOS shutdown and reboot paths; don't bypass their storage
protections to prevent those writes.

## Handoff and recovery

Both the [normal C path](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/src/init/frontend.h)
and the [shell fallback](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/overlay/usr/sbin/frontend-session)
select a generic frontend on the card mounted at `/mnt/sdcard`. Use the shell
entry point so we can validate the profile, set library paths, manage our own
updates and handle exit. **`System/frontend` takes precedence**; don't ship
both or overwrite another frontend. Don't install a stock `dmenu.bin` hook,
run a MinUI installer or guess which physical card to mount.

Layout on a dedicated test card, relative to `/mnt/sdcard` (shui and
model-specific device settings are still proposed):

```text
System/launch_frontend.sh          BaseOS runs this with /bin/sh
.retroflux/h700/                   Retroflux payload, not the OS
    retroflux-device-session       session supervisor
    retroflux-handheld             existing --device entry point
    Cores/  lib/  shui             matching cores, runtime libraries, recovery UI
.userdata/anbernic/Retroflux/      existing Handheld preferences on the V
.userdata/rg40xxv/device/          proposed model-specific device settings
Roms/  Bios/  Saves/               outside the payload swap
```

- Check `/etc/baseos-release` and the actual hardware before selecting a
  backend. `BASEOS_TARGET=rg40xxv` identifies the image target;
  `BASEOS_DEVICE=rg40xx` is a family, not the model. Version, rotation and
  radio flags are inputs to validation, not proof a device is ready. Translate
  to `RETROFLUX_DEVICE=rg40xxv` and `RETROFLUX_STORAGE=/mnt/sdcard` here.
  No `--baseos` branch in Handheld. See the [device profiles](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/devices.json).
- BaseOS confirms **its OS trial** at session startup, even without a frontend.
  Keep Retroflux's [first-presentation signal](../PLAN.md#6-environment-contract-exported-before-launchsh)
  separate. Neither spawning the runtime nor opening a pipe confirms a payload.
  Shell resolves any Retroflux trial after Handheld has stopped, before shutdown.
- [BusyBox init respawns the session](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/overlay/etc/inittab).
  Returning does **not** shut down or select another frontend. On normal exit,
  finish saves and teardown, sync and call the BaseOS `poweroff` wrapper.
  Guard against re-entry within a boot, including launcher crashes. On failure,
  preserve diagnostics (`/tmp/generic.log` is replaced on launch), stop any
  surviving session before recovery, and offer one-shot `shui` recovery or a
  safe shutdown. Never loop through fresh game launches or assume a stock UI.

## Standalone boot and shutdown

**Development card only: RG40XX V, BaseOS 1.7.2, dedicated TF2 with the
[prepared Pulse library](#keep-pulse-progress-on-tf2).** Use matching
Handheld and supervisor builds with standalone support. Keep the V
attended and charged. Leave headphones and HDMI disconnected; there is
no hotplug protection or verified emergency cutoff. Use a matching
Handheld build for [battery warnings](#standalone-battery-warnings).
**Shut down for storage or unattended use.**

- Hold **Menu** and tap **Volume −/+** to adjust brightness in the
  library, during play or on Pause. Wait for the readback before stepping
  again. Sleep keeps that setting; shutdown returns it to the firmware
  level. Volume alone adjusts the speaker.
- Tap Power to [sleep or wake](#attended-suspend-to-ram-rg40xx-v-only).
  Waking a game returns to **Pause**, even after a quick second tap.
  Choose **Resume** to continue. The library wakes to the library.
  Before sleep, Retroflux writes the automatic state and a one-use boot
  hint to TF2. If power is lost while asleep, the next boot can reopen
  Pause. Normal wake or cancellation removes the hint, not the save.
  **Above 10%**, the V normally suspends after five seconds. **At 10%
  or below on battery**, it stays dark and silent instead. Tap Power again
  within 30 seconds of the first tap to wake, or let it shut down. A
  charger detected at the final check cancels shutdown and relights the
  screen. The library follows the same timing without a game hint.
  To **shut down**, hold Power while awake. Shutdown starts at 1.2 seconds
  without waiting for release. Let go once shutdown starts; don't keep
  holding for a forced cutoff. Let shutdown finish before removing TF2.
- Shut down during play or from Pause to return to **Pause** next boot.
  The game should wait there without advancing or opening audio. Choose
  **Resume** when ready. **Quit Game** returns to the library; shutting
  down there boots back to the library. A clean exit from the library
  also requests shutdown on this card, unlike the one-shot launcher.
- The launcher does not handle updates. To roll back, with the device
  off, remove only the Retroflux `System/launch_frontend.sh` on TF2.
  Leave the saves and other user directories in place. BaseOS will
  return to its missing-frontend screen. To skip a pending game without
  deleting any save, remove only `.retroflux/rg40xxv-resume-v1`.

Use the same [host build inputs](#host-staging) as the live trial:

```sh
stage=$(mktemp -d)
tools/baseos-trial.sh --standalone "$PAYLOAD" "$SYSROOT/usr/lib/libSDL2-2.0.so.0" \
  dist/retroflux-device-session "$stage/baseos"
```

This stages on the host, **not** on a card. Check the physical card and
[handoff prerequisites](#one-handoff-not-an-installer) first. With no
other launcher or process using the card, put the complete staged `h700/`
at `.retroflux/h700/` on TF2. Verify it before publishing the matching
`launch_frontend.sh` last, by same-card rename into `System/`. On a running
BaseOS this can launch immediately. Never overwrite another frontend.

The [standalone launcher](../platforms/anbernic/baseos-standalone.sh)
claims a fresh `/tmp/retroflux-trial/` once per boot. It uses the same
TF2 validation, private session, capped speaker startup and save layout as
TF2 play. Only this launcher sets `RETROFLUX_STANDALONE=1`. A hold sends
`close`, not an emergency kill. After successful game teardown Handheld
may write a small opaque `resume.next` in RAM. The shell publishes it on
TF2 by rename and syncs before transferring control to the stock
`/usr/sbin/poweroff` **outside** the private mount namespace. Keep the
normal BaseOS storage protections; don't use a forced reboot or poweroff.

The next boot consumes and syncs removal of the marker before launching
Handheld. It isn't save data or a path. Handheld checks the library
selection and the normal automatic state before opening Pause. A stale or
missing hint must not launch a different game. Abrupt power loss doesn't
promise a resume point. A failed launch, crash, save error or missing
readiness signal isn't a clean shutdown request. Init re-entry parks
instead of launching another child. Inspect `log` and, if present, `status`
in the RAM directory over ADB; status is the session result, **not** proof
the device powered off. Don't clear the guard with processes running.

### Fresh-session checks on the V

With a copy of the Pulse library, a test supervisor sent the normal live
`close` request on a timer and a test launcher logged instead of powering
off. A new process restored to native Vulkan Pause. At 4.71 s the test
counted one redraw and zero game draws; the PCM was closed. Scripted
Resume opened audio and gameplay reached 58 fps. With the unmodified
Handheld build (`1ed0db9`), a BaseOS handoff showed Resume selected on
the active framebuffer page. Closing again from Pause preserved the
automatic state byte for byte. A mismatched hint returned to the library
without renewing the marker. These were warm handoffs, not cold boots.

In a separate physical test with the original release-triggered supervisor
(`05952a7`), a 1.59 s Power hold during Pulse was followed by USB disconnect.
On the next boot the kernel boot ID changed, the marker was consumed,
and the active framebuffer page showed Pause with Resume selected. After
a minute, the PCM was still closed and the log showed neither audio open
nor a first gameplay frame. The 1.62 s reported by BaseOS was to frontend
handoff, not to visible Pause.

## Live trial on 1.7.2

**Development only.** One RG40XX V, BaseOS 1.7.2 already running with ADB,
TF2 a dedicated FAT32 test card. No reboot, OS installation or cold-start
measurement. The [launcher](../platforms/anbernic/baseos-trial.sh) and
[session setup](../platforms/anbernic/baseos-session.sh) exercise only the
first part of the design above. They neither update nor power off the device.
Keep real game libraries off this card. Use only backed-up Pulse progress
for the [persistent trial](#keep-pulse-progress-on-tf2).

### Host staging

Build Handheld separately on `handheld/baseos`. Prepare the
[trusted V runtime](rg40xxv.md#build-handheld-for-the-rg40xx-v) in the
Handheld checkout and run `mise run handheld:build -- alsa` there. Use the
versioned ALSA build, not the Brick binary. The runtime stays on the host.
Staging includes the [V profile](../platforms/anbernic/rg40xxv.json) as
`profile.json`. Install the profile, session script, supervisor and Handheld
together. The launcher exports the JSON as `RETROFLUX_PROFILE`. It keeps
the existing `.userdata/anbernic/Retroflux` preferences and shared saves.
The built-in pad must match the observed SDL layout exactly (17 buttons,
four axes and one hat). SDL enumerates Menu at 8 and Volume −/+ at 15/16.
A missing profile stops startup before mixer changes.

The trial sets `RETROFLUX_RENDERER=vulkan` (hardware Vulkan first, GLES
fallback) and `RETROFLUX_GAME_TRANSITION=instant` for both the library and
Pulse. Older builds ignore the transition setting. This is a session default,
not a lock: change it in App Settings → Display → Game Transition. Cores can
still request another graphics API.

Use the [CI-pinned sibling](../.github/workflows/check.yml) for the boot workspace's
shui dependency, **not** the newer Handheld checkout. From the boot checkout,
set `PAYLOAD` to the Handheld checkout's `target/alsa` directory and
`SYSROOT` to the pinned toolchain sysroot:

```sh
mise run session:build
stage=$(mktemp -d)
tools/baseos-trial.sh "$PAYLOAD" "$SYSROOT/usr/lib/libSDL2-2.0.so.0" \
  dist/retroflux-device-session "$stage/baseos"
```

This stages files on the **host** only. The helper checks ELF class, byte
order and machine, not provenance or ABI compatibility. Supply trusted inputs.
The tested AArch64 SDL2 2.26.1 came from the [Brick SDK](../tools/build.sh)
(SHA-256 `8c4fa7cf9a2a73f776e2bdbc7797dcb3dbc268c3d58237435901f4184b6460e1`).
The device supplied the loader, libc, versioned ALSA, EGL and GPU drivers.
Don't redistribute captured libraries. Keep the matching Pulse core beside
Handheld under `Cores/`. The helper never creates `System/`. It requires a new directory and writes
`launch_frontend.sh` last. If forcibly killed, inspect and discard that host
stage; don't deploy a partial tree or reuse its path.

### One handoff, not an installer

- Check physical card identity and `/proc/mounts` before each transfer.
  Require `/dev/mmcblk1p1` at `/mnt/sdcard`, RAM at `/tmp`, idle audio, no
  headphones/HDMI, no maintenance, migration, startup sound, pending update,
  installer, existing frontend or prior trial. Never use the TF1 fallback.
  Unchanged TF1 write counters in the results below are observations
  from individual trials, not a pass condition.
- The staged `trial/` corresponds to `.retroflux/baseos-trial/` on TF2.
  Verify all copies before arming. The request is one newline-terminated
  word in a fresh `/tmp/retroflux-trial/request`: `probe` (muted Pulse),
  `library` (muted, interactive), `speaker` (short attenuated Pulse) or
  [`listen`](#attended-speaker-trial) (interactive, speaker enabled for games).
  Only after those checks, publish the intact staged `launch_frontend.sh`
  by same-card rename to `System/launch_frontend.sh`. BaseOS retries it
  without a reboot. Never overwrite another launcher.
- The launcher moves itself to `used.sh` in the trial directory **before**
  launching, consumes the request once and runs with a clean environment
  and a private tmpfs over `/data`. This is isolation from accidental writes,
  not a sandbox for untrusted code. HOME, temporary files and caches stay
  in RAM. By default so do the test ROM, frontend preferences and saves.
  Only `listen` can persist a confirmed speaker setting. No readiness marker
  from an automated probe counts as a library launch.
- [The Rust supervisor](../session/src/main.rs) runs one fixed child. Probe
  deadline: 30 s. Library deadline: 90 s. Timeout (124) and interruption
  kill and reap the frontend; supervisor death also kills it. These are
  failure paths, not save or shutdown protocols. Check `log`, `status` and,
  for the interactive app, `ready` in `/tmp/retroflux-trial/`; early refusals
  can instead appear in `/tmp/generic.log`. Verify no launcher or process
  remains, PCM closed and mixer restored before clearing trial artifacts or
  arming another request. Init returns to the missing-frontend splash.

### Keep Pulse progress on TF2

For an attended `library` or `listen` session with `live` or `suspend` Power,
put exactly `tf2` followed by LF in **`/tmp/retroflux-trial/storage`** before
arming. Omit that file for disposable testing. Probes, timed sessions,
malformed storage requests and nested mounts are refused with this opt-in.
This doesn't install a boot hook. Arm each new session separately.

Prepare the dedicated card **once**, outside the trial payload. The only
game should be `ROMs/pulse/Pulse.pulse` (one zero byte). The launcher won't
create or overwrite it. To keep an existing trial, first stop play cleanly,
back up its RAM `card/` including hidden files and verify the copy. Import
only into empty destinations, never over newer progress. Handheld keys the
library cursor and zoom filenames by the canonical ROMs path, so moving
from RAM changes those keys.

Handheld uses `RETROFLUX_STORAGE=/mnt/sdcard` directly in the private mount
namespace. There's no copy-back or restore from a snapshot on launch:

- `Saves/Retroflux/`: battery saves under `Saves/`, auto and manual slots
  under `States/`, game settings and save metadata under `.retroflux/`.
- `.userdata/anbernic/Retroflux/`: navigation and appearance preferences.
- `ES-DE/gamelists/`: play counts, time and favorites.
- `.retroflux/rg40xxv-play-speaker-v1`: confirmed speaker changes on exit,
  separate from the timed sound test. First start is 6/30. Restore quieter
  steps including mute, cap higher saved settings at 6/30 and start muted
  on invalid records. Volume buttons still cover the full range.

Exit a game normally to publish its auto state. Unlike standalone, this
attended trial checkpoints only battery saves on sleep. The launcher requests a TF2-only
filesystem sync after the child stops, even on failure. That can't recover
unwritten changes from a crash, card removal or sudden loss of power.
Don't remove or export the card while running.

**V check, BaseOS 1.7.2:** Four muted, instrumented runs with separate
RAM homes exited 0. The first saved slot 0. The second returned to the
selected game, auto-resumed and loaded slot 0. With the auto state moved
aside, the third restored the previous SRAM byte (224) and saved 110% UI
zoom. The fourth read back 110% and the new SRAM byte (149). Play count
advanced from one to four. The first run logged one audio underrun; none
of the four logged an xrun. After setting the test data aside, the normal
build reached the library with the imported files verified unchanged.
These are process restarts, not a power-cycle test.

### Simulate power without sleeping

Only in the **muted library** trial, optionally put one newline-terminated
request in `/tmp/retroflux-trial/power` before arming. Choose `tap:N`,
`idle:N` or `hold:N`, with N from 1 to 60 seconds. This is a disposable
test trigger, not a button listener or a saved timeout. Omit the file for
ordinary operation. The 90-second watchdog still applies.

- Tap and idle exercise [one checkpoint and mock wake](architecture.md#power-is-a-negotiated-transition).
  Idle restarts its delay on input. A successful game trial should return
  to Pause, not advance in the background. Check the log for the outcome.
- Hold requests an ordinary frontend exit via game teardown. Check status
  and save artifacts; the supervisor never calls the OS shutdown wrapper.
- These simulated requests do **not** switch off the LCD, write a kernel sleep state,
  change a PMIC setting or exercise a real Power press. Don't infer battery
  drain or hardware recovery from this test.

On the V, a temporary scripted build launched muted Pulse on native Vulkan.
Both `tap:5` and `idle:4` returned to Pause with the PCM closed. Explicit
resume reopened the PCM and advanced 96 more frames in 1.62 s each, with
no logged underruns or xruns. A separate `hold:5` during play exited 0
with a one-byte SRAM file and 141-byte auto state in RAM. These runs used
scripted navigation, not physical inputs or audible playback. An ordinary
build also exited 0 from the library on a simulated hold. Mixer, backlight
and TF1 block write counters were unchanged after cleanup.

The kernel advertised `freeze mem`. In one live library snapshot Handheld
had the controller open, but no process was observed with the separate
`axp2202-pek` event node open. The kernel suspend counters showed zero
successes and failures. A snapshot cannot rule out a kernel handler,
short-lived consumers or a firmware action.

In BaseOS 1.7.2, `rootfs/src/charger-wait.c` handles KEY_POWER for
[charger startup](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/docs/11-charger-only-boot.md),
not normal runtime. The [shutdown wrappers and forced hold](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/docs/05-runtime-power-network.md)
don't establish exclusive tap handling or low-battery protection. No runtime
userspace owner for either was evident in the inspected rootfs. Verify those
independently before enabling sleep. In a passive attended check, a short
Power tap produced one KEY_POWER down/up pair about 130 ms apart. No
visible change, reboot or kernel suspend was observed.

### Try one physical Power cycle without suspending

In the **muted library only**, use `button` instead of a simulated request
in the same RAM file. This reserves the backlight for the supervisor and
disables UI brightness adjustments. Start at native 50 with HDMI disconnected
and no other controller of the LCD or power key. Keep USB connected and
watch the log. Don't hold Power or use personal saves.

- After `watching for one short Power tap`, tap and release within 600 ms.
  The passive reader disarms after 65 seconds without a tap. On a tap,
  the supervisor leases native zero and requests pause and a save.
- Tap again within five seconds to test quick wake. For the second-stage
  check use a fresh run and tap again after about six seconds instead.
  The supervisor can relight before a save finishes, but only a successful
  checkpoint and released controls permit returning to play. A game that
  was already paused should stay paused.
- No second tap? The trial attempts to relight at ten seconds and cancels
  without resuming play. Verify the LCD, lease cleanup, logs and suspend
  counters. This tests **backlight only**, not standby current, kernel
  suspend, firmware wake or emergency shutdown.

Three muted Pulse runs on the V used temporary builds with scripted
navigation and supervisor timers **instead of physical taps**. No system
input was injected. Backlight zero was confirmed by ioctl in under 1 ms,
and the first checkpoint completed in 11–16 ms. These are software timings,
not measured button-to-black or visible wake latency.

| Scripted second tap | Observed result |
| --- | --- |
| 0.8 s | Same running PCM, no reopen. Pulse resumed at 59.9 fps. |
| 6.5 s | PCM closed and second checkpoint acknowledged at 5.15 s. Reopening took about 423 ms; Pulse resumed at 59.2 fps. |
| None | Display driver reported backlight zero with PCM closed. Restored at 10.01 s to Pause, still paused two seconds later. |

All three exited 0 with SRAM and auto state in RAM, startup backlight and
mixer restored, and unchanged TF1 writes and kernel suspend counters.
These runs don't verify a human button cycle or audible output.

### Interactive Power and sound

For an attended session put `live` in the same RAM power file. Use
`listen` for the built-in speaker or `library` for silence. Keep headphones
and HDMI disconnected throughout. Live listening starts low (6 of 30),
allows normal volume adjustments and leaves the saved preference alone
unless [TF2 play](#keep-pulse-progress-on-tf2) was requested.
The simulated and one-cycle trials still require mute.

Tap Power to pause and blank the LCD; tap again to wake. There is no
deadline to press either time. After five seconds and a successful save,
the game releases audio but stays resident. Normal wake restores prior
play or manual pause, then rearms the button. Keep the device attended:
the **CPU stays awake**, and the backlight is not a power indicator.
[Watchdog heartbeats](architecture.md#power-is-a-negotiated-transition)
cover the responsive session, not a hung frontend or lost input device.

### Attended suspend-to-RAM (RG40XX V only)

Only for a supervised test on BaseOS 1.7.2 with the TF2 trial, a charged
battery, a known wake path and nobody else handling Power. Use the same
interactive setup, but explicitly request `suspend` (one line, LF terminated)
in the RAM power file **instead of** `live`. The separate standalone
launcher selects this mode automatically. There is no idle timer, alarm or automatic retry.
Keep the speaker and display connections unchanged. Use disposable or
backed-up Pulse saves.

- Tap and release normally. A second tap during the five-second grace period
  cancels sleep. The attended trial restores the previous play/pause
  state. The standalone card keeps the game on Pause on both quick and
  deep wake.
- After both checkpoints and audio release, the supervisor checks the
  idle route and gain, panel, wake capability, system state, battery (at
  least 25%) and temperature (below 65 °C). The kernel request is `mem`.
  USB debugging can disconnect. A tap during the kernel transition can be
  lost; let entry finish before waking with a **short** Power press.
- Verify [the sleep criteria](../PLAN.md#11-verification-criteria), including
  kernel logs. On a denied or unconfirmed request expect Pause, not
  automatic play. A confirmed wake also leaves gameplay paused if the
  battery reading is missing or below 25%. On unsafe audio readback the
  session exits. Stop on
  failed wake or unexpected shutdown. This is not an emergency shutdown
  policy or approval for unattended use.

A one-shot instrumented Pulse run (timed entry and RTC alarm) recorded
`PM: Suspending system (mem)`, 16.713 seconds suspended, one success and
no failures. The same game process presented 359 frames in 6.04 seconds
after resume with no reported audio underruns. This demonstrates kernel
sleep, not physical wake, audible output or battery drain.

In a second instrumented run, one Pulse process survived three more
`mem` cycles (11.939, 50.282 and 15.699 seconds suspended). Timers replaced
the initiating tap and armed the RTC; the interactive build does neither.
The last wake preserved manual Pause. A separate 761 ms early wake in
the same run kept audio open without another suspend. After each return
to play the LCD read 50, SDL had focus and the controller was present.
No dropped audio, underruns or xruns were reported. Two simulated hold
requests then closed separate sessions cleanly; the second loaded the
first's auto state. TF1 write counters did not advance.

**Physical Power, USB disconnected:** In the interactive build, Pulse
acknowledged pause in 8.8 ms and finished preparation at 5.257 s. The
kernel recorded 161.634 seconds suspended. Power-key interrupt counts
advanced, the RTC interrupt count did not, and the kernel reported five
successful suspends on the same boot with no failures or immediate second
sleep. The same frontend and supervisor survived. Pulse ran at 58.6 fps
after wake, with no reported stalls or audio underruns, then returned to
the library. Both USB samples were offline. Both battery samples read
100% and 3,200,000 on the charge counter, too little change to estimate drain.

For a battery-only measurement, disconnect USB **before** entering sleep
and keep it unplugged through wake. The RAM log samples uptime, USB state,
percentage and the reported charge counter around the request. Use the
kernel log for time asleep. Discard powered or interrupted runs; a short
run with no visible gauge change is not evidence of zero drain.

### Battery status

The [trial supervisor](architecture.md#read-only-battery-trial) now supplies
read-only status to the existing library and pause indicators. The host
requests a fresh snapshot off the UI thread; only the supervisor knows the
BaseOS `axp2202-battery` path. It reads `uevent`, never writes to the PMIC
and doesn't implement a safety service. A missing reading hides the icon.
Unsupervised launches retain Handheld's ordinary Linux battery discovery.

On a live Vulkan library trial, the client logged 90% charging, then 91%
charging on its next idle refresh about a minute later. Both matched sysfs.
The active framebuffer page showed the battery and charging mark. The 90 s
trial deadline still returned 124. A separate muted Pulse probe logged 91%
charging, passed pause, preview and load, restored the library and exited 0.
The probe doesn't verify pause header pixels. The separate
[unplugged suspend test](#attended-suspend-to-ram-rg40xx-v-only) used the
RAM log because disconnecting USB also disconnects ADB.

### Standalone battery warnings

On the dedicated V card, a non-charging low battery triggers a short
warning in the library, in a game or on Pause. Plug in when it appears.
The first awake warning is below **25%**. This is separate from the
10% standalone sleep cutoff.
Warnings escalate at **15%**, **10%** and **5%**. These are software
thresholds, not estimates of remaining minutes or changes to the PMIC.

At **5% or less**, if the battery reports **Discharging** and USB power
is confirmed offline, the supervisor warns twice, checking again five
seconds after each acknowledgment. If the third sample still qualifies,
it requests the same save and orderly shutdown as a Power hold. A normal
game shutdown should restore to Pause next boot. A charger detected
before the last check, a recovery or a missing sample cancels the count.
The check does not depend on a library refresh. A failed save, a hung
process or a hardware cutoff can still prevent a clean shutdown.

**During kernel sleep no Retroflux battery checks run.** There is no
periodic alarm or proven long-duration standby budget. A standalone
checkpoint protects progress, not the battery. For long breaks,
hold Power while awake instead. Leave the firmware safety mechanisms alone.

The warnings and 30-second standby policy are covered with simulated readings and
private socket tests, not a real discharge. Don't drain the device to
test it. See [the Power protocol](architecture.md#power-is-a-negotiated-transition)
for timing and cancellation.

### Session brightness

Both interactive modes opt into [the brightness exchange](architecture.md#brightness-trial)
unless a one-shot physical Power trial owns the panel. Standalone sessions
share the panel with Power.
Use Start → L → Device, then Left or Right. Logical 0–10 maps to **10–50**
in steps of four. Even the lowest setting keeps the backlight on, and
the highest is the firmware's starting value, not maximum panel power.
Don't run with HDMI, a second panel controller or a different starting level.

[BaseOS charger-wait](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/src/charger-wait.c)
shows the LCD 0 ioctl ABI on `/dev/disp`. Only Power can blank the
screen. The supervisor records the before/after pair in a RAM lease before
writing and narrows it to the confirmed level after readback. The shell
runs `restore-panel` after supervisor exit, independently of mixer cleanup.
If a lease remains or restoration fails, stop and inspect the panel and
logs. Do not clear RAM or rearm. An unexpected level isn't overwritten.
This does not protect against losing the launcher itself or power.

On standalone sleep the supervisor checks the last confirmed native
level and records that level and zero before blanking. Wake restores the
chosen level and hands the lease back to the brightness control. If the
supervisor dies instead, the shell can recover from either side of that
transition to firmware level 50.

On the V, a RAM probe read back every step from 50 to 40 and restored 50.
A temporary Handheld build supplied scripted keyboard events to its input
handler: Start, L, Left, Left, Right. The client logged 10 → 9 → 8 → 9,
the framebuffer showed **Brightness 9 / 10** and the display driver reported
49. Killing the supervisor returned 137, stopped Handheld and restored 50.
Both uninstrumented muted Pulse probes passed pause, preview and load.
They reported 58.6 and 58.7 fps, zero and one stall respectively, and no
underruns. TF1 write counters didn't change.
During the first hands-on test all three sweeps registered, but the original
40–50 range was hard to see. With the wider scale a scripted sweep took the
LCD PWM duty from 3,984 to 859 ns in ten steps (20,000 ns period), returning
to 3,984 ns on exit. The owner saw an improvement. This isn't a measurement
of luminance or an unplugged test.

### Muted speaker volume

In `library`, Start → L → Device → Down selects **Speaker volume**. This
is a [mixer control trial](architecture.md#speaker-volume-trial), not audible
playback. The shell installs exit recovery before lowering the idle codec
from its verified baseline of 31 to 0. The [supervisor](../session/src/volume.rs)
requires an exclusive ALSA lock on `lineout volume` on `audiocodec` and
confirms zero before launching Handheld. It keeps the lock through child
exit, independently of the optional status stream. The private PCM keeps
zero-scale samples and SPK off without competing for gain. Fixed probes
still use their original gain hooks.

The controller accepts one step at a time from 0 through 6 only with no
headphones or HDMI, PCM closed and SPK and LINEOUT off. It checks again
after writing. An unexpected route or failed readback disables adjustments
for that session. Don't plug or unplug outputs during a trial; these checks
are not hotplug protection. No preference is saved. Shell recovery refuses
to raise gain if the route or idle check fails. Stop on a restoration error;
require the complete original mixer state, not just closed PCM, after exit.

A temporary Handheld build with scripted navigation stepped from 0 to 6,
clamped there, then returned to 5. The framebuffer showed **5 / 6 (muted)**
alongside Brightness 9 / 10. ALSA confirmed gain 5, locked by the session.
The first library launch exposed an invalid placeholder ROM. The trial now
uses [Pulse's binary column zero](https://github.com/nchapman/retroflux-sdk/blob/a7e2fc831ae4b403a60b07164bc4ec9a03ab8a55/cores/pulse/src/lib.rs#L147-L152),
not ASCII `x`. On repeat the library launched Pulse on Vulkan. Gain stayed
at 5, SPK stayed off and the PCM hardware pointer advanced. Interrupting
the supervisor during playback restored the original mixer and LCD 50.
A second scripted run deliberately disconnected the status stream at 5.
The worker exited; the supervisor retained the locked gain through another
library launch and muted playback. Both controls were restored again.
The separate uninstrumented muted probe passed pause, preview and load
at 58.4 fps with one stall and no underruns. TF1 write counters were
unchanged. Audible response, physical keys and headphones remain untested.

### Attended speaker trial

For the timed trial, choose `listen` only with someone present and headphones and HDMI unplugged
throughout. Check the level in **Device** before launching Pulse. The first
session starts at **0%**; later sessions restore the previous setting.
Tap **Volume −/+** in the library, in a game or on pause. Only the game PCM
switches SPK on. There is no hotplug protection.

The supervisor locks the gain at zero, checks the idle route and verifies
the codec's dB table. Native 0 and 1 both mean mute. Step 0 selects 0;
steps 1–30 select 2–31, from −42 to +1.5 dB in 1.5 dB increments. The UI
rounds the confirmed step to a percentage. The samples are at unity gain.
The muted `library` diagnostic and fixed-gain probes neither read nor write
the listening preference.

On exit, including timeout, the shell publishes the last confirmed change
to `.retroflux/rg40xxv-speaker-v1` on TF2 by same-directory rename after
mixer recovery. The two bytes are the step and its bitwise complement.
Missing, malformed and out-of-range records start at zero. Only the
initial idle lease can restore a saved step. A RAM staging failure reports
an error and clears the old preference if TF2 is still available. Changes
stay in RAM until exit; loss of power or the launcher can lose the latest
change. Check the level before resuming after a failed save.

[Pulse](https://github.com/nchapman/retroflux-sdk/blob/a7e2fc831ae4b403a60b07164bc4ec9a03ab8a55/cores/pulse/src/lib.rs#L191-L200)
generates opposite channels. The first attended run was silent despite
485,376 frames played. Sending left to both outputs made the tone audible
and the physical keys worked, but the old quarter-scale, five-step trial
was very quiet. Keep this channel override specific to the
Pulse library, never normal games. Offline ALSA file captures confirmed
48,000 frames of distinct stereo samples at unity before the override and
two copies of left afterward. This doesn't establish the V's wiring.

A scripted V run with zero-scale samples swept 0 → 30 → 1 with the PCM
closed. Captures showed **100%** and **3%**. A fresh session restored step
1, stepped to 0 and showed **3% → 0%** during Vulkan Pulse. It ended with
zero saved. Both runs exited normally and restored the mixer and LCD;
TF1 write counters held. The game segment recorded two underruns and no
xruns. Confirm loudness with the uninstrumented build.

### Device information

In **Start → L → Device**, the two adjustable levels come first. The next
four rows show battery percentage and charging state, model, firmware and
the active library renderer. These [session facts](architecture.md#device-information)
don't grant control. A game can use a different renderer.

On the V, a temporary build sent SDL joystick events to open this tab,
wrap up to the last row and try A, X and Right. Framebuffer captures showed
all six rows at once, with no adjustment arrows on the information rows.
The screen showed **100% · Not charging**, **Anbernic RG40XX V**,
**BaseOS 1.7.2** and **Vulkan**. For a second launch the test build simulated
Vulkan startup failure. Handheld opened the real Mali GLES driver and the
last row changed to **OpenGL ES** despite the Vulkan preference. Both
launches exited normally with no extra level requests and restored the
mixer and LCD. TF1 write counters didn't change.

### Library shortcuts

In either interactive trial, tap **Volume −/+** to step the speaker level. Hold **Menu** and tap **Volume −/+** for brightness. Both
orders of overlapping presses count as a chord. Menu alone acts on release.
Wait for readback between steps. Only `listen` supports in-game and paused
volume changes. Brightness stays library-only outside the
[standalone launcher](#standalone-boot-and-shutdown). Physical Power modes
open an extra key reader; it never grabs input.

The V's live device tree labels Menu, Volume − and Volume + as Linux codes
312, 114 and 115. The controller advertises 304–316, 354, 1, 114 and 115 in
[SDL 2.26.1 enumeration order](https://github.com/libsdl-org/SDL/blob/release-2.26.1/src/joystick/linux/SDL_sysjoystick.c#L965-L985).
That predicts raw joystick buttons **8, 15 and 16**. Confirm with physical
presses before relying on this mapping. The second keyboard device isn't
another source of shortcuts.

A temporary build sent those joystick events through SDL on the V. Volume +
changed gain from 0 to 1 with SPK off. Menu + Volume − in both press orders
stepped the LCD from 50 to 48 without leaving the library. Pressing both
volume directions together did nothing. Framebuffer captures showed the
transient readback, return of clock and battery, and **Device** at brightness
8/10 and speaker 1/6 (muted). During Vulkan Pulse the same shortcuts made
no level requests and left the game visible. A second run exited normally
with Menu. Both runs restored the mixer and LCD; TF1 write counters held.

### What the hardware showed

| Test | Observed |
| --- | --- |
| Live library handoff | About 0.29 s from the launcher's RAM `started` event to first `ready` creation over ADB, not power-on to visible library. Framebuffer capture showed Library, pulse and All Games. At that sample Handheld RSS was 41,744 KiB, supervisor 932 KiB. |
| Input | SDL opened `ANBERNIC-keys` (17 buttons, four axes, one hat). [System keys](#library-shortcuts) exercised with scripted events and physical presses. |
| TF2 Pulse (initial GLES baseline) | SDL `mali`, 640×480, Mali-G31 GLES 3.2, shared GLES. Both muted and low speaker trials reported 180 presentations, 59.8 fps, zero stalls, pause, save preview, load and library restoration, exit 0. SDL logged missing `setterm` at window setup/teardown. |
| Playback | 48 kHz stereo, S32_LE, 2,048-frame periods. Each TF2 probe reported 149,504 played, no drops, underruns, xruns or timeouts. With SPK on, lineout read 6/31 and the PCM hardware pointer advanced. Audibility and quality need ears. |
| Failure | The library deadline returned 124. TERM sent to our supervisor during a separate muted Pulse run returned 143. The PCM closed, mixer snapshot matched its baseline and no child remained. |
| Graphics comparison | Separate RAM probes with muted codec and framebuffer capture showed changing Pulse pixels on **both** paths. Shared GLES: 59.8 fps, zero stalls. Native Vulkan via PanVK `VK_KHR_display`: 50.8 fps, one stall, Mesa `drmPrimeHandleToFD` errors despite presentation. One audio underrun each during capture. Short samples with Reveal; see the follow-up below. |

Opening the PCM isn't sufficient. With LINEOUT off, `hw_ptr` stuck at 32
and Pulse reported zero frames played despite `RUNNING`. With LINEOUT on,
the DAC mixers routed and lineout gain at mute, the hardware clock advanced.
The firmware default PCM hooks also enable SPK and force digital gain to 63.
Instead we use a private ALSA configuration, zero samples and zero initial
gain by default. Only `speaker` and `listen` enable SPK. The short `speaker`
probe retains native level 6 and quarter-scale samples.
ALSA restores controls on close; shell checks and repairs the known baseline
on child failure. This isn't a hotplug handler or protection against the
entire process tree being killed. Don't change routes during a trial.

### Display handoff

The BaseOS 1.7.2 [PanVK fbdev driver](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/drivers/vulkan/patches/0001-panvk-vk-khr-display-on-fbdev.patch)
saves both framebuffer pages when it creates a swapchain and restores
them, including the original pan offset, when it destroys one. Without
a clear, the firmware logo or missing-frontend prompt can reappear between
the library and Pulse and again during shutdown.

Just before starting the supervisor, the V session clears both 640×480
pages to black once (960 rows at 2560 bytes each). This is best effort,
only for the known 32-bit internal framebuffer. It doesn't replace the
boot logo, change brightness or pan, or compete with the running renderer.

### Vulkan: separate launch from steady play

A second RAM-only pass reproduced the short Vulkan result without framebuffer
capture: 50.1 fps with a fresh Mesa cache and 50.4 with the same cache reused.
A diagnostic build of `a48cd8a` buffered game-step and native redraw timings
on the playback worker and reported them after play. Same V, muted real PCM,
640×480, no display or clock tuning.

- The default Reveal animation took priority over emulation. Between steps
  two and three, 16 consecutive redraws took 519 ms of a 536 ms gap. The
  worker drains queued events before checking the next core deadline, and
  native redraws can each block on presentation. A 720-presentation run
  averaged 56.8 fps including launch; **after the first 30 steps** it ran at
  59.4 steps/s (median interval 16.75 ms), versus 60.0 for shared GLES.
- Selecting **Instant** instead of Reveal in the disposable build removed
  that gap: 58.3–58.7 fps and no counted stalls over 180 presentations,
  59.3 fps and one stall over 720. Pause, save preview, load and library
  return passed. This isolates animation cost; it isn't an equivalent-feature
  speedup. The interactive equivalent is App Settings → Display → Game
  Transition → Instant (session only). The probe and interactive host use
  different event loops; confirm the latter in person.
- A temporary experiment applying overlays on the next active game frame
  instead of redrawing immediately eliminated that long gap. But overlay
  frames still took about 33 ms and the short run reported 4–5 stalls at
  53.9–54.4 fps. Not a fix: don't lose paused or duplicate-frame redraws.
- The Mesa error is consistent with [WSI's cached DMA-BUF capability test](https://github.com/OursCodeur/mali-panvk/blob/436f09104872d06b3d68775c4284e1ffae9af5b4/src/vulkan/wsi/wsi_common_drm.c#L95-L182).
  A failed export becomes `VK_ERROR_FEATURE_NOT_PRESENT`; swapchain setup
  continues. Three messages on both short and long runs, including Instant,
  not one per frame. Requesting mailbox via Mesa didn't remove the gap.

**Vulkan TF2 trial (Handheld `9509497`):** With Instant selected by the
launcher, the one-shot muted probe opened the Vulkan library on Mali-G31
PanVK (`VK_KHR_display`, 640×480), negotiated native Vulkan for Pulse and
restored the Vulkan library. It reported 180 game presentations, 58.5 fps,
zero stalls and no audio underruns or xruns. Pause, unfiltered save preview
and load passed, exit 0. The Mesa warnings remained. This tests the setting,
not a fix for animated launches or a measurement of physical scanout.

**Next attended checks:** confirm speaker mute and usable loudness across the
new range, starting low. Then test headphone policy, independent emergency
protection and graceful recovery before considering an unattended install.
See [attended suspend](#attended-suspend-to-ram-rg40xx-v-only) for the
separate kernel test. No reboot or poweroff tested here.

## Ownership to verify

The OS column summarizes [upstream runtime behavior](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/docs/05-runtime-power-network.md).
The Retroflux column is proposed work, not a list of working controls.

| Area | BaseOS | Retroflux |
| --- | --- | --- |
| Input and display | Kernel devices, udev, GPU and panel metadata | Map system keys and chords once, calibrate brightness and draw feedback. Handheld keeps game input and rendering. |
| Sound | ALSA, mixer utilities, speaker amplifier sequencing | Establish safe levels before playback; verify buttons, headphones, mute, persistence and recovery. Handheld owns the stream. |
| Power | Charger boot, kernel suspend/wake, forced power-off and shutdown wrappers | Verify emergency protection independently. Own normal button and idle policy only when safe; coordinate checkpoints, audio and wake with Handheld. |
| Wi-Fi | Asynchronous radio bring-up, supplicant and DHCP tools, DHCP event hook | Handle late `wlan0`, credentials, association, lease renewal and reconnect without delaying play. Don't assume stock NetworkManager. |
| Bluetooth | Controller setup tools, on-demand D-Bus/BlueZ and BlueALSA | Pair, reconnect and select endpoints; confirm audible output and controller mapping separately. |
| System | Card selection, OS recovery, USB storage mode, time services | Respect maintenance mode, use supported services and update only our payload. |

## First acceptance checks

1. **Package and simulate.** The [library manifest](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/build/manifest/harvest.list)
   lists SDL2 for ARMHF, not AArch64. The trial covers Handheld and Pulse;
   verify the same SDL2 with shui and review redistribution before packaging. Exercise
   wrong profiles, missing libraries, crash/re-entry, failed poweroff and
   rollback in the boot sandbox before hardware trials.
2. **Prove launch and exit.** Use separately approved, attended tests on a
   spare card with isolated games and saves. Establish independent battery,
   thermal and forced-shutdown protection first. Omit the optional startup
   sound: upstream says it uses full gain and can occupy the playback PCM.
   Verify safe audio, actual panel output, controls, Pulse, clean exit and
   recovery. Measure power-on to **visible library**, not just BaseOS's
   [time to frontend handoff](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/docs/09-boot-profiling.md).
3. **Compare renderers.** Establish a GLES baseline, then compare the same
   workload with [PanVK on fbdev](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/docs/13-vulkan.md).
   Record the renderer actually used, orientation, pacing, pause redraw and
   return to library. Driver presence alone doesn't prove presentation.
4. **Build the device features in order.** Follow the [runtime milestones](architecture.md#delivery-and-acceptance).
   Keep suspend disabled until the [power gates](../PLAN.md#11-verification-criteria)
   and separate attended test approval are in place. Validate the same client
   on the Brick before extending support to another H700 model.
