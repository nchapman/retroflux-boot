# shellcheck shell=sh
# Simulate the Mini Plus runtime branch, not the disposable installer.
# No validated hardware session or recovery path; see docs/miyoo.md.
PLATFORM=miyoo
SYSTEM_DIR=.retroflux/miyoo
ENTRY=launch.sh
FRONTEND=retroflux-miyoo
BOOT_UI=
TRIALS=no
UPDATE_ARCHIVE=Retroflux.tar.gz
STORAGE=/mnt/SDCARD
VENDOR_UI=/customer/app/MainUI
HANDOFF_FILE=.tmp_update/runtime.sh
HANDOFF_ROOT=$STORAGE

# /customer/main would immediately run runtime.sh again. There is no
# verified way to reach the stock branch without altering the card.
resume_stock() {
	echo 'retroflux-boot: refusing Miyoo session; waiting for manual recovery' >&2
	while :; do /bin/sleep 3600; done
}

# Also hold on early failures (missing vendor or RAM copy). Only arm the
# card entry, not tools/package.sh sourcing facts. The RAM exec clears it.
if [ "$0" = "$HANDOFF_ROOT/$HANDOFF_FILE" ]; then trap 'resume_stock' EXIT; fi

detect_device() {
	grep -q 'SStar' /proc/cpuinfo || return 1
	model=miyoomini
	if [ -f /customer/app/axp_test ]; then model=miyoominiplus; fi
	# Unlike LessUI, don't assume VGA when the panel is unknown.
	modes=/sys/class/graphics/fb0/modes
	if grep -q '752x560' "$modes"; then
		echo "${model}560p"
	elif grep -q '640x480' "$modes"; then
		echo "$model"
	else
		return 1
	fi
}

setup_storage() {
	grep -q " $STORAGE " /proc/mounts || return 1
	# A foreign runtime or a coexisting installer belongs to another system.
	cmp -s "$0" "$STORAGE/$HANDOFF_FILE" || return 1
	for conflict in .tmp_update/updater .system/miyoomini miyoo/app/MainUI miyoo354/app/MainUI; do
		[ ! -e "$STORAGE/$conflict" ] || return 1
	done
	# --lessui cannot acknowledge a pending first-frame trial.
	[ ! -e "$STORAGE/$SYSTEM_DIR.prev" ]
}

prepare_session() {
	[ -e /dev/fb0 ] && [ -e /dev/input/event0 ] || return 1
	LD_LIBRARY_PATH=/lib:/config/lib:/customer/lib
}
