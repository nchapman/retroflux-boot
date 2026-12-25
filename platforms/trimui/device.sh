# shellcheck shell=sh
# Stock Brick 1.1.1. Never initialize shared state or start a missing service.
identify() {
	[ "$(cat /etc/version)" = 1.1.1 ] &&
		strings /usr/trimui/bin/MainUI | grep -qx 'Trimui Brick'
}

service_ready() {
	pidof keymon >/dev/null && pidof hardwareservice >/dev/null &&
		[ -d /tmp/system ] && [ ! -L /tmp/system ] && [ -w /tmp/system ] &&
		[ -x /usr/trimui/bin/shmvar ]
}

bt_power() {
	service_ready && [ -x "$bt" ] || return 1
	# With the radio off the firmware detaches hci0 and stops BlueZ.
	radio=/sys/class/rfkill/rfkill0
	[ "$(cat "$radio/type")" = bluetooth ] || return 1
	case $(cat "$radio/state") in
	0) echo false ;;
	1) "$bt" powered ;;
	*) return 1 ;;
	esac
}

settings() {
	ready=false
	if service_ready; then ready=true; fi
	group display 'Display and sound'
	setting brightness Brightness range 10 brightness set_brightness
	setting volume Volume range 20 vol set_volume
	group lighting Lighting
	setting lighting.enabled 'LED lighting' toggle - ledswitch enable_led
	setting lighting.top 'Top brightness' range 10 topledvalue set_top_led_scale
	setting lighting.shoulders 'Shoulder brightness' range 10 shoulderledvalue set_shoulder_led_scale
	setting lighting.fn 'Fn brightness' range 10 f1f2ledvalue set_f1f2_led_scale
	group network Network
	setting wifi.enabled 'Wi-Fi' toggle - wifiswitch wifi
	setting bluetooth.enabled Bluetooth toggle - bluetooth bluetooth
}

read_setting() {
	[ "$ready" = true ] || return 1
	if [ "$1" = bluetooth ]; then
		bt_power; return
	fi
	raw=$(/usr/trimui/bin/shmvar "$1") || return 1
	case $1 in
	ledswitch | wifiswitch)
		case $raw in 1) echo true ;; 0) echo false ;; *) return 1 ;; esac
		;;
	*) printf '%s\n' "$raw" ;;
	esac
}

write_setting() {
	request=/tmp/system/$3
	case $1 in true) data=1 ;; false) data=0 ;; *) data=$1 ;; esac
	limit=30
	if [ "$3" = bluetooth ]; then limit=150; fi
	if [ "$3" = wifi ] || [ "$3" = bluetooth ]; then
		if [ "$1" = true ]; then request=${request}_turn_on; else request=${request}_turn_off; fi
	fi
	# The service polls for file existence, reads decimal text and unlinks
	# the request. Publish complete data without replacing another writer.
	tmp=$(mktemp /tmp/system/.retroflux.XXXXXX) || return 1
	trap 'rm -f "$tmp"' EXIT
	printf '%s\n' "$data" >"$tmp" && ln -T "$tmp" "$request" || return 1
	attempt=0
	while [ -e "$request" ] || { [ "$3" = bluetooth ] && [ "$(bt_power 2>/dev/null)" != "$1" ]; }; do
		[ "$attempt" -lt "$limit" ] || return 1
		usleep 100000 || return 1
		attempt=$((attempt + 1))
	done
}

wifi_status() {
	# Don't pass SSIDs or other network details through the protocol.
	state=$(wpa_cli -p /etc/wifi/sockets -i wlan0 status | grep '^wpa_state=') || return 1
	case $state in
	wpa_state=COMPLETED) connected=true ;;
	wpa_state=*) connected=false ;;
	esac
	printf '{"connected":%s}\n' "$connected"
}
