# shellcheck shell=sh
# One request per process. The model fragment supplies the registry and
# native operations. Only static labels and validated scalars enter JSON.
set -u
unset LD_LIBRARY_PATH
export LC_ALL=C PATH=/usr/bin:/usr/sbin:/bin:/sbin
bt=${0%/*}/retroflux-bt

fail() {
	echo "retroflux-device: $1" >&2
	exit 1
}

usage() {
	echo 'usage: retroflux-device describe | get ID | set ID VALUE | wifi status | battery status | bluetooth status|scan|pair|connect|disconnect|forget [ADDRESS]' >&2
	exit 2
}

battery_status() {
	battery=/sys/class/power_supply/axp2202-battery
	capacity=$(cat "$battery/capacity") || return 1
	case $capacity in 0 | [1-9] | [1-9][0-9] | 100) ;; *) return 1 ;; esac
	state=$(cat "$battery/status") || return 1
	case $state in
	Charging | Discharging | Full | 'Not charging' | Unknown) ;;
	*) return 1 ;;
	esac
	printf '{"percent":%s,"status":"%s"}\n' "$capacity" "$state"
}

# Delay the group header until its first available setting.
group() {
	header=$(printf '{"id":"%s","label":"%s","settings":[' "$1" "$2")
}

valid_value() {
	case $1:$2 in
	toggle:true | toggle:false) return 0 ;;
	range:0 | range:[1-9] | range:[1-9][0-9]) [ "$2" -le "$3" ] ;;
	*) return 1 ;;
	esac
}

# ID, label, type, maximum (ignored for toggles), then private backend arguments.
setting() {
	id=$1 label=$2 kind=$3 max=$4
	shift 4
	[ "$action" = describe ] || [ "$id" = "$requested" ] || return 0
	if [ "$action" = set ]; then
		valid_value "$kind" "$desired" "$max" || usage
	fi
	if ! value=$(read_setting "$@") || ! valid_value "$kind" "$value" "$max"; then
		return 0
	fi
	if [ "$action" = set ] && [ "$desired" != "$value" ]; then
		write_setting "$desired" "$@" >&2 || fail "request failed for $id"
		value=$(read_setting "$@") || fail "cannot confirm $id"
		[ "$value" = "$desired" ] || fail "unconfirmed change to $id"
	fi
	if [ "$action" != describe ]; then
		printf '{"id":"%s","value":%s}\n' "$id" "$value"
		exit 0
	fi
	if [ -n "$header" ]; then
		if [ -n "$end_group" ]; then printf '%s,' "$end_group"; fi
		printf '%s' "$header"
		header=''
		end_group=']}'
	else
		printf ','
	fi
	printf '{"id":"%s","label":"%s","type":"%s","value":%s' "$id" "$label" "$kind" "$value"
	if [ "$kind" = range ]; then printf ',"min":0,"max":%s,"step":1' "$max"; fi
	printf '}'
}

bluetooth() {
	[ -x "$bt" ] || fail 'Bluetooth helper unavailable'
	enabled=$(bt_power) || fail 'Bluetooth unavailable'
	if [ "$enabled" = false ] && [ "$1" = status ]; then
		echo '{"enabled":false,"devices":[]}'
		return
	fi
	[ "$enabled" = true ] || fail 'Bluetooth off'
	exec "$bt" "$@"
}

action=${1-} requested=${2-} desired=${3-}
case $action:$# in
describe:1 | get:2 | set:3) ;;
bluetooth:2) case $requested in status | scan) ;; *) usage ;; esac ;;
bluetooth:3) case $requested in pair | connect | disconnect | forget) ;; *) usage ;; esac ;;
battery:2 | wifi:2) [ "$requested" = status ] || usage ;;
*) usage ;;
esac
identify || fail 'unsupported device'
case $action in
bluetooth)
	shift
	bluetooth "$@"
	;;
battery) battery_status || fail 'battery unavailable' ;;
wifi) wifi_status || fail 'Wi-Fi status unavailable' ;;
describe)
	battery_ok=false wifi_ok=false
	battery_status >/dev/null 2>&1 && battery_ok=true
	wifi_status >/dev/null 2>&1 && wifi_ok=true
	bt_ok=false
	if [ -x "$bt" ] && bt_power >/dev/null 2>&1; then bt_ok=true; fi
	printf '{"version":1,"capabilities":{"battery.status":%s,"wifi.status":%s,"bluetooth.status":%s},"groups":[' "$battery_ok" "$wifi_ok" "$bt_ok"
	end_group=
	settings
	printf '%s]}\n' "$end_group"
	;;
get | set)
	settings
	fail 'unknown or unavailable setting'
	;;
esac
