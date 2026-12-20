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

use_tf1() {
	# Never remove files from a mounted card or link inside a nonempty directory.
	rmdir "$STORAGE" && ln -s "$TF1" "$STORAGE"
}

setup_storage() {
	# A second card may have been inserted since the last single-card boot.
	if [ -L "$STORAGE" ]; then
		[ "$(readlink "$STORAGE")" = "$TF1" ] && rm "$STORAGE" || return 1
	fi
	if ! mountpoint -q "$STORAGE"; then
		mkdir -p "$STORAGE" || return 1
		if ! mount -t vfat -o rw,utf8,noatime /dev/mmcblk1p1 "$STORAGE" 2>/dev/null &&
			! mount -t exfat -o rw,utf8,noatime /dev/mmcblk1p1 "$STORAGE" 2>/dev/null; then
			use_tf1
			return
		fi
	fi
	if [ -d "$TF1/$SYSTEM_DIR" ] || [ -f "$TF1/$UPDATE_ARCHIVE" ]; then
		if umount "$STORAGE"; then
			use_tf1
		else
			log 'TF2 busy; keeping it mounted'
		fi
	fi
}

detect_device() {
	model=$(strings "$VENDOR_UI" 2>/dev/null | grep '^RG' | head -n 1)
	case $model in
	RGcubexx) echo rgcubexx ;;
	RG34xx*) echo rg34xx ;;
	RG28xx) echo rg28xx ;;
	RG35xxH*) echo rg35xxh ;;
	RG35xxSP*) echo rg35xxsp ;;
	RG40xxH*) echo rg40xxh ;;
	RG40xxV*) echo rg40xxv ;;
	*) echo rg35xxplus ;;
	esac
}

platform_env() { :; }

setup_hardware() {
	# Keep hardware changes local to this session, not persistent service changes.
	sysfs class/power_supply/axp2202-battery/work_led 0
	if [ ! -e /dev/mali0 ] && [ -f /lib/modules/mali_kbase.ko ]; then
		try_run insmod /lib/modules/mali_kbase.ko
	fi
}

shutdown() {
	if [ -c /dev/fb0 ]; then cat /dev/zero 2>/dev/null >/dev/fb0; fi
	poweroff
}
