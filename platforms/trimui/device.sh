# shellcheck shell=sh
# Stock Brick 1.1.1. Never initialize shared state or start a missing service.
identify() {
	[ "$(cat /etc/version)" = 1.1.1 ] &&
		strings /usr/trimui/bin/MainUI | grep -qx 'Trimui Brick'
}

settings() {
	ready=false
	if pidof keymon >/dev/null && pidof hardwareservice >/dev/null &&
		[ -d /tmp/system ] && [ ! -L /tmp/system ] && [ -w /tmp/system ] &&
		[ -x /usr/trimui/bin/shmvar ]; then
		ready=true
	fi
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
}

read_setting() {
	[ "$ready" = true ] || return 1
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
	if [ "$3" = wifi ]; then
		if [ "$1" = true ]; then request=/tmp/system/wifi_turn_on; else request=/tmp/system/wifi_turn_off; fi
	fi
	# The service polls for file existence, reads decimal text and unlinks
	# the request. Publish complete data without replacing another writer.
	tmp=$(mktemp /tmp/system/.retroflux.XXXXXX) || return 1
	trap 'rm -f "$tmp"' EXIT
	printf '%s\n' "$data" >"$tmp" && ln -T "$tmp" "$request" || return 1
	attempt=0
	while [ -e "$request" ]; do
		[ "$attempt" -lt 30 ] || return 1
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
