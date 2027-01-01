#!/bin/bash
# Exercise the shipped scripts, never the host's mounts, devices or services.
# Usage: tests/run-boot.sh [--busybox] [tg5040|rg35xxplus|rg40xxv|miyoo]
set -euo pipefail

cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
command -v bwrap >/dev/null || {
	echo 'Boot tests require bubblewrap' >&2; exit 1
}
tools/compose.sh "$work/dist" >/dev/null

# No host PATH, /run, procfs, sysfs, home or devices. The only writable binds
# are fixtures. Copy regular utilities rather than exposing all of /usr/bin.
bin=$work/bin
mkdir "$bin"
for tool in sh cat grep ln mkdir rm mv cp dd chmod cmp tar gzip date mktemp strings dirname env stat; do
	cp -L "$(type -P "$tool")" "$bin/$tool"
done
# Exercise the real ash interpreter (including RAM re-exec), tar and binary
# model detection. Keep control of mount, poweroff and fault injection stubs.
if [[ ${1:-} == --busybox ]]; then
	shift
	busybox=${BUSYBOX:-$(type -P busybox || echo /usr/lib/initcpio/busybox)}
	[[ -x $busybox ]] || {
		echo 'Install BusyBox or set BUSYBOX=/path/to/busybox' >&2; exit 1
	}
	cp -L "$busybox" "$bin/busybox"
	for tool in sh tar gzip strings ln; do ln -sf busybox "$bin/$tool"; done
fi
mv "$bin/mv" "$bin/move"
cat >"$bin/mv" <<'EOF'
#!/bin/sh
case $1:$2 in
	*.stage:*) if [ -f /record/fail-swap ]; then exit 1; fi ;;
	*.prev:*.stage) if [ -f /record/fail-retire ]; then exit 1; fi ;;
	*.prev:*) if [ -f /record/fail-restore ]; then exit 1; fi ;;
esac
exec /bin/move "$@"
EOF
cat >"$bin/mountpoint" <<'EOF'
#!/bin/sh
[ "$2" = /mnt/mmc ] || { [ "$2" = /mnt/sdcard ] && [ -f /record/mounted ]; }
EOF
cat >"$bin/mount" <<'EOF'
#!/bin/sh
echo "mount $*" >>/record/calls
[ "$1" = -o ] && exit 0
[ -f /record/fail-"$2" ] && exit 1
: >/record/mounted
EOF
cat >"$bin/pidof" <<'EOF'
#!/bin/sh
case $1 in
	trimui_inputd) [ -f /record/inputd-running ] ;;
	volumeCtrl.dge) [ -f /record/volume-running ] ;;
	keymon | hardwareservice) [ -f "/record/$1" ] ;;
	*) exit 1 ;;
esac
EOF
cat >"$work/trimui_inputd" <<'EOF'
#!/bin/sh
[ "$PWD" = /usr/trimui/bin ] && [ -d /tmp/trimui_inputd ] || exit 1
echo trimui_inputd >>/record/calls
: >/dev/input/event7
EOF
cp -L "$(type -P sleep)" "$bin/nap"
for cmd in umount sync killall rfkill keymon hardwareservice; do
	printf '#!/bin/sh\necho "%s $*" >>/record/calls\n' "$cmd" >"$bin/$cmd"
done
# A real poweroff ends the boot process. Terminate ONLY the parent in the
# private PID namespace. On the host-shell run let the call return first to
# check that a failed shutdown waits instead of returning to stock. Ash has
# a built-in sleep which bypasses the external sleep stub.
cat >"$bin/poweroff" <<'EOF'
#!/bin/sh
echo poweroff >>/record/calls
if [ ! -f /bin/busybox ]; then exit 1; fi
exec /bin/stop-test
EOF
cat >"$bin/sleep" <<'EOF'
#!/bin/sh
echo "sleep $*" >>/record/calls
if [ "$1" = 3600 ]; then exec /bin/stop-test; fi
exec /bin/nap "$@"
EOF
cat >"$bin/stop-test" <<'EOF'
#!/bin/sh
[ -f /boot-under-test ] && [ -f /record/calls ] && [ "$PPID" -gt 1 ] || exit 1
echo test-stopped >>/record/calls
kill -TERM "$PPID"
EOF
cat >"$work/shui" <<'EOF'
#!/bin/sh
echo "shui $*" >>/record/calls
while [ "$#" -gt 0 ]; do
	if [ "$1" = -- ]; then shift; exec "$@"; fi
	shift
done
EOF
cat >"$work/retroflux-handheld" <<'EOF'
#!/bin/sh
if [ "$RETROFLUX_DEVICE" = brick ]; then
	[ "$LD_LIBRARY_PATH" = "$RETROFLUX_SYSTEM/lib:/usr/trimui/lib" ] || exit 1
fi
version=$(cat "$RETROFLUX_SYSTEM/VERSION")
echo "frontend $* device=$RETROFLUX_DEVICE version=$version sd=$RETROFLUX_STORAGE" >>/record/calls
if [ -n "${RETROFLUX_READY:-}" ]; then
	[ -d "$RETROFLUX_SYSTEM.prev" ] || exit 1
	echo trial >>/record/calls
	[ ! -e /record/fail-startup ] || exit 1
	[ ! -e "$RETROFLUX_READY" ] || exit 1
	echo ready >"$RETROFLUX_READY"
	if [ -e /record/quit ]; then exit 0; fi
fi
# A later error must not undo a version that already presented a frame.
exit 3
EOF
printf '#!/bin/sh\necho "stock $*" >>/record/calls\nexit 0\nRG35xxPlus\n' >"$work/stock"
chmod +x "$bin"/* "$work/trimui_inputd" "$work/shui" "$work/retroflux-handheld" "$work/stock"

fail() {
	echo "FAIL: $family / $scenario: $*" >&2
	cat "$calls" "$fixture/record/stderr" >&2
	exit 1
}
called() { grep -qF -- "$1" "$calls" || fail "missing call: $1"; }
absent() { if grep -qF -- "$1" "$calls"; then fail "unexpected call: $1"; fi; }
before() {
	local first second
	first=$(grep -nm1 -F "$1" "$calls" | cut -d: -f1) || fail "missing $1"
	second=$(grep -nm1 -F "$2" "$calls" | cut -d: -f1) || fail "missing $2"
	((first < second)) || fail "$1 should precede $2"
}

fresh() {
	scenario=$1
	entry=/boot-under-test
	fixture=$(mktemp -d "$work/device.XXXXXX")
	mkdir -p "$fixture"/{mnt/mmc,mnt/sdcard,mnt/SDCARD,proc,sys,input,trimui/bin,record}
	calls=$fixture/record/calls
	: >"$calls"
	: >"$fixture/record/stderr"
	if [[ $family == miyoo ]]; then
		sd=/mnt/SDCARD
		vendor=$fixture/customer/app/MainUI
		entry=$sd/.tmp_update/runtime.sh
		mkdir -p "${vendor%/*}" "$fixture/sys/class/graphics/fb0"
		touch "$vendor" "$fixture/input/event0" "$fixture/fb0"
		echo 'Hardware : SigmaStar SStar' >"$fixture/proc/cpuinfo"
		echo 'U:640x480p-60' >"$fixture/sys/class/graphics/fb0/modes"
		echo "/dev/mmcblk0p1 $sd vfat rw 0 0" >"$fixture/proc/mounts"
		cp -R "$work/miyoo-card/." "$fixture$sd/"
	elif [[ $family == tg5040 ]]; then
		sd=/mnt/SDCARD
		vendor=$fixture/trimui/bin/MainUI
		printf '\177ELF\0Trimui Brick\0' >"$vendor"
		# Firmware calls this file synchronously. Re-execing runtrimui.sh
		# instead of exiting back to it would recurse on a real Brick.
		entry=$sd/System/starts/retroflux.sh
		mkdir -p "$fixture${entry%/*}" "$fixture/sys/class/input/event7/device"
		cp "$work/dist/boot-$family.sh" "$fixture$entry"
		cp "$work/stock" "$fixture/trimui/bin/runtrimui.sh"
		cp "$work/trimui_inputd" "$fixture/trimui/bin/"
		echo 'TRIMUI Player1' >"$fixture/sys/class/input/event7/device/name"
		touch "$fixture/input/event7"
		echo "/dev/mmcblk0p1 $sd vfat rw 0 0" >"$fixture/proc/mounts"
	else
		sd=/mnt/sdcard
		vendor=$fixture/mnt/vendor/bin/dmenu.bin
		mkdir -p "${vendor%/*}"
		cp "$work/stock" "$vendor"
		: >"$fixture/record/mounted"
	fi
	card=$fixture$sd
	system=$card/.retroflux/$family
}

# /boot-under-test exists only inside this namespace. Never fall back to a
# host shell if the sandbox cannot start. Keep options in an array so a
# comment or missing line continuation cannot detach the command from bwrap.
boot() {
	local script=$work/dist/boot-$family.sh
	if [[ $family == rg40xxv ]]; then script=platforms/anbernic/Retroflux.sh; fi
	local args=(
		--unshare-all --die-with-parent --new-session --clearenv --chdir /
		--ro-bind /usr/lib /usr/lib --ro-bind /lib /lib --ro-bind-try /lib64 /lib64
		--ro-bind "$bin" /bin --setenv PATH /bin
		--ro-bind "$script" /boot-under-test
		--ro-bind "$fixture/sys" /sys --dir /tmp --dev-bind /dev/null /dev/null
		--bind "$fixture/input" /dev/input
		--ro-bind "$fixture/proc" /proc --bind "$fixture/record" /record
		--bind "$fixture/mnt" /mnt --ro-bind "$fixture/trimui" /usr/trimui
	)
	if [[ $entry == /retroflux-device ]]; then
		args+=(--ro-bind "$work/dist/retroflux-device-$device" "$entry"
			--ro-bind-try "$fixture/retroflux-bt" /retroflux-bt)
	fi
	if [[ $entry == /mnt/sdcard/System/launch_frontend.sh ]]; then
		args+=(--ro-bind "$fixture/bin" /usr/bin --ro-bind "$fixture/sbin" /usr/sbin --ro-bind "$fixture/run" /run)
		if [[ -f $fixture/fb0 ]]; then
			local access=--bind
			if [[ -e $fixture/record/read-only-fb ]]; then access=--ro-bind; fi
			args+=("$access" "$fixture/fb0" /dev/fb0 --ro-bind "$fixture/zero" /dev/zero)
		fi
	fi
	if [[ -d $fixture/etc ]]; then
		args+=(--bind "$fixture/tmp" /tmp --ro-bind "$fixture/etc" /etc)
	fi
	if [[ $family == miyoo ]]; then
		args+=(--ro-bind "$fixture/customer" /customer --ro-bind-try "$fixture/fb0" /dev/fb0)
		if [[ -e $fixture/record/fail-ram ]]; then args+=(--ro-bind "$fixture/record" /tmp); fi
	fi
	: >"$calls"
	local rc=0
	timeout 10s bwrap "${args[@]}" /bin/sh "$entry" "$@" 2>"$fixture/record/stderr" || rc=$?
	if [[ $rc == 143 ]] && grep -qx test-stopped "$calls"; then return 0; fi
	return "$rc"
}
run_boot() {
	boot "$@" || fail "boot exited $?"
	if grep -q '^frontend ' "$calls"; then
		[[ $(grep -c '^frontend ' "$calls") == 1 ]] || fail 'frontend launched more than once'
		before frontend poweroff
	fi
}

payload() {
	mkdir -p "$1"
	cp "$work/dist/boot-$family.sh" "$1/boot.sh"
	if [[ $family == rg35xxplus ]]; then
		cp "$1/boot.sh" "$1/dmenu.bin"
	else
		cp "$1/boot.sh" "$1/retroflux.sh"
	fi
	cp "$work/shui" "$work/retroflux-handheld" payload/launch.sh "$1/"
	echo "$family" >"$1/PLATFORM"
	echo "$2" >"$1/VERSION"
}
archive() {
	local stage=$fixture/stage
	payload "$stage" new
	case ${2:-} in
	wrong) echo other >"$stage/PLATFORM" ;;
	legacy) rm "$stage/retroflux.sh" ;;
	mismatched) echo '# not boot.sh' >>"$stage/retroflux.sh" ;;
	nonexecutable) chmod -x "$stage/retroflux.sh" ;;
	incomplete) rm "$stage/retroflux-handheld" ;;
	esac
	tar -czf "$1/Retroflux.tar.gz" -C "$stage" .
}

expect_stock() {
	if [[ $family == tg5040 ]]; then
		absent stock
	else
		called "stock $1"
	fi
	absent frontend
	absent poweroff
}

common() {
	fresh 'missing vendor firmware'
	rm "$vendor"
	local status=0
	boot || status=$?
	[[ $status == 1 && ! -s $calls ]] || fail 'expected refusal before any device operation'
	grep -q 'missing vendor' "$fixture/record/stderr" || fail 'missing firmware diagnostic'

	fresh 'unrecognized device'
	if [[ $family == tg5040 ]]; then
		echo 'Trimui Smart Pro' >"$vendor"
	else
		printf '#!/bin/sh\necho "stock $*" >>/record/calls\nexit 0\nRG35xxSP\n' >"$vendor"
	fi
	archive "$card"
	run_boot unsupported
	expect_stock unsupported
	[[ -f $card/Retroflux.tar.gz ]] || fail 'consumed update on unsupported hardware'

	fresh 'empty card'
	run_boot stock-arg
	expect_stock stock-arg
	absent trimui_inputd

	fresh 'install, then normal boot'
	archive "$card"
	run_boot
	[[ -x $system/boot.sh && ! -e $card/Retroflux.tar.gz && ! -e $system.stage ]] || fail 'bad install layout'
	absent shui
	called "frontend --device device=$device version=new sd=$sd"
	before frontend poweroff
	called test-stopped
	if [[ ! -f $bin/busybox ]]; then called 'sleep 3600'; fi
	absent killall
	absent rfkill
	absent trimui_inputd
	absent hardwareservice
	absent 'mount -o remount'
	mkdir -p "$card/.userdata/$family"
	printf '#!/bin/sh\necho auto >>/record/calls\n' >"$card/.userdata/$family/auto.sh"
	chmod +x "$card/.userdata/$family/auto.sh"
	run_boot
	before auto frontend
	before frontend poweroff
	absent shui
	grep -q 'exited with status 3' "$card/.userdata/$family/logs/boot.log" || fail 'missing exit status'

	fresh update
	payload "$system" old
	archive "$card"
	run_boot
	called 'shui --fullscreen progress Updating Retroflux… --subtext Do not power off -- tar -xzf'
	before 'progress' frontend
	called trial
	called 'version=new'
	[[ ! -e $system.prev && ! -e $card/Retroflux.tar.gz ]] || fail 'update not cleaned up'

	fresh 'interrupted trial, user quits after first frame'
	payload "$system.prev" old
	payload "$system" pending
	archive "$card"
	touch "$fixture/record/quit"
	run_boot
	called trial
	called 'version=pending'
	absent progress
	[[ ! -e $system.prev && -f $card/Retroflux.tar.gz ]] || fail 'lost deferred update or kept a stale backup'
	run_boot
	called 'version=new'

	fresh 'startup failed before first frame'
	payload "$system" old
	archive "$card"
	touch "$fixture/record/fail-startup" "$card/user-file"
	run_boot
	called trial
	called 'version=new'
	absent 'version=old'
	[[ $(cat "$system/VERSION") == old && -e $card/user-file && ! -e $card/Retroflux.tar.gz ]] || fail 'did not restore previous system'
	run_boot
	called 'version=old'
	absent trial

	fresh 'failed retirement leaves a retryable trial'
	payload "$system.prev" old
	payload "$system" pending
	touch "$fixture/record/fail-retire"
	run_boot
	[[ -d $system.prev && -d $system ]] || fail 'lost trial or backup'
	rm "$fixture/record/fail-retire"
	run_boot
	called trial
	[[ ! -e $system.prev ]] || fail 'backup not retired on retry'

	fresh 'rollback interrupted after moving the failed system aside'
	payload "$system.prev" old
	payload "$system" pending
	touch "$fixture/record/"fail-{startup,restore}
	run_boot
	[[ -d $system.prev && ! -e $system ]] || fail 'expected only backup and stage'
	rm "$fixture/record/fail-restore"
	run_boot
	called 'version=old'
	absent trial

	fresh 'unwritable log directory'
	payload "$system" old
	touch "$card/.userdata"
	run_boot
	called 'version=old'
	before frontend poweroff

	fresh 'failed swap'
	payload "$system" old
	archive "$card"
	touch "$fixture/record/fail-swap"
	run_boot
	called 'version=old'
	[[ -f $card/Retroflux.tar.gz && ! -e $system.stage ]] || fail 'lost valid archive after failed rename'
	rm "$fixture/record/fail-swap"
	run_boot
	called 'version=new'

	fresh 'unsafe archive'
	payload "$system" old
	mkdir -p "$card/Saves" "$fixture/bad/lib"
	ln -s "$sd/Saves" "$fixture/bad/lib/link"
	tar -cf "$fixture/bad.tar" -C "$fixture/bad" lib/link
	rm "$fixture/bad/lib/link"
	mkdir "$fixture/bad/lib/link"
	touch "$fixture/bad/lib/link/unwanted"
	tar -rf "$fixture/bad.tar" -C "$fixture/bad" lib/link/unwanted
	gzip -c "$fixture/bad.tar" >"$card/Retroflux.tar.gz"
	run_boot
	absent 'tar -xzf'
	called 'version=old'
	[[ ! -e $card/Saves/unwanted && ! -e $card/Retroflux.tar.gz ]] || fail 'unsafe archive not rejected'

	local kind
	for kind in wrong truncated incomplete; do
		fresh "$kind archive"
		payload "$system" old
		archive "$card" "$kind"
		if [[ $kind == truncated ]]; then printf 'broken' >"$card/Retroflux.tar.gz"; fi
		run_boot
		called 'shui --fullscreen message Update failed'
		called '--timeout 30'
		called 'version=old'
		[[ ! -e $card/Retroflux.tar.gz && ! -e $system.stage ]] || fail 'failed update not cleaned up'
	done
}

brick_tests() {
	fresh 'stock startup hook with no system'
	rm "$fixture/input/event7"
	run_boot
	expect_stock
	absent trimui_inputd
	[[ ! -e $card/.userdata ]] || fail 'empty hook created card data'

	fresh 'controller not initialized at the early hook'
	rm "$fixture/input/event7"
	archive "$card"
	run_boot
	before trimui_inputd frontend
	[[ $(grep -c '^trimui_inputd$' "$calls") == 1 ]] || fail 'duplicate input daemon'
	absent hardwareservice
	absent keymon
	absent stock

	fresh 'daemon already running without a usable controller'
	touch "$fixture/record/inputd-running"
	echo 'Other joystick' >"$fixture/sys/class/input/event7/device/name"
	archive "$card"
	run_boot
	expect_stock
	absent trimui_inputd
	[[ -f $card/Retroflux.tar.gz && ! -d $system ]] || fail 'update activated without input'

	fresh 'missing vendor input daemon'
	rm "$fixture/input/event7" "$fixture/trimui/bin/trimui_inputd"
	payload "$system" old
	run_boot
	expect_stock

	local kind
	for kind in legacy mismatched nonexecutable; do
		fresh "$kind archive cannot replace the startup hook"
		payload "$system" old
		archive "$card" "$kind"
		run_boot
		called 'Archive is incomplete'
		called 'version=old'
		absent trial
		[[ ! -e $card/Retroflux.tar.gz ]] || fail 'kept incompatible archive'
		cmp "$fixture$entry" "$work/dist/boot-$family.sh" || fail 'replaced card hook'
	done

	fresh 'legacy rollback cannot promote a firmware installer'
	payload "$system.prev" old
	rm "$system.prev/retroflux.sh"
	echo '# old installer' >>"$system.prev/boot.sh"
	payload "$system" pending
	touch "$fixture/record/fail-startup"
	run_boot
	cmp "$fixture$entry" "$work/dist/boot-$family.sh" || fail 'promoted legacy boot script'

	fresh 'rollback cannot promote a mismatched hook'
	payload "$system.prev" old
	echo '# stale hook' >>"$system.prev/retroflux.sh"
	payload "$system" pending
	touch "$fixture/record/fail-startup"
	run_boot
	cmp "$fixture$entry" "$work/dist/boot-$family.sh" || fail 'promoted stale hook'

	fresh 'failed hook replacement leaves active script intact'
	echo '# earlier release' >>"$fixture$entry"
	cp "$fixture$entry" "$fixture/original"
	mkdir "$fixture$entry.new"
	archive "$card"
	run_boot
	called 'version=new'
	cmp "$fixture$entry" "$fixture/original" || fail 'damaged hook on failed rename'
	[[ ! -e $fixture$entry.new/retroflux.sh ]] || fail 'copied into unrelated directory'

	fresh 'handoff staging must not follow a link'
	payload "$system" old
	echo '# earlier release' >>"$fixture$entry"
	echo keep >"$card/other"
	ln -s "$sd/other" "$fixture$entry.new"
	run_boot
	called 'version=old'
	[[ $(cat "$card/other") == keep && ! -L $fixture$entry ]] || fail 'followed staging link'

	fresh 'card-only handoff update and interrupted swap'
	echo '# earlier release' >>"$fixture$entry"
	touch "$card/System/starts/other.sh"
	archive "$card"
	run_boot
	cmp "$fixture$entry" "$system/boot.sh" || fail 'card hook not refreshed'
	[[ -f $card/System/starts/other.sh && ! -e $card/trimui ]] || fail 'changed other app files'
	mv "$system" "$system.prev"
	run_boot
	called 'version=new'
	[[ -x $system/boot.sh ]] || fail 'interrupted update not recovered'
	mv "$system" "$fixture/removed"
	run_boot
	expect_stock
}

anbernic_tests() {
	fresh 'TF2 already mounted'
	archive "$card"
	run_boot
	absent 'mount -t'
	cmp "$fixture/mnt/mmc/dmenu.bin" "$work/dist/boot-$family.sh" || fail 'missing TF1 handoff'

	fresh 'TF2 exfat fallback'
	rm "$fixture/record/mounted"
	touch "$fixture/record/fail-vfat"
	archive "$card"
	run_boot
	before 'mount -t vfat' 'mount -t exfat'
	called "sd=$sd"

	fresh 'no TF2'
	rm "$fixture/record/mounted"
	touch "$fixture/record/"fail-{vfat,exfat}
	run_boot
	called stock
	[[ ! -L $card ]] || fail 'created a TF1 alias'

	fresh 'TF1 wins without disturbing TF2'
	touch "$card/game"
	archive "$fixture/mnt/mmc"
	payload "$system" old
	run_boot
	absent umount
	called 'version=new sd=/mnt/mmc'
	[[ ! -L $card && -f $card/game ]] || fail 'TF2 changed'
	mv "$fixture/mnt/mmc/.retroflux/$family" "$fixture/mnt/mmc/.retroflux/$family.prev"
	run_boot
	called 'version=new sd=/mnt/mmc'

	fresh 'existing symlink is not a card'
	rmdir "$card"
	ln -s /mnt/mmc "$card"
	run_boot
	called stock
	absent 'mount -t'
	[[ -L $card ]] || fail 'changed vendor symlink'
}

# The RG40XX V trial is a menu app, not a boot script. Exercise it with the
# same private PID namespace, firmware fixtures and shutdown guard as boot().
app_tests() {
	cp -L "$(type -P timeout)" "$bin/deadline"
	cat >"$bin/timeout" <<'EOF'
#!/bin/sh
if [ "$3" = 180s ] && [ -e /record/stall ]; then
	shift 3
	exec /bin/deadline -k 1s 0.5s "$@"
fi
exec /bin/deadline "$@"
EOF
	chmod +x "$bin/timeout"
	fresh 'RG40XX V menu session'
	entry=/mnt/mmc/Roms/APPS/Retroflux.sh
	local trial=$fixture/mnt/mmc/.retroflux/rg40xxv-trial
	local board=$fixture/mnt/vendor/oem/board.ini
	local helper=$fixture/mnt/mod/ctrl/volumeCtrl.dge
	mkdir -p "$trial" "${board%/*}" "${helper%/*}" "$fixture${entry%/*}"
	cp platforms/anbernic/Retroflux.sh "$fixture$entry"
	cp platforms/anbernic/rg40xxv.json "$trial/profile.json"
	cat >"$helper" <<'EOF'
#!/bin/sh
trap 'echo helper-stopped >>/record/calls; exit 0' TERM
echo helper-started >>/record/calls
while :; do /bin/nap 1; done
EOF
	cat >"$trial/retroflux-handheld" <<'EOF'
#!/bin/sh
set -eu
[ "$*" = --device ] && [ "$RETROFLUX_DEVICE" = rg40xxv ] || exit 2
[ "$RETROFLUX_PROFILE" = "$(cat profile.json)" ] || exit 2
[ "$LD_LIBRARY_PATH" = /usr/lib ] && [ "$RETROFLUX_STORAGE" = "$PWD" ] || exit 3
[ -d Roms ] && [ ! -e "$RETROFLUX_READY" ] || exit 4
# Wait for the concurrent helper to install its TERM handler.
if [ ! -f /record/volume-running ]; then
	while ! grep -q helper-started /record/calls; do /bin/nap 0.01; done
fi
echo frontend >>/record/calls
echo ready >"$RETROFLUX_READY"
echo 'app diagnostic' >&2
if [ -e /record/stall ]; then exec /bin/nap 20; fi
EOF
	chmod +x "$helper" "$trial/retroflux-handheld"
	printf RG35xxPlus >"$board"
	if boot; then fail 'accepted wrong model'; fi
	absent frontend
	absent helper-started
	printf RG40xxV >"$board"
	mv "$trial/retroflux-handheld" "$trial/frontend"
	for scenario in missing nonexecutable; do
		if [[ $scenario == nonexecutable ]]; then
			mv "$trial/frontend" "$trial/retroflux-handheld"
			chmod -x "$trial/retroflux-handheld"
		fi
		if boot; then fail 'accepted unusable frontend'; fi
		absent frontend
		absent helper-started
		absent poweroff
		[[ ! -e $trial/session.log ]] || fail 'started session without frontend'
	done
	chmod +x "$trial/retroflux-handheld"
	scenario='launch with a supplied Game Boy sample'
	mkdir "$trial/Roms"
	local game="$trial/Roms/Sample Game.gb"
	echo keep >"$game"
	boot || fail 'app did not return normally'
	before helper-started frontend
	before frontend helper-stopped
	absent poweroff
	absent stock
	grep -q 'app diagnostic' "$trial/session.log" || fail 'missing diagnostics'
	[[ -f $trial/ready && ! -e "$fixture/mnt/mmc/Roms/${game##*/}" ]] || fail 'trial storage not isolated'
	[[ ! -e $trial/Roms/Pulse.pulse ]] || fail 'added Pulse to the supplied library'

	scenario='leave a running helper alone and preserve demo data'
	touch "$fixture/record/volume-running"
	boot || fail 'repeat launch failed'
	called frontend
	absent helper-started
	grep -qx keep "$game" || fail 'overwrote existing game'

	scenario='stalled frontend returns to launcher'
	rm "$fixture/record/volume-running"
	touch "$fixture/record/stall"
	local rc=0
	boot || rc=$?
	[[ $rc == 124 ]] || fail "expected timeout, got $rc"
	grep -qx 'Retroflux exited: 124' "$trial/session.log" || fail 'missing deadline diagnostic'
	before frontend helper-stopped
	absent poweroff
}

# /customer/main retries runtime.sh immediately if it returns. The sandbox
# stops the waiting shell at its first long sleep, without a poweroff request.
expect_miyoo_hold() {
	run_boot
	[[ $(<"$calls") == $'sleep 3600\ntest-stopped' ]] || fail 'expected a quiet wait, not a return or shutdown'
}

# Start at the candidate recurring hook from the actual package. No
# MainUI shim, firmware installer, real ARM binaries or hardware services.
miyoo_tests() {
	mkdir "$work/miyoo-build"
	cat >"$work/miyoo-build/retroflux-miyoo" <<'EOF'
#!/bin/sh
set -eu
[ "$#" = 1 ] && [ "$1" = --lessui ] || exit 2
[ "$PWD" = /mnt/SDCARD/.retroflux/miyoo ] && [ "$PWD" = "$RETROFLUX_SYSTEM" ] || exit 3
[ "$LESSUI_PLATFORM" = miyoomini ] && [ "$LESSUI_DEVICE" = "$RETROFLUX_DEVICE" ] || exit 4
[ "$SDCARD_PATH" = /mnt/SDCARD ] && [ "$SAVES_PATH" = "$SDCARD_PATH/Saves" ] || exit 5
[ "$USERDATA_PATH" = "$SDCARD_PATH/.userdata/miyoomini" ] || exit 6
[ "$GFX_FLIPWAIT:$GFX_BLOCKING:$SDL_HIDE_BATTERY" = 1:1:1 ] || exit 7
[ "$LD_LIBRARY_PATH" = "$PWD/lib:/lib:/config/lib:/customer/lib" ] || exit 8
[ -z "${RETROFLUX_READY:-}" ] || exit 9
echo "frontend $LESSUI_DEVICE" >>/record/calls
exit 3
EOF
	local release model panel conflict
	release=$(DIST_DIR="$work" tools/package.sh miyoo "$work/miyoo-build")
	python3 -m zipfile -e "$release" "$work/miyoo-card"
	chmod +x "$work/miyoo-card/.tmp_update/runtime.sh"
	for model in miyoomini miyoominiplus; do
		for panel in '' 560p; do
			fresh "install $model$panel"
			if [[ $model == miyoominiplus ]]; then touch "$fixture/customer/app/axp_test"; fi
			if [[ $panel ]]; then echo 'U:752x560p-60' >"$fixture/sys/class/graphics/fb0/modes"; fi
			run_boot
			grep -qx "frontend $model$panel" "$calls" || fail 'incorrect Mini variant'
			called test-stopped
			absent shui
			absent keymon
			absent stock
			[[ -x $system/retroflux-miyoo && ! -e $card/Retroflux.tar.gz ]] || fail 'failed Mini install'
			[[ ! -e $system/shui && ! -e $system/retroflux-handheld ]] || fail 'unexpected ARM64 payload'
		done
	done

	scenario='keep the installed version until first-frame signaling exists'
	cp "$work/miyoo-card/Retroflux.tar.gz" "$card/"
	echo installed >"$system/VERSION"
	run_boot
	called 'frontend miyoominiplus560p'
	[[ -f $card/Retroflux.tar.gz && ! -e $system.prev && $(<"$system/VERSION") == installed ]] || fail 'attempted update'

	for conflict in vendor ram cpu panel mount fb input runtime .tmp_update/updater .system/miyoomini miyoo/app/MainUI miyoo354/app/MainUI .retroflux/miyoo.prev; do
		fresh "refuse $conflict"
		case $conflict in
		vendor) rm "$vendor" ;;
		ram) touch "$fixture/record/fail-ram" ;;
		cpu) echo sun8i >"$fixture/proc/cpuinfo" ;;
		panel) echo 'U:1280x720p-60' >"$fixture/sys/class/graphics/fb0/modes" ;;
		mount) : >"$fixture/proc/mounts" ;;
		fb) rm "$fixture/fb0" ;;
		input) rm "$fixture/input/event0" ;;
		.tmp_update/updater) echo foreign >"$card/$conflict" ;;
		runtime)
			echo foreign >"$fixture$entry"
			entry=/boot-under-test
			;;
		*) mkdir -p "$card/$conflict" ;;
		esac
		expect_miyoo_hold
		[[ ! -e $system && -f $card/Retroflux.tar.gz ]] || fail 'unexpected install'
		if [[ $conflict == runtime ]]; then
			grep -qx foreign "$card/.tmp_update/runtime.sh" || fail 'replaced foreign runtime'
		elif [[ $conflict == .tmp_update/updater ]]; then
			grep -qx foreign "$card/$conflict" || fail 'replaced foreign updater'
		fi
	done
	fresh 'no payload'
	rm "$card/Retroflux.tar.gz"
	expect_miyoo_hold
	[[ ! -e $card/.userdata ]] || fail 'wrote logs without a payload'

	fresh 'wrong ARM64 executable'
	mkdir "$fixture/bad"
	tar -xzf "$card/Retroflux.tar.gz" -C "$fixture/bad"
	mv "$fixture/bad/retroflux-miyoo" "$fixture/bad/retroflux-handheld"
	tar -czf "$card/Retroflux.tar.gz" -C "$fixture/bad" .
	expect_miyoo_hold
	[[ ! -e $system && ! -e $card/Retroflux.tar.gz ]] || fail 'did not reject incomplete Mini payload'
}

# shellcheck source=tests/device.sh
source tests/device.sh
# shellcheck source=tests/baseos.sh
source tests/baseos.sh

if (($# == 0)); then set -- tg5040 rg35xxplus rg40xxv miyoo; fi
for family in "$@"; do
	case $family in
	tg5040)
		device=brick
		common
		brick_tests
		device_tests
		;;
	rg35xxplus)
		device=rg35xxplus
		common
		anbernic_tests
		;;
	rg40xxv)
		device=rg40xxv
		app_tests
		device_tests
		baseos_tests
		;;
	miyoo) miyoo_tests ;;
	*)
		echo "Unknown family: $family" >&2; exit 1
		;;
	esac
	echo "boot: $family passed"
done
