# shellcheck shell=sh
# Anbernic RG35XX Plus, Allwinner H700. Stock runs dmenu.bin on TF1.
PLATFORM=rg35xxplus
SYSTEM_DIR=.retroflux/rg35xxplus
ENTRY=launch.sh
FRONTEND=retroflux-handheld
BOOT_UI=shui
TRIALS=yes
UPDATE_ARCHIVE=Retroflux.tar.gz
TF1=/mnt/mmc
STORAGE=/mnt/sdcard
VENDOR_UI=/mnt/vendor/bin/dmenu.bin
HANDOFF_FILE=dmenu.bin
HANDOFF_ROOT=$TF1

resume_stock() { exec "$VENDOR_UI" "$@"; }

setup_storage() {
	# An installation (including an interrupted swap) on TF1 takes priority.
	# Never redirect a vendor path or unmount another process's card.
	mountpoint -q "$TF1" || return 1
	if [ -d "$TF1/$SYSTEM_DIR" ] || [ -d "$TF1/$SYSTEM_DIR.prev" ] || [ -f "$TF1/$UPDATE_ARCHIVE" ]; then
		STORAGE=$TF1
		return 0
	fi
	[ ! -L "$STORAGE" ] || return 1
	mountpoint -q "$STORAGE" && return 0
	mkdir -p "$STORAGE" || return 1
	mount -t vfat -o rw,utf8,noatime /dev/mmcblk1p1 "$STORAGE" 2>/dev/null ||
		mount -t exfat -o rw,utf8,noatime /dev/mmcblk1p1 "$STORAGE" 2>/dev/null
}

detect_device() {
	strings "$VENDOR_UI" | grep -qx 'RG35xxPlus' && echo rg35xxplus
}

prepare_session() { :; }
