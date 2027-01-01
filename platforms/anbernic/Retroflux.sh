#!/bin/sh
# RG40XX V Apps-menu trial. dmenu_ln owns the handoff back to the menu.
set -eu
[ "$(cat /mnt/vendor/oem/board.ini)" = RG40xxV ] || exit 1
root=/mnt/mmc/.retroflux/rg40xxv-trial
[ -x "$root/retroflux-handheld" ] || exit 1
cd "$root"
[ -s ./profile.json ] || exit 1
RETROFLUX_PROFILE=$(cat ./profile.json) || exit 1
export RETROFLUX_PROFILE
exec >"$root/session.log" 2>&1
printf 'Retroflux RG40XX V trial: %s\n' "$(date)"

# The menu already starts mcuCtrl. Follow Clock's volume helper convention,
# but stop only our own child and bound its lifetime even if the shell dies.
helper=/mnt/mod/ctrl/volumeCtrl.dge
if [ -x "$helper" ] && ! pidof volumeCtrl.dge >/dev/null; then
	timeout -k 2s 190s "$helper" &
	monitor=$!
	trap 'kill -TERM "$monitor" 2>/dev/null || :; wait "$monitor" 2>/dev/null || :' EXIT
fi

export RETROFLUX_DEVICE=rg40xxv RETROFLUX_SYSTEM="$root" RETROFLUX_STORAGE="$root"
export RETROFLUX_READY="$root/ready" RETROFLUX_LAUNCH_LOG=1
rm -f "$RETROFLUX_READY"
mkdir -p Roms

# Use the AArch64 Mali libraries observed in Clock. Don't change the helper's
# 32-bit library path. Return even if buttons don't work on the first launch.
status=0
set -- ./retroflux-handheld --device
if [ -x ./bluetooth.sh ] && [ -x ./retroflux-device ] && [ -x ./retroflux-bt ] && [ -x ./shui ]; then
	set -- ./bluetooth.sh
fi
LD_LIBRARY_PATH=/usr/lib timeout -k 3s 180s "$@" || status=$?
printf 'Retroflux exited: %s\n' "$status"
exit "$status"
