#!/bin/sh
# One live BaseOS handoff, not a persistent boot hook. Init retries on exit.
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
card=/mnt/sdcard
trial=.retroflux/baseos-trial
ram=/tmp/retroflux-trial

refuse() {
	echo "Retroflux trial: $1" >&2
	exit 1
}

# BaseOS can fall back to TF1 at the same path. Pin the working directory,
# reject stacked mounts, and do all card operations relative to it.
[ "$0" = "$card/System/launch_frontend.sh" ] || refuse 'unexpected entry point'
cd "$card" || refuse 'card unavailable'
[ "$(grep -c ' /mnt/sdcard ' /proc/mounts)" = 1 ] || refuse 'ambiguous mount'
grep -q '^/dev/mmcblk1p1 /mnt/sdcard vfat rw,' /proc/mounts || refuse 'TF2 not mounted'
[ ! -e /run/baseos-shutting-down ] && [ ! -s /run/usb-storage-device ] || refuse 'maintenance mode'
[ ! -e "$trial/used.sh" ] || refuse 'already used'
mv System/launch_frontend.sh "$trial/used.sh" || refuse 'cannot disarm'

grep -q '^tmpfs /tmp tmpfs ' /proc/mounts || refuse 'no RAM storage'
[ -f "$ram/request" ] || refuse 'not armed'
mkdir "$ram/started" || refuse 'request already consumed'
exec >"$ram/log" 2>&1
# Hide TF1's writable partition from this process tree only. Neither the
# system's /data/cache default nor any user card directories are needed.
run() {
	for field in BASEOS=1 BASEOS_VERSION=1.7.2 BASEOS_TARGET=rg40xxv BASEOS_PANEL_ROTATION_CCW=0; do
		grep -Fqx "$field" /etc/baseos-release || refuse 'unexpected firmware'
	done
	grep -qx '640,960' /sys/class/graphics/fb0/virtual_size || refuse 'unexpected profile'
	cd "$trial" || refuse 'missing trial'
	env -i PATH="$PATH" HOME="$ram" TMPDIR="$ram" XDG_CACHE_HOME="$ram" \
		unshare -m --propagation private /bin/sh -ec '
			mount -t tmpfs -o size=1m,nosuid,nodev,noexec tmpfs /data
			exec /bin/sh ./session.sh
		'
}
status=0
(run) || status=$?
printf '%s\n' "$status" >"$ram/status"
exit "$status"
