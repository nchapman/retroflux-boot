# shellcheck shell=sh
# Miyoo Mini / Mini Plus. Candidate recurring card hook, not a MainUI
# installer. Only tested with simulated firmware; see docs/miyoo.md.
PLATFORM=miyoo
SYSTEM_DIR=.retroflux/miyoo
ENTRY=launch.sh
FRONTEND=retroflux-miyoo
BOOT_UI=
TRIALS=no
UPDATE_ARCHIVE=Retroflux.tar.gz
STORAGE=/mnt/SDCARD
VENDOR_UI=/customer/app/MainUI
HANDOFF_FILE=.tmp_update/updater
HANDOFF_ROOT=$STORAGE

# Return to the caller; never start a second MainUI or reboot on a guess.
resume_stock() { exit 0; }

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
	# Onion and LessUI also own this path. Never adopt their installations
	# or refresh a different updater when invoked from somewhere else.
	cmp -s "$0" "$STORAGE/$HANDOFF_FILE" || return 1
	for conflict in .tmp_update/runtime.sh .system/miyoomini miyoo/app/MainUI miyoo354/app/MainUI; do
		[ ! -e "$STORAGE/$conflict" ] || return 1
	done
	# --lessui cannot acknowledge a pending first-frame trial.
	[ ! -e "$STORAGE/$SYSTEM_DIR.prev" ]
}

prepare_session() {
	[ -e /dev/fb0 ] && [ -e /dev/input/event0 ] || return 1
	LD_LIBRARY_PATH=/lib:/config/lib:/customer/lib
}
