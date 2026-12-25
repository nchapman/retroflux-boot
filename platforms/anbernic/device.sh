# shellcheck shell=sh
# RG40XX V Apps. Change only NetworkManager's Wi-Fi radio, not global networking.
identify() {
	[ "$(cat /mnt/vendor/oem/board.ini)" = RG40xxV ]
}

settings() {
	group network Network
	setting wifi.enabled 'Wi-Fi' toggle - wifi
	setting bluetooth.enabled Bluetooth toggle - bluetooth
}

bt_power() {
	[ -x "$bt" ] && "$bt" powered
}

read_setting() {
	if [ "$1" = bluetooth ]; then
		bt_power; return
	fi
	[ "$(nmcli -w 3 -t networking)" = enabled ] || return 1
	radio=$(nmcli -w 3 -t radio wifi) || return 1
	case $radio in
	enabled) echo true ;;
	disabled) echo false ;;
	*) return 1 ;;
	esac
}

write_setting() {
	if [ "$2" = bluetooth ]; then
		"$bt" power "$1"; return
	fi
	case $1 in
	true) nmcli -w 3 radio wifi on ;;
	false) nmcli -w 3 radio wifi off ;;
	esac
}

wifi_status() {
	devices=$(nmcli -w 3 -t -f TYPE,STATE device status) || return 1
	printf '%s\n' "$devices" | grep -q '^wifi:' || return 1
	connected=false
	if printf '%s\n' "$devices" | grep -qx 'wifi:connected'; then connected=true; fi
	printf '{"connected":%s}\n' "$connected"
}
