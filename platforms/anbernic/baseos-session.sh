#!/bin/sh
# Runs inside the launcher's private mount namespace with a fresh RAM home.
set -eu
# Inherit the launcher's pinned trial directory rather than looking up TF2 again.
[ "$(pwd -P)" = /mnt/sdcard/.retroflux/baseos-trial ] || exit 1
tf2() {
	[ "$(grep -c ' /mnt/sdcard ' /proc/mounts)" = 1 ] &&
		grep -q '^/dev/mmcblk1p1 /mnt/sdcard vfat rw,' /proc/mounts &&
		[ ! -e /run/baseos-shutting-down ] && [ ! -s /run/usb-storage-device ]
}
tf2 || exit 1
ram=/tmp/retroflux-trial
[ "$HOME" = "$ram" ] && grep -q '^tmpfs /data tmpfs ' /proc/mounts || exit 1
[ -x ./retroflux-device-session ] && [ -x ./retroflux-handheld ] &&
	[ -f lib/libSDL2-2.0.so.0 ] && [ -f Cores/retroflux_pulse_libretro.so ] || exit 1
read -r mode <"$ram/request"
case $mode in
library | listen | probe | speaker) ;;
*) exit 1 ;;
esac

# Only attended sessions may combine Power and the speaker.
interactive=0
if [ -e "$ram/power" ]; then
	read -r RETROFLUX_TRIAL_POWER <"$ram/power" || exit 1
	case "$mode:$RETROFLUX_TRIAL_POWER" in
	library:suspend | listen:suspend)
		# Never promote a truncated, padded or multi-line request to real sleep.
		printf 'suspend\n' | cmp - "$ram/power" || exit 1
		interactive=1
		;;
	library:live | listen:live) interactive=1 ;;
	library:*) ;;
	*) exit 1 ;;
	esac
	export RETROFLUX_TRIAL_POWER
fi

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
preference=../rg40xxv-speaker-v1
case $mode in
listen)
	speaker=1
	scale=1.0
	# Empty means unchanged. The supervisor removes it on staging failure.
	: >"$ram/speaker.changed"
	if [ "$interactive" = 1 ]; then
		# Start at step 6/30, never inherit a possibly loud setting.
		printf '\006\371' >"$ram/speaker.saved"
	elif [ -f "$preference" ]; then
		# Bound even a damaged preference. The supervisor validates the record.
		dd if="$preference" of="$ram/speaker.saved" bs=1 count=3 2>/dev/null
	fi
	;;
speaker)
	# The short fixed-gain probe isn't an interactive volume setting.
	speaker=1
	scale=0.25
	level=6
	mode=probe
	;;
esac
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
    ttable.1.1 $scale
}
EOF

# Give even the interactive path a disposable library, never personal saves.
mkdir "$ram/card"
mkdir -p "$ram/card/ROMs/pulse"
# Pulse expects one binary starting column (0..15), not a text placeholder.
printf '\000' >"$ram/card/ROMs/pulse/Pulse.pulse"
# Only the disposable Pulse library needs this exception to stereo. Pulse
# deliberately generates opposing channels that disappear on the V speaker.
if [ "$mode" = listen ]; then
	echo 'pcm.default.!ttable { 0.0 1.0 0.1 1.0 }' >>"$ram/alsa.conf"
fi
export RETROFLUX_DEVICE=rg40xxv RETROFLUX_STORAGE="$ram/card"
# Prefer hardware Vulkan with GLES fallback. Avoid blocking play on Reveal redraws.
export RETROFLUX_RENDERER=vulkan RETROFLUX_GAME_TRANSITION=instant
export RETROFLUX_READY="$ram/ready" RETROFLUX_LAUNCH_LOG=1
[ ! -e "$ram/panel-lease" ] || exit 1
save_volume() {
	if [ ! -f "$ram/speaker.changed" ]; then
		# Staging failed. Don't restore an older, possibly louder level.
		tf2 && rm -f "$preference"
		return 1
	fi
	[ -s "$ram/speaker.changed" ] || return 0
	# Only the supervisor publishes changed levels, after gain readback.
	# Rename on TF2, not across filesystems, and never replace a directory.
	tf2 && [ ! -d "$preference" ] && [ ! -d "$preference.new" ] &&
		cp "$ram/speaker.changed" "$preference.new" &&
		mv -f "$preference.new" "$preference"
}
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
	if [ "$mode" = listen ] && [ "$interactive" = 0 ] && ! save_volume; then
		echo 'Retroflux: speaker preference not saved' >&2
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
	# The supervisor may restore a saved step only after it locks zero.
	idle && baseline && mixer -q sset 'lineout volume' 0 &&
		mixer sget 'lineout volume' | grep -qF 'Mono: 0 [0%]' || exit 1
	export RETROFLUX_TRIAL_PANEL=1 RETROFLUX_TRIAL_VOLUME=1
fi
ALSA_CONFIG_PATH="$ram/alsa.conf" LD_LIBRARY_PATH="$PWD/lib" ./retroflux-device-session "$mode"
