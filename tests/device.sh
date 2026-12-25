# shellcheck shell=bash
# Sourced by run-boot.sh, which owns the fixture variables and reads entry/scenario.
# shellcheck disable=SC2154,SC2034
provider_refuses() {
	local expected=$1 rc=0
	shift
	boot "$@" >"$fixture/out" || rc=$?
	[[ $rc == "$expected" && ! -s $fixture/out && -s $fixture/record/stderr ]] || fail "expected exit $expected, got $rc: $*"
}

provider_value() {
	local expected=$1
	shift
	local actual
	actual=$(boot "$@") || fail "provider failed: $*"
	[[ $actual == "$expected" ]] || fail "$*: $actual != $expected"
}

brick_service() {
	printf 1.1.1 >"$fixture/etc/version"
	touch "$fixture/record/"{keymon,hardwareservice}
	cat >"$fixture/trimui/bin/shmvar" <<'EOF'
#!/bin/sh
[ "$#" = 1 ] || exit 1
if [ -f "/record/$1" ]; then cat "/record/$1"; exit; fi
case $1 in
	brightness) echo 0 ;;
	vol) echo 20 ;;
	ledswitch | wifiswitch) echo 1 ;;
	topledvalue | shoulderledvalue | f1f2ledvalue) echo 4 ;;
	*) exit 1 ;;
esac
EOF
	# Simulate stock consuming a complete request during the first wait.
	cat >"$bin/usleep" <<'EOF'
#!/bin/sh
[ -f /record/stalled ] && exit 0
for request in /tmp/system/*; do
	case ${request##*/} in
		set_brightness) key=brightness ;;
		set_volume) key=vol ;;
		enable_led) key=ledswitch ;;
		set_top_led_scale) key=topledvalue ;;
		set_shoulder_led_scale) key=shoulderledvalue ;;
		set_f1f2_led_scale) key=f1f2ledvalue ;;
		wifi_turn_on) echo 1 >/record/wifiswitch; rm "$request"; continue ;;
		wifi_turn_off) echo 0 >/record/wifiswitch; rm "$request"; continue ;;
		*) exit 1 ;;
	esac
	cat "$request" >"/record/$key"
	rm "$request"
done
EOF
	cat >"$bin/wpa_cli" <<'EOF'
#!/bin/sh
[ "$*" = '-p /etc/wifi/sockets -i wlan0 status' ] || exit 1
echo ssid=private
if [ -e /record/offline ]; then echo wpa_state=DISCONNECTED; else echo wpa_state=COMPLETED; fi
EOF
	chmod +x "$fixture/trimui/bin/shmvar" "$bin/usleep" "$bin/wpa_cli"
}

anbernic_service() {
	mkdir -p "$fixture/mnt/vendor/oem"
	printf RG40xxV >"$fixture/mnt/vendor/oem/board.ini"
	echo enabled >"$fixture/record/radio"
	cat >"$bin/nmcli" <<'EOF'
#!/bin/sh
[ "$LC_ALL" = C ] || exit 1
case $* in
	'-w 3 -t networking') if [ -e /record/disabled ]; then echo disabled; else echo enabled; fi ;;
	'-w 3 -t radio wifi') cat /record/radio ;;
	'-w 3 -t -f TYPE,STATE device status')
		echo wifi:disconnected
		[ -e /record/offline ] || echo wifi:connected
		;;
	'-w 3 radio wifi off')
		echo requested >>/record/calls
		[ -f /record/ignored ] || echo disabled >/record/radio
		;;
	'-w 3 radio wifi on') echo enabled >/record/radio ;;
	*) exit 1 ;;
esac
EOF
	chmod +x "$bin/nmcli"
}

device_tests() {
	fresh 'device provider'
	entry=/retroflux-device
	local battery=$fixture/sys/class/power_supply/axp2202-battery
	mkdir -p "$battery" "$fixture/tmp/system" "$fixture/etc"
	echo 83 >"$battery/capacity"
	echo Discharging >"$battery/status"
	if [[ $device == brick ]]; then brick_service; else anbernic_service; fi
	boot describe >"$fixture/out" || fail describe
	python3 - "$fixture/out" "$device" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    data = json.load(f)
assert data['version'] == 1
assert data['capabilities'] == {'battery.status': True, 'wifi.status': True}
controls = {s['id']: s for g in data['groups'] for s in g['settings']}
assert controls['wifi.enabled']['value'] is True and controls['wifi.enabled']['type'] == 'toggle'
if sys.argv[2] == 'brick':
    assert controls['brightness']['value'] == 0 and controls['brightness']['max'] == 10
    assert controls['volume']['value'] == controls['volume']['max'] == 20
    assert controls['lighting.top']['type'] == 'range'
else:
    assert list(controls) == ['wifi.enabled']
PY
	provider_value '{"percent":83,"status":"Discharging"}' battery status
	provider_value '{"connected":true}' wifi status
	touch "$fixture/record/offline"
	provider_value '{"connected":false}' wifi status
	provider_refuses 2 set wifi.enabled 1
	provider_refuses 2 set wifi.enabled false extra
	provider_refuses 1 set ../volume 5
	provider_value '{"id":"wifi.enabled","value":false}' set wifi.enabled false
	provider_value '{"id":"wifi.enabled","value":false}' get wifi.enabled
	touch "$fixture/record/stalled"
	provider_value '{"id":"wifi.enabled","value":false}' set wifi.enabled false
	absent requested
	rm "$fixture/record/stalled"
	provider_value '{"id":"wifi.enabled","value":true}' set wifi.enabled true
	echo 101 >"$battery/capacity"
	provider_refuses 1 battery status
	echo 83 >"$battery/capacity"
	if [[ $device == brick ]]; then
		local id
		for id in brightness volume lighting.top lighting.shoulders lighting.fn; do
			provider_value "{\"id\":\"$id\",\"value\":10}" set "$id" 10
		done
		provider_value '{"id":"lighting.enabled","value":false}' set lighting.enabled false
		provider_refuses 2 set brightness 11
		provider_refuses 2 set volume 01
		provider_refuses 2 set volume '1; echo 2'
		echo '2,"invalid":true' >"$fixture/record/vol"
		provider_refuses 1 get volume
		provider_refuses 2 set volume 21
		boot describe | python3 -c 'import json,sys; assert [s["id"] for s in json.load(sys.stdin)["groups"][0]["settings"]] == ["brightness"]'
		echo 7 >"$fixture/tmp/system/set_brightness"
		provider_refuses 1 set brightness 5
		[[ $(<"$fixture/tmp/system/set_brightness") == 7 ]] || fail 'overwrote queued change'
		touch "$fixture/record/stalled"
		provider_refuses 1 set lighting.fn 3
		rm "$fixture/record/keymon"
		provider_refuses 1 get brightness
		touch "$fixture/record/keymon"
		mv "$fixture/tmp/system" "$fixture/tmp/real"
		ln -s real "$fixture/tmp/system"
		provider_refuses 1 get brightness
		rm "$fixture/tmp/system"
		provider_refuses 1 get brightness
		mv "$fixture/tmp/real" "$fixture/tmp/system"
		chmod -x "$fixture/trimui/bin/shmvar"
		provider_refuses 1 get brightness
		chmod +x "$fixture/trimui/bin/shmvar"
		rm "$fixture/record/hardwareservice" "$bin/wpa_cli"
	else
		touch "$fixture/record/ignored"
		provider_refuses 1 set wifi.enabled false
		called requested
		touch "$fixture/record/disabled"
		provider_refuses 1 get wifi.enabled
		rm "$fixture/record/disabled"
		rm "$bin/nmcli"
	fi
	scenario='missing services'
	provider_refuses 1 set wifi.enabled false
	provider_refuses 2 set wifi.enabled invalid
	provider_value '{"version":1,"capabilities":{"battery.status":true,"wifi.status":false},"groups":[]}' describe
	if [[ $device == brick ]]; then echo other >"$vendor"; else echo RG35xxPlus >"$fixture/mnt/vendor/oem/board.ini"; fi
	provider_refuses 1 describe
}
