# Miyoo Mini and Mini Plus — boot scaffold

**Simulated cards only. Do not extract the ZIP onto a device.** Onion and
LessUI use the same `.tmp_update/updater` path. Extracting a ZIP can replace
that file before any guard runs. The Mini Plus running Retroflux as an Onion
App is evidence for that session, not for startup on stock firmware.

`miyoo` identifies the Boot family. `miyoomini` remains the frontend's LessUI
platform and preferences directory. This does not target the A30 or Flip.

## Exercise on Linux

```sh
mise run boot:test -- miyoo
mise run boot:busybox -- miyoo
```

Both tests unpack the ZIP with a recording frontend and run the packaged
hook in Bubblewrap. They cover the four model/panel combinations, refusal
paths, first install, deferred updates and the simulated shutdown request.
They don't run SDL or measure performance.

To inspect a real payload, use a sibling Retroflux checkout with the
Miyoo host (`../retroflux/docs/miyoo-mini.md`) and its SDK prerequisites:

```sh
(cd ../retroflux && mise run miyoo:build)
mise run package -- miyoo
# Optional: stage the uncompressed tree in a new, empty host directory.
scratch=$(mktemp -d)
mise run deploy -- miyoo --path "$scratch"
```

`dist/retroflux-boot-dev-miyoo.zip` contains `.tmp_update/updater`,
`Retroflux.tar.gz` and `README.txt`. The archive installs under
`/mnt/SDCARD/.retroflux/miyoo`. Packaging takes `retroflux-miyoo` from
`../retroflux/target/miyoo` and an optional `lib/`, not the SDK, Onion App,
ROMs or Brick's AArch64 `shui`. Deployment refuses even a hidden file in the
destination. A real LessUI Tools pak is a separate sibling task, `miyoo:package`.

## What we borrowed from LessUI

Reference: [LessUI `0a55d5c1`](https://github.com/lessui-hq/LessUI/tree/0a55d5c1f1235572426329d68437fb7da944d24b).

- Its `Makefile` stages `miyoo/app` and `miyoo354/app`. The `MainUI` shim
  dispatches on CPU type. `skeleton/BOOT/miyoo/app/miyoomini.sh` installs
  `.tmp_update`; `skeleton/BOOT/common/updater` dispatches `SStar` to
  `workspace/miyoomini/install/boot.sh`. We model **only the recurring
  updater entry**, not that installer. No `MainUI` or `keymon` replacement,
  bootloader environment edits, card tree deletion or respawn loop.
- `workspace/all/paks/LessUI/platforms/miyoomini/init.sh` distinguishes
  Plus by `/customer/app/axp_test` and 560p by `752x560` in fb0 modes. We
  also require `/customer/app/MainUI`, `SStar` in `/proc/cpuinfo`, a known
  panel, mounted `/mnt/SDCARD`, the matching updater and framebuffer/input
  nodes. These are provisional checks, not proof the hardware is ready.
  Missing prerequisites return control without starting the frontend.
- [The platform](../platforms/miyoo/platform.sh) refuses known conflicting
  system trees and unresolved `.prev` backups. It never refreshes the hook.
  [The launcher](../platforms/miyoo/launch.sh) maps the card root to `Roms`,
  `Saves/Retroflux` and `.userdata/miyoomini/Retroflux` through the LessUI
  path variables. It passes `miyoomini` or `miyoominiplus`, with `560p`
  appended for the larger panel, to `retroflux-miyoo --lessui`. Boot logs
  go to `.userdata/miyoo/logs`. The Onion-only video experiment is not used.
- The ARMv7 host has no `--device`/`RETROFLUX_READY` handshake yet. Install
  once, leave subsequent archives untouched, and never substitute an exit
  code for first presentation. The shared boot path requests shutdown after
  launch, unlike a Tools or Onion App session.

## Before any device boot trial

1. Verify stock invocation, mount and working directory, return behavior,
   model markers and recovery on a spare card. Check BusyBox, tar/gzip,
   executable storage and private RAM space. `tools/discover.sh` reports
   selected markers without invoking `axp_test` or dumping CPU serials.
2. Establish who initializes LCD, input, audio, battery and power. LessUI's
   `pre-init.sh` and `init.sh` perform hardware setup and start helpers;
   exporting the same variables does **not** do that. Check the hard-float
   loader, glibc and a compatible SDL 1.2 blitter, rotation, audio server and
   preload requirements. Do not borrow Onion's running framebuffer or launch
   another frontend over SSH. Confirm shutdown separately on each model.
3. Add first-presentation support in the frontend before enabling upgrades.
   Test failed-start rollback and interruption on fixtures first. A graphical
   updater would also need an ARMv7 software-rendered port of `shui`.
