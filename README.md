# Retroflux Boot

Retroflux Boot (`retroflux-boot`) is the device integration project for **Retroflux Handheld**. Today it provides stock Linux launchers, payload updates, recovery and one-shot boot screens (**shui**). The frontend lives in the [Retroflux workspace](https://github.com/nchapman/retroflux).

**Next target: [BaseOS on the Anbernic RG40XX V](docs/baseos.md).** We chose BaseOS because it provides the **least user-facing behavior out of the box**. It handles the hardware but ships no menu. That makes us build controls, power management and connectivity into our [proposed device runtime](docs/architecture.md) without relying on a stock frontend. The TrimUI Brick will be the first portability test. Neither the runtime nor a BaseOS package ships yet.

**Development only.** The TrimUI Brick (`tg5040`) and Anbernic RG35XX Plus (`rg35xxplus`) boot packages have been tested on simulated cards, not installed on hardware. The Brick launcher needs a sibling `retroflux-handheld` build with `--device` support. The Plus still needs a frontend port. Do not install these development packages on a device yet.

The [Miyoo Mini and Mini Plus scaffold](docs/miyoo.md) uses the `miyoo` family and the separate ARMv7 `retroflux-miyoo` build. It simulates the Mini Plus firmware's `.tmp_update/runtime.sh` handoff. **Do not extract it onto a card:** it can overwrite Onion or bypass LessUI, and there's no verified fallback. Run `mise run boot:busybox -- miyoo` to try the packaged script in isolation.

On one Brick running stock 1.1.1, [temporary card hooks](docs/brick.md#standalone-card-trials) launched Retroflux directly and tested fallback to stock. They used `System/starts/retroflux.sh` without replacing `runtrimui.sh` or creating a `trimui/` application tree. The packaged hook handles controller readiness but doesn't yet reproduce the trials' audio, power and networking setup. The owner reported successful sleep and wake; [kernel suspend](docs/brick.md#power-and-suspend-investigation) was verified only under stock Apps.

The [stock RG40XX V Apps trial](docs/rg40xxv.md#attended-apps-trial-not-a-boot-package) is separate from the Plus boot package. It runs the handheld frontend with an isolated Game Boy library and returns to the vendor menu without changing startup.

## Development

Use Linux with [mise](https://mise.jdx.dev/) (CI uses 2026.12.12), a C toolchain, SDL2 development files, pkg-config, rsync, BusyBox and Bubblewrap with unprivileged user namespaces.

Keep `retroflux/` and `retroflux-boot/` side by side: `shui` uses `../retroflux/crates/retroflux-ui` and its Inter Tight font. For `mise run check`, use the sibling revision pinned in [CI](.github/workflows/check.yml), which tests with stub payloads. Newer `retroflux-ui` revisions that replaced Inter Tight with Geist aren't compatible with this `shui` build. A real package also needs a compatible `retroflux-handheld` payload (see below).

Review `mise.toml` before trusting this checkout, especially after moving it to a new path.

```sh
mise trust
mise install
mise tasks
mise run check
```

`check` is the everyday gate. It needs no display, Docker, device SDK or card. Mise manages Rust (including rustfmt, Clippy and the AArch64 target), Python, shfmt, ShellCheck and actionlint.

| Command | What it does |
| --- | --- |
| `mise run build` | Build host `shui` and compose the `dist/boot-*.sh` scripts |
| `mise run fmt` | Format Rust, shell and `mise.toml` in place; use `fmt:check` for a dry run |
| `mise run lint` | Validate tasks, GitHub Actions workflows, shell scripts and Rust |
| `mise run test` | Run all headless Rust, boot, discovery, package and deploy tests |
| `mise run check` | Check formatting, lint, build and test |
| `mise run ci` | Run `check`, then cross-lint and smoke-test ARM shui under QEMU |

To focus on one family, run `mise run boot:test -- tg5040` with host tools or `mise run boot:busybox -- rg35xxplus` with BusyBox. Set `BUSYBOX=/path/to/busybox` if it's not on PATH or at `/usr/lib/initcpio/busybox`.

**Never run generated boot scripts directly on a host.** They can mount cards, change startup files and request poweroff. The test harness runs them only in a private Bubblewrap namespace with fake firmware and stubbed commands. If the sandbox is unavailable, the tests fail rather than running on the host. Don't use `sudo` to work around a failure.

## Test a Brick release in Docker

On x86-64 Linux, use a local Docker Engine and `qemu-aarch64`. Build the Brick version of Retroflux Handheld before testing:

```sh
(cd ../retroflux && mise run handheld:build -- brick)
mise run docker:test
```

The first build may download the pinned SDK. With the toolchain cached the test works offline. It builds shui, packages a real ZIP and streams it into a disposable container. BusyBox unpacks it on a temporary card. QEMU runs the ARM64 programs as a Cortex-A53 with the Brick SDK loader, glibc, SDL2 and ALSA libraries. The test checks progress and child status, extraction without video, frontend smoke and the packaged `launch.sh` invocation of `retroflux-handheld --device`. A forced video failure must **not** signal readiness.

The image starts from scratch with native BusyBox and QEMU, not a firmware dump or ARM kernel. The non-root container has no network, host mounts, added devices or capabilities. No binfmt registration is needed. Boot and discovery stay in Bubblewrap with fake firmware; Docker never runs the card startup hook or `dmenu.bin`. Neither test proves physical input, graphics, card durability or shutdown.

## Try shui

```sh
mise run shui:run --help
mise run shui:run -- message 'Update failed' --subtext 'Keeping the previous version.' --confirm OK
printf 'app=Retroflux\nstock=Stock launcher\n' | mise run shui:run -- list --title 'Start'
mise run shui:run -- --headless progress Test -- printf '%s\n' 'one argument'
```

The desktop window uses GLES 2. Use ↑/↓ to move, Z to confirm, X to cancel and Esc for Menu. `list` prints only the selected value. Confirm returns 0, cancel 2, Menu 3 and timeout 124. `progress` runs its command once and passes through its streams and exit status. `--headless` skips SDL; prompts without timers cancel.

## Build and inspect a package

For `ci` and `shui:smoke`, install `qemu-aarch64` on x86-64 Linux. The build reuses the matching SDK from `../retroflux/target/brick/` or extracts it from a digest-pinned Docker image without running the image.

```sh
(cd ../retroflux && mise run handheld:build -- brick)
mise run shui:smoke
mise run package tg5040 --version dev
```

The smoke test builds `dist/shui` and checks it under QEMU. For the Brick and RG35XX Plus, packaging takes just `retroflux-handheld` and optional `lib/` from the payload directory (default `../retroflux/target/brick`). `--version` overrides `VERSION`, which defaults to `dev`. See `mise run package --help` and `mise run deploy --help` for options. `dist/retroflux-boot-dev-tg5040.zip` contains the stock firmware handoff, `Retroflux.tar.gz` and instructions. To inspect an uncompressed development tree, use `mise run deploy -- tg5040 --path "$empty_directory"` with an existing empty scratch directory. This writes files there; it does not mount or format a card.

**Earlier development builds:** old boot hooks reject archives containing only the renamed frontend. For the first upgrade, use the matching hook and archive from the same ZIP, not an archive alone. Later updates still use `Retroflux.tar.gz`. Device IDs, library and save paths haven't changed.

The following update behavior applies to the Brick and RG35XX Plus. Miyoo defers updates after first install because the ARMv7 frontend cannot signal readiness yet.

Only use trusted builds and cards: the archive contains executable code, and the family marker prevents mix-ups, not tampering. First install is silent because shui arrives inside the archive. Updates stage a replacement beside `.retroflux/<family>` and leave `Roms`, `Bios`, `Saves` and `.userdata` outside the swap. A previous system is retained until the updated frontend reports its first presentation and exits. Without that signal the previous system is restored for next boot. Boot logs are in `.userdata/<family>/logs/`.

For hardware bring-up, `tools/discover.sh` is a **read-only, on-device** probe. Run `sh discover.sh` manually on stock firmware, not on your workstation. Inspect the output before sharing it; the tool does not upload anything.

See the [proposed Handheld device architecture](docs/architecture.md) for the boundary between the app and device backends. [PLAN.md](PLAN.md) covers firmware handoffs and remaining hardware checks. Original code is [MIT licensed](LICENSE); the embedded Inter Tight font uses the SIL Open Font License.
