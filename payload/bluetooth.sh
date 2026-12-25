#!/bin/sh
# Optional, attended Apps session only. Run from the isolated trial directory.
# shui owns a single prompt at a time; the frontend owns the screen afterwards.
set -u

bt() (
	unset LD_LIBRARY_PATH
	exec ./retroflux-bt "$@"
)

prompt() {
	./shui --fullscreen list --title "$1" --cancel Back
}

progress() {
	title=$1
	shift
	./shui --fullscreen progress "$title" --subtext 'Bluetooth' -- "$@" >/dev/null
}

notice() {
	./shui --fullscreen message "$1" --timeout 2 || :
}

stop_audio() {
	if [ -n "$audio_pid" ]; then
		kill "$audio_pid" 2>/dev/null || :
		wait "$audio_pid" 2>/dev/null || :
		audio_pid=
	fi
}

start_audio() {
	# Reuse an existing endpoint. Otherwise register A2DP before connecting,
	# without installing a service or affecting other apps' ALSA defaults.
	if ! pidof bluealsa >/dev/null && command -v bluealsa >/dev/null; then
		(
			unset LD_LIBRARY_PATH
			exec bluealsa -p a2dp-source --initial-volume=20
		) </dev/null >/dev/null &
		audio_pid=$!
		bt wait-audio || echo "BlueALSA not ready" >&2
	fi
}

remember() {
	kind=$(bt kind "$1") || return 1
	case $kind in audio | input) ;; *) return 1 ;; esac
	tmp=$(mktemp .bluetooth.XXXXXX) || return 1
	if ! printf '%s\n' "$1" >"$tmp" || ! mv -f "$tmp" ".bluetooth-$kind"; then
		rm -f "$tmp"
		return 1
	fi
}

resume() {
	start_audio
	for file in .bluetooth-audio .bluetooth-input; do
		[ -f "$file" ] || continue
		read -r address <"$file" || continue
		# Never pair or grant trust on launch, even with a stale preference.
		progress Reconnecting ./retroflux-bt resume "$address" || :
	done
}

device_menu() {
	address=${1#?}
	case $1 in
	n*) choices='pair=Pair and connect' ;;
	p*) choices='connect=Connect' ;;
	c*)
		choices='disconnect=Disconnect'
		if [ "$(bt kind "$address")" = audio ]; then choices="$choices
output=Use for game audio"; fi
		;;
	*) return ;;
	esac
	case $1 in [pc]*) choices="$choices
forget=Forget device" ;; esac
	op=$(printf '%s\n' "$choices" | prompt "$address") || return
	case $op in
	output)
		remember "$address" || notice 'Cannot save audio output'; return
		;;
	forget) ./shui --fullscreen message 'Forget this device?' --subtext "$address" --confirm Forget --cancel Back || return ;;
	pair | connect | disconnect) ;;
	*) return ;;
	esac
	if ! progress "Bluetooth: $op" ./retroflux-device bluetooth "$op" "$address"; then
		notice 'Bluetooth request failed'
		return
	fi
	case $op in
	pair | connect) remember "$address" || notice 'Cannot save reconnect preference' ;;
	disconnect | forget)
		for file in .bluetooth-audio .bluetooth-input; do
			if [ -f "$file" ] && [ "$(cat "$file")" = "$address" ]; then rm -f "$file"; fi
		done
		;;
	esac
}

menu() {
	initialized=false
	while state=$(./retroflux-device get bluetooth.enabled); do
		case $state in
		*'"value":true}')
			if [ "$initialized" = false ]; then
				resume
				initialized=true
			fi
			choices='play=Start Retroflux
scan=Scan for devices
off=Turn Bluetooth off'
			devices=$(bt menu) || return
			if [ -n "$devices" ]; then choices="$choices
$devices"; fi
			;;
		*) choices='play=Start Retroflux
on=Turn Bluetooth on' ;;
		esac
		choice=$(printf '%s\n' "$choices" | prompt Bluetooth) || return
		case $choice in
		play) return ;;
		scan) progress Scanning ./retroflux-device bluetooth scan || notice 'Scan failed' ;;
		on) progress 'Turning on' ./retroflux-device set bluetooth.enabled true || notice 'Cannot turn on Bluetooth' ;;
		off)
			if progress 'Turning off' ./retroflux-device set bluetooth.enabled false; then
				stop_audio
				initialized=false
			else notice 'Cannot turn off Bluetooth'; fi
			;;
		*) device_menu "$choice" ;;
		esac
	done
}

audio_pid=
trap stop_audio EXIT
trap 'exit 143' TERM HUP INT
menu
if [ -r bluealsa.conf ] && [ -f .bluetooth-audio ] && read -r address <.bluetooth-audio &&
	bt route "$address" 2>/dev/null; then
	export RETROFLUX_BT_ADDRESS="$address" ALSA_CONFIG_PATH="$PWD/bluealsa.conf"
fi
./retroflux-handheld --device
