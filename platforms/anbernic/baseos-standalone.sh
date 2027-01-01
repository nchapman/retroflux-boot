#!/bin/sh
# Dedicated RG40XX V card. BaseOS init respawns this entry point on exit.
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
card=/mnt/sdcard
ram=/tmp/retroflux-trial
payload=.retroflux/h700
marker=.retroflux/rg40xxv-resume-v1

refuse() {
	echo "Retroflux: $1" >&2
	exit 1
}

# Pin the working directory: the same absolute path can be a TF1 fallback.
# Recheck the original namespace after the private session has exited.
tf2() {
	[ . -ef "$card" ] && [ "$(grep -c ' /mnt/sdcard ' /proc/mounts)" = 1 ] &&
		[ "$(grep -c ' /mnt/sdcard/' /proc/mounts)" = 0 ] &&
		grep -q '^/dev/mmcblk1p1 /mnt/sdcard vfat rw,' /proc/mounts &&
		[ ! -e /run/baseos-shutting-down ] && [ ! -s /run/usb-storage-device ]
}

[ "$0" = "$card/System/launch_frontend.sh" ] || refuse 'unexpected entry point'
grep -q '^tmpfs /tmp tmpfs ' /proc/mounts || refuse 'no RAM storage'
# Claim this boot before touching the payload. A crash, failed poweroff or
# second invocation must not overwrite diagnostics or launch another child.
if ! mkdir "$ram"; then
	cd /
	exec env -i PATH="$PATH" sleep 3600
fi
exec >"$ram/log" 2>&1
cd "$card" || refuse 'card unavailable'
tf2 || refuse 'TF2 unavailable or maintenance active'
for field in BASEOS=1 BASEOS_VERSION=1.7.2 BASEOS_TARGET=rg40xxv BASEOS_PANEL_ROTATION_CCW=0; do
	grep -Fqx "$field" /etc/baseos-release || refuse 'unexpected firmware'
done
grep -qx '640,960' /sys/class/graphics/fb0/virtual_size || refuse 'unexpected profile'
[ -x /usr/sbin/poweroff ] && [ -f "$payload/session.sh" ] || refuse 'missing runtime'
printf 'listen\n' >"$ram/request"
printf 'suspend\n' >"$ram/power"
printf 'tf2\n' >"$ram/storage"

# Only Handheld interprets the game identity. Consume the small hint before
# launching, never the game or save. Even a crashing restore gets one try.
if [ -f "$marker" ]; then
	size=$(stat -c %s "$marker")
	if [ "$size" -gt 0 ] && [ "$size" -le 1024 ]; then
		cp "$marker" "$ram/resume"
	fi
	rm "$marker"
	sync -f .
fi

run() {
	cd "$payload" || exit 1
	exec env -i PATH="$PATH" HOME="$ram" TMPDIR="$ram" XDG_CACHE_HOME="$ram" RETROFLUX_STANDALONE=1 \
		unshare -m --propagation private /bin/sh -ec '
			mount -t tmpfs -o size=1m,nosuid,nodev,noexec tmpfs /data
			exec /bin/sh ./session.sh
		'
}
status=0
(run) || status=$?
printf '%s\n' "$status" >"$ram/status"
[ "$status" = 0 ] || exit "$status"
printf 'ready\n' | cmp - "$ram/ready" || refuse 'frontend never presented'
tf2 || refuse 'TF2 lost at shutdown'
if [ -e "$ram/resume.next" ]; then
	[ -f "$ram/resume.next" ] && [ -s "$ram/resume.next" ] &&
		[ "$(stat -c %s "$ram/resume.next")" -le 1024 ] || refuse 'invalid game marker'
	if [ -e "$marker" ]; then
		# Low-battery standby already published this hint. Never leave a
		# gap in cold recovery while the game is shutting down.
		[ -f "$marker" ] || refuse 'invalid sleep marker'
		cmp "$ram/resume.next" "$marker" || refuse 'sleep marker mismatch'
	else
		[ ! -d "$marker.new" ] || refuse 'occupied game marker'
		cp "$ram/resume.next" "$marker.new"
		mv "$marker.new" "$marker"
	fi
	sync -f .
elif [ -e "$marker" ]; then
	refuse 'missing sleep shutdown receipt'
fi

# Never invoke shutdown under the private /data overmount. Release the card
# and let the firmware quiesce the actual mounts, without inherited overrides.
cd /
exec env -i PATH="$PATH" /usr/sbin/poweroff
