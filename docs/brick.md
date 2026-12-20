# TrimUI Brick: stock firmware 1.1.1

This is a read-only audit of **one Brick** with stock MainUI running. The boot
order below comes from its firmware files, not a trace of a Retroflux boot.
No Retroflux code has been run on the device. Recheck the hook on other
firmware versions; a model string alone doesn't establish compatibility.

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
| Storage | `/mnt/SDCARD` vfat, `/mnt/UDISK` ext4, `/tmp` tmpfs; mounted read-write without `noexec`. No card writes tested. |
| Shell | BusyBox 1.27.2. A pipe-only tar/gzip test listed `/etc/version` as a regular member and compared its extracted stdout byte-for-byte. This did not unpack a release onto FAT. |
| Libraries | `/lib/ld-linux-aarch64.so.1`, glibc 2.33, `/usr/trimui/lib/libSDL2-2.0.so.0` (2.30.8), `/usr/lib/libasound.so.2`. Both local release ELFs request this loader and GLIBC versions through 2.28; the named dependencies are present. This is not a loader test on stock. |
| Video | `fb0` mode 1024×768 at 60 Hz, 32 bpp. `1024,16384` is the **virtual** size. `pvrsrvkm` and `dc_sunxi` loaded; MainUI mapped PowerVR WSEGL, EGL and GLESv2 and held `/dev/dri/renderD128` and `/dev/disp`. Don't assume Mali or a KMS connector. |
| Audio | ALSA card `audiocodec`; MainUI held the playback PCM and control device. The early hook precedes the stock mixer commands. |
| Power | `ondemand` governor, frequencies 408–2000 MHz; AXP2202 battery and USB power supplies, `freeze` and `mem` sleep states. `/sbin/poweroff` is BusyBox. The init shutdown sequence includes `K99umount`. No suspend, register access or shutdown was attempted. |

## Remaining on-device checks

1. Before a boot trial, arrange an attended test with a backed-up spare card
   and recovery by removing it. Don't depend on SSH or USB surviving early boot.
2. Verify that an empty hook returns to stock, and that the real card mount,
   archive extraction and controller become ready on a cold boot.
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
