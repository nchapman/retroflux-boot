# Retroflux Boot

Read `PLAN.md` for the firmware contracts and open hardware questions. The sibling `../retroflux` checkout is a build input, not part of this repository.

## Commands

- `mise run check` gates changes. `mise run boot:test -- rg35xxplus` tests a single family.
- `mise run shui:smoke` cross-builds and checks the ARM executable under QEMU; it does not test pixels or physical input.

## Conventions

- Device code uses POSIX sh for BusyBox ash. Check critical operations explicitly; hardware probes must remain best effort.
- Change the fragments, not `dist/`. Test the composed scripts that ship.
- Shell owns boot and updates. shui is a one-shot screen, never a daemon. Progress must run its child once even when the display is unavailable.

## Boundaries

- Never execute device scripts on the host, even for debugging. Use `tests/run-boot.sh` inside its mandatory Bubblewrap sandbox. Never fall back to PATH stubs alone, elevate privileges, or change host services to make a test pass.
- Use temporary trees for deploy tests. Do not write real cards, modify boot partitions or launch a desktop UI without explicit permission.
- [BaseOS storage](docs/baseos.md#card-ownership): Retroflux writes only to verified TF2 or RAM. Do not modify the BaseOS installation on TF1. BaseOS may write to its own card during normal operation, including boot, reboot and shutdown.
- Keep archives, SDKs and generated binaries out of Git. Do not claim hardware support based on host tests.
