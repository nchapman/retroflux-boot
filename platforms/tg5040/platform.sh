# shellcheck shell=sh
# TrimUI Brick, firmware 1.1.1. See docs/brick.md for boot order and input.
PLATFORM=tg5040
SYSTEM_DIR=.retroflux/tg5040
ENTRY=launch.sh
FRONTEND=retroflux-handheld
BOOT_UI=shui
TRIALS=yes
UPDATE_ARCHIVE=Retroflux.tar.gz
STORAGE=/mnt/SDCARD
VENDOR_UI=/usr/trimui/bin/MainUI
HANDOFF_FILE=System/starts/retroflux.sh
HANDOFF_ROOT=$STORAGE

# The vendor launcher is our synchronous parent, not a program to restart.
resume_stock() { exit 0; }

setup_storage() {
	grep -q " $STORAGE " /proc/mounts
}

detect_device() {
	strings "$VENDOR_UI" | grep -qx 'Trimui Brick' && echo brick
}

controller_ready() {
	for event in /sys/class/input/event*; do
		[ -e "/dev/input/${event##*/}" ] || continue
		grep -qx 'TRIMUI Player1' "$event/device/name" 2>/dev/null && return 0
	done
	return 1
}

prepare_session() {
	LD_LIBRARY_PATH="${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}/usr/trimui/lib"
	controller_ready && return 0

	# The stock hook runs before the vendor creates its uinput controller.
	# Use the firmware binary and working directory, never payload libraries.
	command -v pidof >/dev/null || return 1
	if ! pidof trimui_inputd >/dev/null; then
		[ -x /usr/trimui/bin/trimui_inputd ] || return 1
		mkdir -p /tmp/trimui_inputd || return 1
		(cd /usr/trimui/bin && exec ./trimui_inputd) </dev/null >/dev/null 2>&1 &
	fi

	# SDL enumerates controllers once at startup. Wait for the device, not a PID.
	attempt=0
	while [ "$attempt" -lt 6 ]; do
		sleep 0.5 || return 1
		controller_ready && return 0
		attempt=$((attempt + 1))
	done
	return 1
}
