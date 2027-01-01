#!/bin/sh
# Docker entrypoint. Extract the boot handoff as data only; Bubblewrap tests it.
set -eu
[ -f /.dockerenv ] || exit 1
export RETROFLUX_DEVICE=brick RETROFLUX_STORAGE=/mnt/SDCARD
export RETROFLUX_SYSTEM=/mnt/SDCARD/.retroflux/tg5040 RETROFLUX_READY=/tmp/ready
cd "$RETROFLUX_STORAGE"
cat >/tmp/release.zip
unzip -q /tmp/release.zip
[ -s System/starts/retroflux.sh ] && [ ! -e trimui ] || exit 1
mkdir -p "$RETROFLUX_SYSTEM" ROMs
tar -xzf Retroflux.tar.gz -C "$RETROFLUX_SYSTEM"
[ "$(cat "$RETROFLUX_SYSTEM/PLATFORM")" = tg5040 ]
[ "$(cat "$RETROFLUX_SYSTEM/VERSION")" = dev ]

# Supply the missing binfmt dispatch on the disposable card. Both ARM files
# and launch.sh run unmodified; only the executable names get wrappers.
for program in shui retroflux-handheld; do
	file=$RETROFLUX_SYSTEM/$program
	[ -x "$file" ]
	mv "$file" "$file.arm64"
	cat >"$file" <<'SH'
#!/bin/sh
exec qemu-aarch64 -cpu cortex-a53 -L /sdk \
	-E LD_LIBRARY_PATH="$RETROFLUX_SYSTEM/lib:/usr/trimui/lib:/lib:/usr/lib" -E LD_BIND_NOW=1 \
	-E ALSA_CONFIG_PATH=/dev/null "$0.arm64" "$@"
SH
	chmod +x "$file"
done

# One extraction, even with a nonzero child status.
status=0
"$RETROFLUX_SYSTEM/shui" --headless progress Installing -- sh -c '
	tar -xzOf Retroflux.tar.gz VERSION >>/tmp/versions || exit 1
	exit 37
' || status=$?
if [ "$status" -ne 37 ] || [ "$(cat /tmp/versions)" != dev ]; then
	echo "shui progress: expected one extraction and exit 37, got exit $status" >&2
	exit 1
fi
# Exercise the boot command's real SDL failure path with a complete update.
mkdir /tmp/stage
SDL_VIDEODRIVER=forced-invalid "$RETROFLUX_SYSTEM/shui" --fullscreen progress Updating -- \
	tar -xzf Retroflux.tar.gz -C /tmp/stage
[ "$(cat /tmp/stage/VERSION)" = dev ]
"$RETROFLUX_SYSTEM/retroflux-handheld" --smoke

# Both handheld profiles must reach SDL. Fail before any first frame.
expect_launch_error() {
	status=0
	output=$(SDL_VIDEODRIVER=forced-invalid "$RETROFLUX_SYSTEM/launch.sh" 2>&1) || status=$?
	# The host can log the chosen profile before reporting its failure.
	case $output in
	*'Error: "'*"$1"'"') [ "$status" -eq 1 ] && [ ! -e "$RETROFLUX_READY" ] && return 0 ;;
	esac
	echo "Expected '$1' without a ready marker; got exit $status: $output" >&2
	exit 1
}
RETROFLUX_DEVICE=wrong expect_launch_error 'Missing or invalid RETROFLUX_PROFILE'
expect_launch_error 'forced-invalid not available'
RETROFLUX_PROFILE=$(cat /profile.json)
export RETROFLUX_PROFILE
RETROFLUX_DEVICE=rg40xxv expect_launch_error 'forced-invalid not available'
echo 'Brick Docker test passed: BusyBox release extraction, ARM shui, frontend smoke and --device video failure'
