#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
command -v bwrap >/dev/null || {
	echo 'Discovery tests require bubblewrap' >&2; exit 1
}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{bin,proc,sys,dev,mnt,trimui,customer,etc}
cp -L "$(type -P sh)" "$work/bin/sh"

# No host procfs, sysfs, devices, network, or writable fixture binds.
discover() {
	local args=(
		--unshare-all --die-with-parent --new-session --clearenv --chdir /
		--ro-bind /usr/lib /usr/lib --ro-bind /lib /lib --ro-bind-try /lib64 /lib64
		--ro-bind "$work/bin" /bin --setenv PATH /bin --setenv PRIVATE SECRET
		--ro-bind "$work/proc" /proc --ro-bind "$work/sys" /sys
		--ro-bind "$work/dev" /dev --ro-bind "$work/mnt" /mnt
		--ro-bind "$work/customer" /customer --ro-bind "$work/trimui" /usr/trimui --ro-bind "$work/etc" /etc
		--ro-bind "$PWD/tools/discover.sh" /discover-under-test
		--remount-ro /
	)
	bwrap "${args[@]}" /bin/sh /discover-under-test >"$work/report" 2>"$work/errors" || {
		cat "$work/errors" >&2; exit 1
	}
	if [[ -s $work/errors ]] || grep -q SECRET "$work/report"; then
		cat "$work/errors" "$work/report" >&2; exit 1
	fi
}
expect() {
	grep -Fxq "$1" "$work/report" || {
		echo "Missing: $1" >&2
		cat "$work/report" >&2; exit 1
	}
}

discover
expect 'strings: no'
expect 'poweroff: no'
expect '/usr/trimui/bin/MainUI: missing'

for cmd in tr grep head strings; do cp -L "$(type -P "$cmd")" "$work/bin/$cmd"; done
for cmd in poweroff tar mount; do
	printf '#!/bin/sh\necho SECRET >&2\n' >"$work/bin/$cmd"
	chmod +x "$work/bin/$cmd"
done
put() {
	mkdir -p "$work/${1%/*}"
	printf '%b\n' "$2" >"$work/$1"
}
put proc/sys/kernel/osrelease 5.4-fixture
put proc/device-tree/model 'Trimui Brick\0'
put proc/device-tree/compatible 'trimui,tg5040\0allwinner,sun50i\0'
put proc/device-tree/serial-number SECRET
put proc/1/comm init
put proc/22/comm trimui_inputd
put proc/22/cmdline SECRET
put proc/23/comm SECRET
put proc/24/comm audioserver
put proc/cpuinfo 'Hardware : SStar\nSerial : SECRET'
put customer/app/MainUI SECRET
put customer/app/axp_test SECRET
put mnt/SDCARD/.tmp_update/updater SECRET
put mnt/SDCARD/.tmp_update/runtime.sh SECRET
put customer/main 'SECRET /mnt/SDCARD/.tmp_update/runtime.sh'
put proc/25/comm runtime.sh
put proc/26/comm batmon
put proc/mounts 'SECRET /mnt/SDCARD vfat rw,noexec,SECRET 0 0\nSECRET /mnt/mmc exfat ro 0 0\nSECRET /SECRET ext4 rw 0 0'
put etc/version 1.1.1
put etc/openwrt_version 4.0.0
put trimui/bin/runtrimui.sh 'SECRET\nSDCARD_START_SCRIPTS_DIR=/mnt/SDCARD/System/starts'
put trimui/bin/trimui_inputd SECRET
put sys/class/graphics/fb0/modes 'U:1024x768p-60'
put sys/class/input/event3/device/name 'TRIMUI Player1'
put trimui/bin/MainUI 'Trimui Brick SECRET'
put mnt/vendor/bin/dmenu.bin 'RG35xxPlus SECRET\nRGSECRET'
put sys/devices/system/cpu/cpu0/cpufreq/scaling_governor userspace
put sys/devices/system/cpu/cpu0/cpufreq/scaling_available_frequencies "600000 2000000"
put sys/class/input/event0/device/name Gamepad
put sys/class/backlight/lcd/max_brightness 255
put sys/class/power_supply/battery/status Charging
put sys/class/power_supply/hid-00:11:22:33:44:55-battery/capacity SECRET
put sys/class/power_supply/battery/serial_number SECRET
put sys/class/led_anim/max_scale 50
put sys/class/axp/axp_reg SECRET
for node in input/event0 input/event3 uinput snd/controlC0 fb0 dri/renderD128 mali0; do put "dev/$node" SECRET; done

discover
for line in 'cpuinfo: SStar' 'running: audioserver' '/customer/app/MainUI: present' '/customer/app/axp_test: present' \
	'/customer/main: present' '/customer/main references runtime.sh' '/mnt/SDCARD/.tmp_update/runtime.sh: present' 'running: runtime.sh' 'running: batmon' \
	'/mnt/SDCARD/.tmp_update/updater: present' 'kernel: 5.4-fixture' 'model: Trimui Brick' 'compatible: trimui,tg5040 allwinner,sun50i' \
	'PID 1: init' 'parent: init' 'running: trimui_inputd' '/mnt/SDCARD: vfat rw noexec' '/mnt/mmc: exfat ro exec' \
	'firmware: 1.1.1' 'OpenWrt: 4.0.0' 'runtrimui.sh references System/starts' '/usr/trimui/bin/trimui_inputd: present' \
	'/sys/class/input/event3/device/name: TRIMUI Player1' '/sys/class/graphics/fb0/modes: U:1024x768p-60' /dev/uinput /dev/dri/renderD128 \
	'/usr/trimui/bin/runtrimui.sh: present' 'Trimui Brick' RG35xxPlus 'tar: yes' 'poweroff: yes' \
	'/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor: userspace' \
	'/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_frequencies: 600000 2000000' '/sys/class/input/event0/device/name: Gamepad' \
	/dev/input/event0 /dev/snd/controlC0 /dev/fb0 /dev/mali0 '/sys/class/backlight/lcd/max_brightness: 255' \
	'/sys/class/power_supply/battery/status: Charging' '/sys/class/led_anim/max_scale: 50' '/sys/class/axp/axp_reg: present'; do
	expect "$line"
done
echo 'Discovery fixtures passed'
