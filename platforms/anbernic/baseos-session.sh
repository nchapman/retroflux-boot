#!/bin/sh
# Runs inside the launcher's private mount namespace with a fresh RAM home.
set -eu
cd /mnt/sdcard/.retroflux/baseos-trial
ram=/tmp/retroflux-trial
[ "$HOME" = "$ram" ] && grep -q '^tmpfs /data tmpfs ' /proc/mounts || exit 1
[ -x ./retroflux-device-session ] && [ -x ./retroflux-handheld ] &&
	[ -f lib/libSDL2-2.0.so.0 ] && [ -f Cores/retroflux_pulse_libretro.so ] || exit 1
read -r mode <"$ram/request"
case $mode in
library | listen | probe | speaker) ;;
*) exit 1 ;;
esac

# Never open the firmware's default PCM: its hooks turn the speaker on at
# full digital gain. Accept only an idle, known codec without headphones.
idle() {
	grep -qx 'HEADPHONE=0' /sys/class/switch/extcon0/state &&
		grep -qx 'HDMI=0' /sys/class/switch/hdmi/state &&
		grep -qx 'closed' /proc/asound/card0/pcm0p/sub0/status &&
		grep -qx 'audiocodec' /proc/asound/card0/id
}
mixer() { amixer -c 0 "$@"; }
off() { mixer sget "$1" | grep -qF 'Mono: Playback [off]'; }
baseline() {
	off SPK && off LINEOUT && off 'OutputL Mixer DACL' && off 'OutputR Mixer DACR' &&
		mixer sget 'lineout volume' | grep -qF 'Mono: 31 [100%]'
}
# ALSA restores on normal close, not SIGKILL. Repair only the controls leased
# below, never raise gain until both routes are confirmed off.
restore() {
	baseline && return 0
	mixer -q sset SPK off && mixer -q sset LINEOUT off && off SPK && off LINEOUT &&
		mixer -q sset 'OutputL Mixer DACL' off && mixer -q sset 'OutputR Mixer DACR' off &&
		idle && mixer -q sset 'lineout volume' 31 && baseline
}
idle && baseline || exit 1
level=0
speaker=0
scale=0.0
right_source=1
# The only trial content is Pulse. Its channels are exact opposites; a
# mono sum cancels the test tone. Duplicate left without summing or boosting.
if [ "$mode" = listen ]; then right_source=0; fi
# Both speaker modes require an explicit request and use the same
# quarter-scale ceiling. Only the short probe has a fixed starting gain.
if [ "$mode" = speaker ] || [ "$mode" = listen ]; then
	speaker=1
	scale=0.25
fi
if [ "$mode" = speaker ]; then
	level=6
	mode=probe
fi
# Probes retain their fixed PCM gain. In the interactive modes the supervisor
# locks the same control across PCM opens, so never install a competing hook.
gain_hook=
if [ "$mode" = probe ]; then
	gain_hook="{ name \"lineout volume\" preserve true lock true value $level }"
fi
cat >"$ram/alsa.conf" <<EOF
ctl.hw { @args [ CARD ] @args.CARD { type string } type hw card \$CARD }
pcm.!default {
    type route
    slave {
        pcm {
            type hooks
            slave.pcm { type hw card 0 device 0 }
            hooks.0 {
                type ctl_elems
                hook_args [
                    $gain_hook
                    { name "LINEOUT Switch" preserve true lock true value 1 }
                    { name "OutputL Mixer DACL Switch" preserve true lock true value 1 }
                    { name "OutputR Mixer DACR Switch" preserve true lock true value 1 }
                    { name "SPK Switch" preserve true lock true value $speaker }
                ]
            }
        }
        channels 2
        format S32_LE
    }
    ttable.0.0 $scale
    ttable.$right_source.1 $scale
}
EOF

# Give even the interactive path a disposable library, never personal saves.
mkdir "$ram/card"
mkdir -p "$ram/card/ROMs/pulse"
# Pulse expects one binary starting column (0..15), not a text placeholder.
printf '\000' >"$ram/card/ROMs/pulse/Pulse.pulse"
export RETROFLUX_DEVICE=rg40xxv RETROFLUX_STORAGE="$ram/card"
# Prefer hardware Vulkan with GLES fallback. Avoid blocking play on Reveal redraws.
export RETROFLUX_RENDERER=vulkan RETROFLUX_GAME_TRANSITION=instant
export RETROFLUX_READY="$ram/ready" RETROFLUX_LAUNCH_LOG=1
[ ! -e "$ram/panel-lease" ] || exit 1
finish() {
	status=$?
	trap '' HUP INT TERM
	trap - EXIT
	restore || {
		echo 'Retroflux: mixer restoration failed' >&2
		status=1
	}
	# The worker arms recovery in RAM before its first panel write. Keep
	# cleanup outside the supervisor so its death cannot skip restoration.
	if [ -e "$ram/panel-lease" ] && ! ./retroflux-device-session restore-panel; then
		echo 'Retroflux: panel restoration failed' >&2
		status=1
	fi
	exit "$status"
}
# A foreground wait defers these traps until the supervisor has returned.
trap finish EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
if [ "$mode" = library ] || [ "$mode" = listen ]; then
	# Start both interactive modes at zero with the speaker still off.
	idle && baseline && mixer -q sset 'lineout volume' 0 &&
		mixer sget 'lineout volume' | grep -qF 'Mono: 0 [0%]' || exit 1
	export RETROFLUX_TRIAL_PANEL=1 RETROFLUX_TRIAL_VOLUME=1
fi
ALSA_CONFIG_PATH="$ram/alsa.conf" LD_LIBRARY_PATH="$PWD/lib" ./retroflux-device-session "$mode"
