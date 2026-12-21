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

## Why start one vendor helper?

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
| Libraries | `/lib/ld-linux-aarch64.so.1`, glibc 2.33, `/usr/trimui/lib/libSDL2-2.0.so.0` (2.30.8), `/usr/lib/libasound.so.2`. Both local release ELFs request this loader and GLIBC versions through 2.28; the named dependencies are present. This is not a loader test on stock. |
| Video | `fb0` mode 1024×768 at 60 Hz, 32 bpp. `1024,16384` is the **virtual** size. `pvrsrvkm` and `dc_sunxi` loaded; MainUI mapped PowerVR WSEGL, EGL and GLESv2 and held `/dev/dri/renderD128` and `/dev/disp`. Don't assume Mali or a KMS connector. |
| Audio | ALSA card `audiocodec`; MainUI held the playback PCM and control device. The early hook precedes the stock mixer commands. |
| Power | `ondemand` governor, frequencies 408–2000 MHz; AXP2202 battery and USB power supplies, `freeze` and `mem` sleep states. `/sbin/poweroff` is BusyBox. The init shutdown sequence includes `K99umount`. One stock Apps suspend verified below; no register access or shutdown test. |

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
`/mnt/SDCARD/Apps/Retroflux/launch.sh` runs `retroflux-brick --local` against
its own `test` directory. It doesn't start a power helper. This was **not** a
boot-hook or `--device` trial.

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

Stock `keymon` is the first candidate to evaluate, not a service to start
blindly alongside a custom listener. Check its dependencies and long-press
and low-battery behavior before deciding what to run at the early hook.

LessUI is a comparison, not evidence of stock behavior. At `0a55d5c1`, its
[tg5040 startup](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/all/paks/LessUI/platforms/tg5040/init.sh#L66-L92)
runs stock `keymon` briefly, starts `trimui_inputd` and `hardwareservice`,
then launches its own `keymon.elf`. Its [common sleep path](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/all/common/api.c#L3035-L3050)
calls `PWR_fauxSleep`; the [Brick backlight code](https://github.com/lessui-hq/LessUI/blob/0a55d5c1f1235572426329d68437fb7da944d24b/workspace/tg5040/platform/platform.c#L328-L338)
sets brightness to zero. Neither establishes a need to emulate sleep.

### Next checks, not yet run

1. **Read-only first.** Compare running helpers, input readers and the presence
   of `/tmp/stay_alive` in MainUI and a bundled app. Don't start, stop or
   duplicate helpers.
2. **Attended, with permission.** Start in MainUI with no game running. After
   a short tap, allow 20–30 seconds with the screen dark before tapping to wake
   so the worker has time to request `mem`. If successful, compare a bundled
   app. Record charging state, boot ID, process IDs and suspend counters before
   and after each test. Look for `mem` entry, time suspended and
   resume in kernel logs. A new boot ID means reboot; an unchanged ID, dark
   screen or SSH disconnect alone doesn't prove suspend. If wake fails or the
   device powers off, stop. Don't test a long hold or drain the battery.
3. **For a repeat Retroflux test**, keep the app open across both snapshots.
   Compare the frontend PID and active ALSA playback before and after wake.
   Check that PowerVR draws again, input and volume work, and wake doesn't
   trigger another sleep. Use isolated saves and avoid writes in progress.
   Test the early boot environment separately, only with approval.

## Remaining on-device checks

1. Before a boot trial, arrange an attended test with a backed-up spare card
   and recovery by removing it. Don't depend on SSH or USB surviving early boot.
2. Verify archive extraction and controller readiness with the packaged hook
   on a cold boot. The logging probe only tested entry and return to stock.
3. Check first presentation, buttons, sound at safe volume, power key, battery
   protection and thermal behavior. The input helper alone may not provide
   these functions. Verify what the missing `keymon` and `hardwareservice`
   normally do before relying on extended operation.
4. Verify Quit actually powers off, removal restores stock and a failed update
   recovers. Don't substitute raw PMIC writes for a failed shutdown test.

`mise run check` exercises the hook and failure paths in Bubblewrap with
read-only mock firmware. `mise run docker:test` uses the observed library
**paths** with SDK versions (glibc 2.28 and SDL 2.26.1), not the stock binaries,
kernel, input devices or GPU. Neither test establishes hardware support.
