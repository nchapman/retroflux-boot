# Retroflux Embedded

The boot and update tools around [Retroflux](https://github.com/nchapman/retroflux) on Linux handhelds. A small shell script starts the frontend and handles updates. **shui** draws messages, progress bars and menus using the same UI library as the frontend.

**Development only.** The TrimUI Brick (`tg5040`) and Anbernic RG35XX Plus (`rg35xxplus`) boot paths are tested on simulated cards, not on hardware. The launcher expects a `retroflux-brick` build with `--device` support. The sibling checkout used by CI still uses `--lessui`; the Plus also needs a frontend port. Do not install these development packages on a device yet.

## Run the checks

Use Linux with [mise](https://mise.jdx.dev/), a C toolchain, SDL2 development files, pkg-config, rsync and Bubblewrap with unprivileged user namespaces. Keep a `retroflux` checkout next to this directory: `shui` uses `../retroflux/crates/retroflux-ui` and its Inter Tight font. [CI](.github/workflows/check.yml) pins a compatible revision.

```sh
mise install
mise run check
```

This runs formatting checks, ShellCheck, Clippy, Rust tests, package and deployment tests, and both boot simulations. To test one family: `mise run boot:test -- tg5040`.

**Never run generated boot scripts directly on a host.** They mount cards, change hardware state and power off the device. The test harness runs them only in a private Bubblewrap namespace with fake firmware and stubbed commands. If the sandbox is unavailable, the tests fail rather than running on the host. Don't use `sudo` to work around a failure.

## Try shui

```sh
mise run shui:run -- message 'Update failed' --subtext 'Keeping the previous version.' --confirm OK
printf 'app=Retroflux\nstock=Stock launcher\n' | mise run shui:run -- list --title 'Start'
mise run shui:run -- --headless progress Test -- printf '%s\n' 'one argument'
```

The desktop window uses GLES 2. Use ↑/↓ to move, Z to confirm, X to cancel and Esc for Menu. `list` prints only the selected value. Confirm returns 0, cancel 2, Menu 3 and timeout 124. `progress` runs its command once and passes through its streams and exit status. `--headless` skips SDL; prompts without timers cancel.

## Build and inspect a package

On x86-64 Linux, install the Rust `aarch64-unknown-linux-gnu` target and `qemu-aarch64`. The build reuses the matching SDK from `../retroflux/target/brick/` or extracts it from a digest-pinned Docker image without running the image.

```sh
mise run shui:smoke
VERSION=dev mise run package -- tg5040 ../retroflux/target/brick
```

The smoke test builds `dist/shui` and checks it under QEMU. Packaging takes just `retroflux-brick` and optional `lib/` from the payload directory. `dist/retroflux-dev-tg5040.zip` contains the stock firmware handoff, `Retroflux.tar.gz` and instructions. To inspect an uncompressed development tree, use `mise run deploy -- tg5040 --path "$empty_directory"` with an existing empty scratch directory. This writes files there; it does not mount or format a card.

Only use trusted builds and cards: the archive contains executable code, and the family marker prevents mix-ups, not tampering. First install is silent because shui arrives inside the archive. Updates stage a replacement beside `.retroflux/<family>` and leave `Roms`, `Bios`, `Saves` and `.userdata` outside the swap. Boot logs are in `.userdata/<family>/logs/`.

See [PLAN.md](PLAN.md) for the design, firmware handoffs and remaining hardware checks. Original code is [MIT licensed](LICENSE); the embedded Inter Tight font uses the SIL Open Font License.
