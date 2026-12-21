#!/bin/sh
# Run manually on stock firmware: sh discover.sh
# Only report selected attributes. Never open device nodes or AXP registers.
export LC_ALL=C

available() { [ -n "$(command -v "$1")" ]; }

field() {
	[ -r "$1" ] || return 0
	IFS= read -r value <"$1" || [ -n "$value" ] || return 0
	printf '%s: %.256s\n' "${2:-$1}" "$value"
}

presence() {
	if [ -e "$1" ]; then
		printf '%s: present\n' "$1"
	else
		printf '%s: missing\n' "$1"
	fi
}

printf '[system]\n'
field /proc/sys/kernel/osrelease kernel
field /etc/openwrt_version OpenWrt
field /etc/version firmware
dt=/proc/device-tree
[ -d "$dt" ] || dt=/sys/firmware/devicetree/base
for key in model compatible; do
	if [ -r "$dt/$key" ] && available tr; then
		value=$(tr '\000' ' ' <"$dt/$key")
		printf '%s: %.256s\n' "$key" "${value% }"
	fi
done
field /proc/1/comm 'PID 1'
field "/proc/$PPID/comm" parent
for comm in /proc/[0-9]*/comm; do
	[ -r "$comm" ] || continue
	IFS= read -r name <"$comm" || continue
	case $name in
	MainUI | dmenu.bin | trimui_inputd | hardwareservice | MtpDaemon | wpa_supplicant | udhcpc | runtime.sh | keymon | batmon | audioserver | bluetoothd | pulseaudio)
		printf 'running: %s\n' "$name"
		;;
	esac
done

printf '\n[storage and handoff]\n'
if [ -r /proc/mounts ]; then
	while read -r _ path fs opts _; do
		case $path in /mnt | /mnt/*) ;; *) continue ;; esac
		case ,$opts, in *,ro,*) mode=ro ;; *) mode=rw ;; esac
		case ,$opts, in *,noexec,*) execflag=noexec ;; *) execflag="exec" ;; esac
		printf '%s: %s %s %s\n' "$path" "$fs" "$mode" "$execflag"
	done </proc/mounts
fi
if [ -d /usr/trimui/bin ]; then
	if [ -w /usr/trimui/bin ]; then
		printf '/usr/trimui/bin: writable\n'
	else
		printf '/usr/trimui/bin: not writable\n'
	fi
fi
if [ -r /usr/trimui/bin/runtrimui.sh ] && available grep &&
	grep -qF '/mnt/SDCARD/System/starts' /usr/trimui/bin/runtrimui.sh; then
	printf 'runtrimui.sh references System/starts\n'
fi
if [ -r /customer/main ] && available grep && grep -qF '/runtime.sh' /customer/main; then
	printf '/customer/main references runtime.sh\n'
fi
for file in /usr/trimui/bin/runtrimui.sh /usr/trimui/bin/trimui_inputd \
	/mnt/SDCARD/System/starts/retroflux.sh /mnt/SDCARD/trimui/app/MainUI /mnt/mmc/dmenu.bin \
	/mnt/SDCARD/miyoo/app/MainUI /mnt/SDCARD/miyoo354/app/MainUI /mnt/SDCARD/.tmp_update/updater \
	/mnt/SDCARD/.tmp_update/runtime.sh /customer/main \
	/customer/app/MainUI /customer/app/axp_test /customer/app/audioserver /customer/lib/libpadsp.so; do
	presence "$file"
done
for ui in /usr/trimui/bin/MainUI /mnt/vendor/bin/dmenu.bin; do
	presence "$ui"
	# Report model tokens only, never arbitrary surrounding binary strings.
	if [ -f "$ui" ] && [ -r "$ui" ] && available strings && available grep && available head; then
		strings "$ui" | grep -Eio '^(Trimui (Brick|Smart Pro)|RG(28|34|35|40|cube)xx( ?Plus|H|SP|V|\+)?)' | head -n 5
	fi
done

printf '\n[commands]\n'
for cmd in busybox sh cat cmp cp mv chmod mkdir mktemp rm mountpoint mount \
	date sleep pidof grep head tr tar gzip strings sync poweroff tinymix trimui_inputd hardwareservice; do
	if available "$cmd"; then
		printf '%s: yes\n' "$cmd"
	else
		printf '%s: no\n' "$cmd"
	fi
done

printf '\n[cpu]\n'
# Report the LessUI Mini dispatch token, not the CPU serial or other fields.
if [ -r /proc/cpuinfo ] && available grep && grep -q 'SStar' /proc/cpuinfo; then
	printf 'cpuinfo: SStar\n'
fi
base=/sys/devices/system/cpu
for cpu in "$base"/cpufreq/policy* "$base"/cpu0/cpufreq; do
	[ "$cpu" = "$base/cpu0/cpufreq" ] && [ -d "$base/cpufreq/policy0" ] && continue
	[ -d "$cpu" ] || continue
	for attr in scaling_governor scaling_available_governors scaling_cur_freq scaling_min_freq scaling_max_freq scaling_available_frequencies; do
		field "$cpu/$attr"
	done
done

printf '\n[input, audio and display]\n'
for node in /dev/uinput /dev/input/event* /dev/input/js* /dev/snd/* /dev/fb* /dev/dri/* /dev/mali* /dev/disp; do
	[ -e "$node" ] && printf '%s\n' "$node"
done
for attr in /sys/class/input/event*/device/name /sys/class/sound/card*/id /sys/class/graphics/fb*/name /sys/class/graphics/fb*/virtual_size \
	/sys/class/graphics/fb*/modes /sys/class/graphics/fb*/bits_per_pixel /sys/class/drm/card*-*/status /sys/class/backlight/*/brightness /sys/class/backlight/*/max_brightness; do
	field "$attr"
done

printf '\n[power and LEDs]\n'
for attr in /sys/class/power_supply/*/type /sys/class/power_supply/*/status /sys/class/power_supply/*/capacity /sys/class/power_supply/*/online \
	/sys/class/leds/*/brightness /sys/class/led_anim/max_scale*; do
	# Peripheral power supplies and LEDs can include Bluetooth addresses.
	case $attr in *??:??:??:??:??:??*) continue ;; esac
	field "$attr"
done
presence /sys/class/power_supply/axp2202-battery/work_led
presence /sys/class/axp/axp_reg
