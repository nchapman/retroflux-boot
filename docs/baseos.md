# BaseOS on the Anbernic RG40XX V

**First reference target, not an installation guide.** We reviewed upstream
[BaseOS v1.7.2](https://github.com/pvaibhav/BaseOS/tree/v1.7.2) (`420a9df`).
No Retroflux package or hardware result exists for this combination yet.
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

## Handoff and recovery

Both the [normal C path](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/src/init/frontend.h)
and the [shell fallback](https://github.com/pvaibhav/BaseOS/blob/v1.7.2/rootfs/overlay/usr/sbin/frontend-session)
select a generic frontend on the card mounted at `/mnt/sdcard`. Use the shell
entry point so we can validate the profile, set library paths, manage our own
updates and handle exit. **`System/frontend` takes precedence**; don't ship
both or overwrite another frontend. Don't install a stock `dmenu.bin` hook,
run a MinUI installer or guess which physical card to mount.

Proposed layout on a dedicated test card, relative to `/mnt/sdcard`:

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
   lists SDL2 for ARMHF, not AArch64. Plan to ship a compatible AArch64 SDL2
   for Handheld and shui. Verify the actual loader, versioned ALSA imports,
   graphics dependencies and Pulse core against the target runtime. Exercise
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
