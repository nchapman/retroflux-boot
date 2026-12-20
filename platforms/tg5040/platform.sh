# shellcheck shell=sh
# TrimUI Brick, Allwinner A133P. Stock runs trimui/app/MainUI on the card.
PLATFORM=tg5040
SYSTEM_DIR=.retroflux/tg5040
ENTRY=launch.sh
UPDATE_ARCHIVE=Retroflux.tar.gz
STORAGE=/mnt/SDCARD
VENDOR_UI=/usr/trimui/bin/MainUI
SHIM=/usr/trimui/bin/runtrimui.sh
STOCK_ENTRY=/usr/trimui/bin/runtrimui-original.sh
if [ ! -f "$STOCK_ENTRY" ]; then STOCK_ENTRY=$SHIM; fi

# Packaging facts, read by tools/package.sh.
# shellcheck disable=SC2034
{
	DEVICES=brick
	HANDOFF_FILE=trimui/app/MainUI
	HANDOFF_IN_ARCHIVE=''
}

write_shim() {
	cat <<'EOF'
#!/bin/sh
# Retroflux: stock mounts the card late.
n=0
while ! grep -q ' /mnt/SDCARD ' /proc/mounts && [ "$n" -lt 40 ]; do
	sleep 0.25
	n=$((n + 1))
done
system=/mnt/SDCARD/.retroflux/tg5040
if [ -x "$system/boot.sh" ]; then
	exec "$system/boot.sh" "$@"
fi
# A power loss between update renames can leave only the backup.
if [ ! -e "$system" ] && [ -x "$system.prev/boot.sh" ]; then
	exec "$system.prev/boot.sh" "$@"
fi
exec /usr/trimui/bin/runtrimui-original.sh "$@"
EOF
}

handoff() {
	# Never remove the stock entry while preparing its replacement. Stage both
	# writes beside their destinations so a failed copy leaves a working boot.
	if ! write_shim | cmp -s - "$SHIM"; then
		if [ "$STOCK_ENTRY" = "$SHIM" ]; then
			cp "$SHIM" "$SHIM.backup" && mv "$SHIM.backup" /usr/trimui/bin/runtrimui-original.sh || return 1
		fi
		write_shim >"$SHIM.new" && chmod +x "$SHIM.new" && mv "$SHIM.new" "$SHIM" || return 1
		log 'installed shim'
	fi
	# A card can contain other TrimUI apps. Only consume our own installer.
	installer=$STORAGE/$HANDOFF_FILE
	if cmp -s "$installer" "$0"; then rm -f "$installer"; fi
}

setup_storage() {
	grep -q " $STORAGE " /proc/mounts || return 1
	mount -o remount,rw,async "$STORAGE" 2>/dev/null || log 'card remount failed'
}

detect_device() {
	if strings "$VENDOR_UI" | grep -q '^Trimui Brick'; then
		echo brick
	else
		echo smartpro
	fi
}

platform_env() {
	PATH="$PATH:/usr/trimui/bin"
	LD_LIBRARY_PATH="${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}/usr/trimui/lib"
}

setup_hardware() {
	sysfs devices/system/cpu/cpu0/cpufreq/scaling_governor userspace
	sysfs devices/system/cpu/cpu0/cpufreq/scaling_setspeed 2000000

	# Rumble motor off; mute/FN switch as input.
	sysfs class/gpio/export 227
	sysfs class/gpio/gpio227/direction out
	sysfs class/gpio/gpio227/value 0
	sysfs class/gpio/export 243
	sysfs class/gpio/gpio243/direction in
	sysfs class/led_anim/max_scale 0
	if [ "$RETROFLUX_DEVICE" = brick ]; then
		sysfs class/led_anim/max_scale_lr 0
		sysfs class/led_anim/max_scale_f1f2 0
	fi
	try_run tinymix set 9 1
	try_run tinymix set 1 0
	try_run usb_device.sh
	mkdir -p /tmp/trimui_inputd
	try_run trimui_inputd &
	try_run hardwareservice &
	try_run killall MtpDaemon wpa_supplicant udhcpc
	try_run rfkill block bluetooth
	try_run rfkill block wifi
}

shutdown() {
	umount -f -l "$STORAGE" 2>/dev/null
	# Mask and clear interrupts, configure shutdown sources, then cut power.
	AXP=/sys/class/axp/axp_reg
	if [ -e "$AXP" ]; then
		for reg in 0x40 0x41 0x42 0x43 0x44 0x48 0x49 0x4A 0x4B 0x4C; do
			echo "${reg}00" >"$AXP"
		done
		echo 0x220A >"$AXP"
		sleep 0.05
		echo 0x2701 >"$AXP"
		sleep 1
	fi
	poweroff
}
