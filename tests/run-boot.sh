#!/bin/bash
# Exercise the shipped scripts, never the host's mounts, devices or services.
# Usage: tests/run-boot.sh [tg5040|rg35xxplus]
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
for tool in sh cat grep mkdir rmdir rm mv cp chmod ln cmp head tar gzip date readlink dirname; do
	cp -L "$(type -P "$tool")" "$bin/$tool"
done
mv "$bin/mv" "$bin/move"
cat >"$bin/mv" <<'EOF'
#!/bin/sh
case $1 in *.stage) if [ -f /record/fail-swap ]; then exit 1; fi ;; esac
exec /bin/move "$@"
EOF
cat >"$bin/mountpoint" <<'EOF'
#!/bin/sh
[ "$2" = /mnt/sdcard ] && [ -f /record/mounted ]
EOF
cat >"$bin/mount" <<'EOF'
#!/bin/sh
echo "mount $*" >>/record/calls
[ "$1" = -o ] && exit 0
[ -f /record/fail-"$2" ] && exit 1
: >/record/mounted
EOF
cat >"$bin/umount" <<'EOF'
#!/bin/sh
echo "umount $*" >>/record/calls
[ "$1" = /mnt/sdcard ] || exit 0
[ -f /record/mounted ] && [ ! -f /record/busy ] || exit 1
mv /mnt/sdcard /mnt/unmounted && mkdir /mnt/sdcard && rm /record/mounted
EOF
for cmd in poweroff sync sleep; do
	printf '#!/bin/sh\necho "%s $*" >>/record/calls\n' "$cmd" >"$bin/$cmd"
done
cat >"$work/shui" <<'EOF'
#!/bin/sh
echo "shui $*" >>/record/calls
while [ "$#" -gt 0 ]; do
	if [ "$1" = -- ]; then shift; exec "$@"; fi
	shift
done
EOF
cat >"$work/retroflux-brick" <<'EOF'
#!/bin/sh
echo "frontend $* device=$RETROFLUX_DEVICE version=$RETROFLUX_VERSION sd=$SDCARD_PATH" >>/record/calls
exit 3
EOF
printf '#!/bin/sh\necho "stock $*" >>/record/calls\nexit 0\nRG35xxPlus\n' >"$work/stock"
chmod +x "$bin"/* "$work/shui" "$work/retroflux-brick" "$work/stock"
ln -s cat "$bin/strings"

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
	mkdir -p "$fixture"/{mnt/mmc,mnt/sdcard,mnt/SDCARD,proc,trimui/bin,record}
	calls=$fixture/record/calls
	: >"$calls"
	: >"$fixture/record/stderr"
	if [[ $family == tg5040 ]]; then
		sd=/mnt/SDCARD
		vendor=$fixture/trimui/bin/MainUI
		echo 'Trimui Brick' >"$vendor"
		cp "$work/stock" "$fixture/trimui/bin/runtrimui.sh"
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
	local args=(
		--unshare-all --die-with-parent --new-session --clearenv --chdir /
		--ro-bind /usr/lib /usr/lib --ro-bind /lib /lib --ro-bind-try /lib64 /lib64
		--ro-bind "$bin" /bin --setenv PATH /bin
		--ro-bind "$work/dist/boot-$family.sh" /boot-under-test
		--dir /sys --dir /tmp --dev-bind /dev/null /dev/null
		--ro-bind "$fixture/proc" /proc --bind "$fixture/record" /record
		--bind "$fixture/mnt" /mnt --bind "$fixture/trimui" /usr/trimui
	)
	: >"$calls"
	bwrap "${args[@]}" /bin/sh "$entry" "$@" 2>"$fixture/record/stderr"
}
run_boot() { boot "$@" || fail "boot exited $?"; }

payload() {
	mkdir -p "$1"
	cp "$work/dist/boot-$family.sh" "$1/boot.sh"
	if [[ $family == rg35xxplus ]]; then cp "$1/boot.sh" "$1/dmenu.bin"; fi
	cp "$work/shui" "$work/retroflux-brick" payload/launch.sh "$1/"
	echo "$family" >"$1/PLATFORM"
	echo "$2" >"$1/VERSION"
}
archive() {
	local stage=$fixture/stage
	payload "$stage" new
	case ${2:-} in
	wrong) echo other >"$stage/PLATFORM" ;;
	incomplete) rm "$stage/retroflux-brick" ;;
	esac
	tar -czf "$1/Retroflux.tar.gz" -C "$stage" .
}

common() {
	fresh 'missing vendor firmware'
	rm "$vendor"
	local status=0
	boot || status=$?
	[[ $status == 1 && ! -s $calls ]] || fail 'expected refusal before any device operation'
	grep -q 'missing vendor' "$fixture/record/stderr" || fail 'missing firmware diagnostic'

	fresh 'empty card'
	run_boot stock-arg
	called 'stock stock-arg'
	absent poweroff
	absent frontend

	fresh 'install, then normal boot'
	archive "$card"
	run_boot
	[[ -x $system/boot.sh && ! -e $card/Retroflux.tar.gz && ! -e $system.stage ]] || fail 'bad install layout'
	absent shui
	called "frontend --device device=$device version=new sd=$sd"
	before frontend poweroff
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
	called 'version=new'
	[[ ! -e $system.prev && ! -e $card/Retroflux.tar.gz ]] || fail 'update not cleaned up'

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
		called 'version=old'
		[[ ! -e $card/Retroflux.tar.gz && ! -e $system.stage ]] || fail 'failed update not cleaned up'
	done
}

brick_tests() {
	fresh 'failed shim write keeps stock intact'
	mkdir "$fixture/trimui/bin/runtrimui.sh.new"
	archive "$card"
	run_boot
	cmp "$fixture/trimui/bin/runtrimui.sh" "$work/stock" || fail 'lost launcher after failed write'

	fresh 'install shim once without removing other apps'
	mkdir -p "$card/trimui/app"
	cp "$work/dist/boot-$family.sh" "$card/trimui/app/MainUI"
	touch "$card/trimui/app/other"
	archive "$card"
	run_boot
	[[ ! -e $card/trimui/app/MainUI && -e $card/trimui/app/other ]] || fail 'incorrect installer cleanup'
	local dir=$fixture/trimui/bin
	grep -q retroflux "$dir/runtrimui.sh" || fail 'shim missing'
	cmp "$dir/runtrimui-original.sh" "$work/stock" || fail 'lost stock launcher'
	entry=/usr/trimui/bin/runtrimui.sh
	mv "$system" "$system.prev"
	run_boot
	called 'version=new'
	[[ -x $system/boot.sh ]] || fail 'interrupted update not recovered'
	if grep -q 'installed shim' "$fixture/record/stderr"; then fail 'shim rewritten'; fi
	mv "$system" "$fixture/removed"
	run_boot stock-arg
	called 'stock stock-arg'
}

anbernic_tests() {
	fresh 'TF2 already mounted'
	archive "$card"
	run_boot
	absent 'mount -t'
	cmp "$fixture/mnt/mmc/dmenu.bin" "$work/dist/boot-$family.sh" || fail 'missing TF1 handoff'

	fresh 'exfat after previous TF1 fallback'
	rm "$fixture/record/mounted"
	rmdir "$card"
	ln -s /mnt/mmc "$card"
	touch "$fixture/record/fail-vfat"
	run_boot
	before 'mount -t vfat' 'mount -t exfat'
	[[ ! -L $card ]] || fail 'stale link'

	fresh 'no TF2'
	rm "$fixture/record/mounted"
	touch "$fixture/record/"fail-{vfat,exfat}
	archive "$fixture/mnt/mmc"
	run_boot
	called "sd=$sd"
	[[ $(readlink "$card") == /mnt/mmc && -x $fixture/mnt/mmc/.retroflux/$family/launch.sh ]] || fail 'no TF1 fallback'

	fresh 'TF1 wins'
	touch "$card/game"
	archive "$fixture/mnt/mmc"
	run_boot
	called 'umount /mnt/sdcard'
	[[ $(readlink "$card") == /mnt/mmc && -f $fixture/mnt/unmounted/game ]] || fail 'bad TF1 switch'

	fresh 'busy TF2'
	touch "$card/game" "$fixture/record/busy"
	archive "$fixture/mnt/mmc"
	payload "$system" old
	run_boot
	called 'umount /mnt/sdcard'
	called 'version=old'
	[[ ! -L $card && -f $card/game ]] || fail 'busy TF2 changed'
}

if (($# == 0)); then set -- tg5040 rg35xxplus; fi
for family in "$@"; do
	case $family in
	tg5040)
		device=brick
		common
		brick_tests
		;;
	rg35xxplus)
		device=rg35xxplus
		common
		anbernic_tests
		;;
	*)
		echo "Unknown family: $family" >&2; exit 1
		;;
	esac
	echo "boot: $family passed"
done
