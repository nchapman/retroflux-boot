# shellcheck shell=sh
# Anbernic RG35XX Plus, Allwinner H700. Stock runs dmenu.bin on TF1.
PLATFORM=rg35xxplus
SYSTEM_DIR=.retroflux/rg35xxplus
ENTRY=launch.sh
UPDATE_ARCHIVE=Retroflux.tar.gz
TF1=/mnt/mmc
STORAGE=/mnt/sdcard
VENDOR_UI=/mnt/vendor/bin/dmenu.bin
STOCK_ENTRY=$VENDOR_UI

# Packaging facts, read by tools/package.sh.
# shellcheck disable=SC2034
{
	DEVICES=rg35xxplus
	HANDOFF_FILE=dmenu.bin
	HANDOFF_IN_ARCHIVE=dmenu.bin
}

handoff() {
	# A write failure leaves the existing TF1 launcher intact; retry next boot.
	if ! cmp -s "$SYSTEM/dmenu.bin" "$TF1/dmenu.bin"; then
		cp "$SYSTEM/dmenu.bin" "$TF1/dmenu.bin.new" && mv "$TF1/dmenu.bin.new" "$TF1/dmenu.bin" || return 1
		log 'updated dmenu.bin on TF1'
	fi
}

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

platform_env() { :; }
