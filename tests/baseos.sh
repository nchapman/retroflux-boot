#!/bin/bash
# Sourced by run-boot.sh, which supplies sd, card and fixture; boot runs in Bubblewrap.
# shellcheck disable=SC2154
baseos_fixture() {
	fresh "BaseOS $1"
	entry=$sd/System/launch_frontend.sh
	trial=$card/.retroflux/baseos-trial
	ram=$fixture/tmp/retroflux-trial
	mkdir -p "$card/System" "$trial"/{lib,Cores} "$ram" "$fixture"/{bin,sbin,etc,run} \
		"$fixture/sys/class/graphics/fb0" "$fixture/sys/class/switch/"{extcon0,hdmi} \
		"$fixture/proc/asound/card0/pcm0p/sub0"
	cp platforms/anbernic/baseos-trial.sh "$fixture$entry"
	cp platforms/anbernic/baseos-session.sh "$trial/session.sh"
	cp platforms/anbernic/rg40xxv.json "$trial/profile.json"
	touch "$trial"/{lib/libSDL2-2.0.so.0,Cores/retroflux_pulse_libretro.so,retroflux-handheld}
	chmod +x "$trial/retroflux-handheld"
	printf '%s\n' BASEOS=1 BASEOS_VERSION=1.7.2 BASEOS_TARGET=rg40xxv BASEOS_PANEL_ROTATION_CCW=0 >"$fixture/etc/baseos-release"
	echo 640,960 >"$fixture/sys/class/graphics/fb0/virtual_size"
	echo HEADPHONE=0 >"$fixture/sys/class/switch/extcon0/state"
	echo HDMI=0 >"$fixture/sys/class/switch/hdmi/state"
	echo closed >"$fixture/proc/asound/card0/pcm0p/sub0/status"
	echo audiocodec >"$fixture/proc/asound/card0/id"
	printf '%s\n' '/dev/mmcblk1p1 /mnt/sdcard vfat rw,noatime 0 0' 'tmpfs /tmp tmpfs rw 0 0' \
		'tmpfs /data tmpfs rw 0 0' >"$fixture/proc/mounts"
	echo probe >"$ram/request"
	cat >"$fixture/bin/unshare" <<'EOF'
#!/bin/sh
[ "$1 $2 $3" = '-m --propagation private' ] || exit 1
shift 3
echo private >>/record/calls
exec "$@"
EOF
	cat >"$fixture/bin/mount" <<'EOF'
#!/bin/sh
echo "private mount $*" >>/record/calls
[ ! -f /record/fail-private ]
EOF
	cat >"$fixture/bin/amixer" <<'EOF'
#!/bin/sh
[ "$1 $2" = '-c 0' ] || exit 1
case $3 in
sget)
    if [ "$4" = 'lineout volume' ] && [ -e /record/lowered ]; then echo 'Mono: 0 [0%]'
    elif [ "$4" = 'lineout volume' ]; then echo 'Mono: 31 [100%]'
    elif [ "$4" = SPK ] && [ -e /record/speaker-on ]; then echo 'Mono: Playback [on]'
    else echo 'Mono: Playback [off]'; fi;;
-q)
    echo "mixer $*" >>/record/calls
    if [ "$5 $6" = 'lineout volume 0' ]; then
        [ -f /record/refuse-zero ] || : >/record/lowered
        exit 0
    fi
    [ ! -e /record/fail-mixer ] || exit 1
    if [ "$5 $6" = 'lineout volume 31' ]; then rm -f /record/lowered; fi
    if [ "$5 $6" = 'SPK off' ]; then rm -f /record/speaker-on; fi;;
*) exit 1;;
esac
EOF
	cat >"$trial/retroflux-device-session" <<'EOF'
#!/bin/sh
set -eu
if [ "$1" = restore-panel ]; then
    echo restore-panel >>/record/calls
    [ ! -f /record/fail-panel ] || exit 1
    rm "$HOME/panel-lease"
    exit 0
fi
[ "$RETROFLUX_PROFILE" = "$(cat profile.json)" ] || exit 1
if [ -e "$HOME/storage" ]; then
    [ "$RETROFLUX_STORAGE" = /mnt/sdcard ]
    [ ! -e "$HOME/card" ]
    grep -qx progress "$RETROFLUX_STORAGE/Saves/Retroflux/keep"
else
    [ "$RETROFLUX_STORAGE" = /tmp/retroflux-trial/card ]
fi
read -r request <"$HOME/request"
if [ -e "$HOME/power" ]; then
    read -r expected <"$HOME/power"
    [ "$RETROFLUX_TRIAL_POWER" = "$expected" ] || exit 1
    if [ "$request" = listen ]; then
        case $expected in live|suspend) ;; *) exit 1 ;; esac
        if [ -f /record/quiet ]; then
            cmp /record/quiet "$HOME/speaker.limited"
        else
            printf '\006\371' | cmp - "$HOME/speaker.saved"
        fi
        printf '\010\367' >"$HOME/speaker.changed"
    fi
else
    [ -z "${RETROFLUX_TRIAL_POWER+x}" ] || exit 1
fi
case "$request" in
    listen) speaker=1; scale=1.0 ;;
    speaker) speaker=1; scale=0.25; gain=6 ;;
    library|probe) speaker=0; scale=0.0; gain=0 ;;
    *) exit 1 ;;
esac
grep -Fxq "                    { name \"SPK Switch\" preserve true lock true value $speaker }" "$ALSA_CONFIG_PATH"
grep -Fxq "    ttable.0.0 $scale" "$ALSA_CONFIG_PATH"
grep -Fxq "    ttable.1.1 $scale" "$ALSA_CONFIG_PATH"
if [ "$request" = listen ]; then
    grep -Fxq 'pcm.default.!ttable { 0.0 1.0 0.1 1.0 }' "$ALSA_CONFIG_PATH"
else
    if grep -q '!ttable' "$ALSA_CONFIG_PATH"; then exit 1; fi
fi
[ "$(grep -c 'ttable\.' "$ALSA_CONFIG_PATH")" = 2 ]
if [ "$1" = library ] || [ "$1" = listen ]; then
    [ "$1" = "$request" ]
    [ "$RETROFLUX_TRIAL_PANEL" = 1 ]
    [ "$RETROFLUX_TRIAL_VOLUME" = 1 ]
    [ -f /record/lowered ]
    if grep -q 'lineout volume' "$ALSA_CONFIG_PATH"; then exit 1; fi
    if [ -f /record/remember ]; then
        [ "$request" = listen ]
        cmp "$HOME/speaker.saved" /record/remember
        printf '\004\373' >"$HOME/speaker.changed"
        if [ -e /record/stage-failed ]; then rm "$HOME/speaker.changed"; fi
        if [ -e /record/storage ]; then echo host >/run/usb-storage-device; fi
    fi
    if [ -f /record/dim ]; then printf '\062\056' >"$HOME/panel-lease"; fi # Native 50 → 46
else
    [ -z "${RETROFLUX_TRIAL_PANEL-}" ]
    [ -z "${RETROFLUX_TRIAL_VOLUME-}" ]
    [ "$1" = probe ]
    grep -Fxq "                    { name \"lineout volume\" preserve true lock true value $gain }" "$ALSA_CONFIG_PATH"
fi
printf '\000' | cmp - "$RETROFLUX_STORAGE/ROMs/pulse/Pulse.pulse"
[ "$HOME" = "$TMPDIR" ] && [ "$HOME" = "$XDG_CACHE_HOME" ] || exit 1
[ "$RETROFLUX_READY" = "$HOME/ready" ]
[ "$LD_LIBRARY_PATH" = "$PWD/lib" ]
[ "$ALSA_CONFIG_PATH" = "$HOME/alsa.conf" ]
if [ -f /record/standalone ]; then
    [ "${RETROFLUX_STANDALONE:-}" = 1 ]
    [ "$PWD" = /mnt/sdcard/.retroflux/h700 ]
    [ "$RETROFLUX_TRIAL_POWER" = suspend ]
    [ "$1" = listen ] && [ -f /mnt/sdcard/System/launch_frontend.sh ] || exit 1
    [ ! -e ../rg40xxv-resume-v1 ]
    if [ -e /record/expected ]; then
        cmp /record/expected "$HOME/resume"
        echo restore >>/record/calls
    else
        [ ! -e "$HOME/resume" ]
    fi
    if [ -f /record/asleep ]; then cp /record/asleep ../rg40xxv-resume-v1; fi
    if [ -f /record/next ]; then cp /record/next "$HOME/resume.next"; fi
    if [ ! -e /record/not-ready ]; then echo ready >"$HOME/ready"; fi
    if [ -e /record/usb ]; then echo host >/run/usb-storage-device; fi
else
    [ -z "${RETROFLUX_STANDALONE+x}" ]
    [ -f used.sh ] && [ ! -e /mnt/sdcard/System/launch_frontend.sh ] || exit 1
fi
if [ -f /record/expect-framebuffer ]; then
    cmp /record/expect-framebuffer /dev/fb0 >>/record/calls || exit 1
    echo "framebuffer checked" >>/record/calls
fi
echo "session $* $RETROFLUX_DEVICE $RETROFLUX_RENDERER ${RETROFLUX_GAME_TRANSITION-unset}" >>/record/calls
if [ -e /record/jack ]; then echo HEADPHONE=1 >/record/jack; fi
if [ -e /record/interrupt ]; then
    : >/record/speaker-on
    [ -f /boot-under-test ] && [ "$PPID" -gt 1 ] || exit 1
    kill -TERM "$PPID"
fi
if [ -e /record/crash ]; then : >/record/speaker-on; exit 139; fi
if [ -e /record/timeout ]; then exit 124; fi
EOF
	chmod +x "$fixture/bin/"* "$trial/retroflux-device-session"
}

baseos_card() {
	baseos_fixture "$1"
	echo library >"$ram/request"
	echo live >"$ram/power"
	echo tf2 >"$ram/storage"
	mkdir -p "$card/ROMs/pulse" "$card/Saves/Retroflux"
	printf '\000' >"$card/ROMs/pulse/Pulse.pulse"
	echo progress >"$card/Saves/Retroflux/keep"
}

baseos_standalone() {
	baseos_card "standalone $1"
	mv "$trial" "$card/.retroflux/h700"
	trial=$card/.retroflux/h700
	marker=$card/.retroflux/rg40xxv-resume-v1
	rm "$ram"/{power,storage,request}
	rmdir "$ram"
	touch "$fixture/record/standalone"
	cp platforms/anbernic/baseos-standalone.sh "$fixture$entry"
	cat >"$fixture/sbin/poweroff" <<'EOF'
#!/bin/sh
[ "$#" = 0 ] && [ "$PWD" = / ] && [ -z "${HOME+x}" ] || exit 2
echo 'BaseOS poweroff' >>/record/calls
if [ -e /record/fail-off ]; then exit 1; fi
EOF
	cat >"$fixture/bin/sleep" <<'EOF'
#!/bin/sh
echo "park $*" >>/record/calls
EOF
	chmod +x "$fixture/sbin/poweroff" "$fixture/bin/sleep"
}

# Simulate both scanout pages and guard the end of the framebuffer.
baseos_display() {
	local fb=$fixture/sys/class/graphics/fb0
	echo 32 >"$fb/bits_per_pixel"
	echo 2560 >"$fb/stride"
	dd if=/dev/null of="$fixture/zero" bs=4096 seek=601 2>/dev/null
	dd if="$fixture/zero" of="$fixture/fb0" bs=4096 count=600 2>/dev/null
	printf 'guard' >>"$fixture/fb0"
	cp "$fixture/fb0" "$fixture/record/expect-framebuffer"
	printf 'splash' | dd of="$fixture/fb0" conv=notrunc 2>/dev/null
	printf 'launcher' | dd of="$fixture/fb0" bs=1 seek=2457592 conv=notrunc 2>/dev/null
	cat >"$fixture/bin/stat" <<'EOF'
#!/bin/sh
if [ "$*" = '-c %t:%T /dev/fb0' ]; then echo 1d:0; exit 0; fi
exec /bin/stat "$@"
EOF
	chmod +x "$fixture/bin/stat"
}

standalone_tests() {
	local marker
	baseos_standalone 'save, power off and resume once'
	baseos_display
	echo 'opaque game id' >"$fixture/record/next"
	boot || fail 'standalone game shutdown'
	before 'framebuffer checked' 'session listen'
	called 'session listen'
	before 'lineout volume 31' 'sync -f .'
	before 'sync -f .' 'BaseOS poweroff'
	cmp "$marker" "$fixture/record/next" || fail 'missing game marker'
	[[ -e $fixture$entry ]] || fail 'removed standalone launcher'
	boot || fail 'respawn guard'
	called 'park 3600'
	absent session
	absent poweroff
	cmp "$marker" "$fixture/record/next" || fail 'respawn consumed marker'
	# New RAM, same TF2. Exit from the library this time.
	mv "$ram" "$ram.first"
	mv "$fixture/record/next" "$fixture/record/expected"
	printf '\010\367' >"$fixture/record/quiet"
	boot || fail 'restore stopped at startup'
	before 'sync -f .' restore
	called 'BaseOS poweroff'
	[[ ! -e $marker ]] || fail 'library exit rearmed old game'
	grep -qx progress "$card/Saves/Retroflux/keep" || fail 'lost progress'

	baseos_standalone 'shutdown while asleep keeps the checkpoint'
	echo game >"$fixture/record/asleep"
	cp "$fixture/record/asleep" "$fixture/record/next"
	boot || fail 'sleep marker blocked shutdown'
	called 'BaseOS poweroff'
	cmp "$marker" "$fixture/record/asleep" || fail 'lost sleep marker'

	for fault in missing different; do
		baseos_standalone "sleep receipt $fault"
		echo game >"$fixture/record/asleep"
		if [[ $fault == different ]]; then echo other >"$fixture/record/next"; fi
		if boot; then fail 'accepted unconfirmed sleep hint'; fi
		absent poweroff
		cmp "$marker" "$fixture/record/asleep" || fail 'changed unconfirmed sleep hint'
	done

	baseos_standalone 'oversized stale marker'
	printf '%01025d' 1 >"$marker"
	boot || fail 'bad marker blocked library'
	absent restore
	called 'BaseOS poweroff'
	[[ ! -e $marker ]] || fail 'oversized marker still armed'

	for fault in crash not-ready fail-off fail-private fail-sync bad-next usb wrong-model fallback stacked nested maintenance missing-sdl; do
		baseos_standalone "$fault"
		echo next >"$fixture/record/next"
		case $fault in
		crash | not-ready | fail-off | fail-private) touch "$fixture/record/$fault" ;;
		fail-sync)
			printf '#!/bin/sh\nexit 1\n' >"$fixture/bin/sync"
			chmod +x "$fixture/bin/sync"
			;;
		bad-next) printf '%01025d' 1 >"$fixture/record/next" ;;
		usb)
			touch "$fixture/record/usb"
			ln -s /record/usb "$fixture/run/usb-storage-device"
			;;
		wrong-model) echo BASEOS_TARGET=rg35xxplus >"$fixture/etc/baseos-release" ;;
		fallback) echo '/dev/mmcblk0p7 /mnt/sdcard vfat rw,noatime 0 0' >"$fixture/proc/mounts" ;;
		stacked) echo '/dev/mmcblk0p7 /mnt/sdcard vfat rw,noatime 0 0' >>"$fixture/proc/mounts" ;;
		nested) echo '/dev/mmcblk0p6 /mnt/sdcard/Saves ext4 rw 0 0' >>"$fixture/proc/mounts" ;;
		maintenance) touch "$fixture/run/baseos-shutting-down" ;;
		missing-sdl) rm "$trial/lib/libSDL2-2.0.so.0" ;;
		esac
		if boot; then fail 'standalone failure lost'; fi
		if [[ $fault == fail-off ]]; then
			called 'BaseOS poweroff'
		else
			absent poweroff
			[[ ! -e $marker ]] || fail 'published after failure'
		fi
		case $fault in
		crash | fail-off | not-ready | bad-next | fail-sync | usb) called 'session listen' ;;
		*) absent session ;;
		esac
		if [[ $fault == crash || $fault == fail-off ]]; then
			boot || fail 'failure guard'
			called 'park 3600'
			absent session
			absent poweroff
		fi
	done
}

baseos_tests() {
	local trial ram fault rc
	standalone_tests
	baseos_fixture 'one shot'
	boot || fail 'probe failed'
	called 'private mount -t tmpfs -o size=1m,nosuid,nodev,noexec tmpfs /data'
	called 'session probe rg40xxv vulkan instant'
	absent poweroff
	absent 'mixer '
	grep -qx 0 "$ram/status" || fail 'missing successful status'
	grep -qF 'ttable.0.0 0.0' "$ram/alsa.conf" || fail 'unmuted probe'
	mv "$trial/used.sh" "$fixture$entry"
	if boot; then fail 'request replayed'; fi
	absent session

	baseos_fixture 'read-only framebuffer does not block startup'
	baseos_display
	touch "$fixture/record/read-only-fb"
	cp "$fixture/fb0" "$fixture/record/expect-framebuffer"
	boot || fail 'failed splash clear stopped launch'
	grep -q 'could not clear the splash' "$ram/log" || fail 'missing splash warning'
	called 'framebuffer checked'

	baseos_fixture 'unknown framebuffer layout still launches without writing'
	baseos_display
	echo 1280 >"$fixture/sys/class/graphics/fb0/stride"
	cp "$fixture/fb0" "$fixture/record/expect-framebuffer"
	boot || fail 'unexpected stride stopped launch or changed framebuffer'
	called 'framebuffer checked'

	baseos_fixture 'interactive library'
	baseos_display
	echo library >"$ram/request"
	boot || fail 'library failed'
	called 'session library rg40xxv vulkan instant'
	absent restore-panel
	[[ ! -e $ram/speaker.saved && ! -e $trial/../rg40xxv-speaker-v1 ]] || fail 'muted preference'
	before 'lineout volume 0' 'session library'
	before 'session library' 'lineout volume 31'
	[[ ! -e $fixture/record/lowered ]] || fail 'gain not restored'

	baseos_card 'persistent library uses prepared TF2 directly'
	boot || fail 'persistent library failed'
	before 'session library' 'sync -f .'
	grep -qx progress "$card/Saves/Retroflux/keep" || fail 'lost existing save'

	baseos_card 'persistent speaker preference survives a new launch'
	echo listen >"$ram/request"
	echo suspend >"$ram/power"
	printf '\003\374' >"$fixture/record/quiet"
	cp "$fixture/record/quiet" "$trial/../rg40xxv-play-speaker-v1"
	boot || fail 'persistent listening failed'
	before 'lineout volume 31' 'sync -f .'
	printf '\010\367' | cmp - "$trial/../rg40xxv-play-speaker-v1" || fail 'lost change'
	[[ ! -e $trial/../rg40xxv-speaker-v1 ]] || fail 'changed diagnostic level'

	baseos_card 'persistent crash still flushes TF2'
	touch "$fixture/record/crash"
	rc=0
	boot || rc=$?
	[[ $rc == 139 ]] || fail 'lost persistent crash'
	before 'lineout volume 31' 'sync -f .'

	baseos_card 'TF2 flush failure'
	printf '#!/bin/sh\nexit 1\n' >"$fixture/bin/sync"
	chmod +x "$fixture/bin/sync"
	if boot; then fail 'ignored sync failure'; fi
	called 'session library'
	grep -q 'TF2 sync failed' "$ram/log" || fail 'no sync diagnostic'

	for fault in bounded simulation probe malformed truncated padded nested missing changed extra-game fallback; do
		baseos_card "refuse persistent $fault"
		case $fault in
		bounded) rm "$ram/power" ;;
		simulation) echo hold:1 >"$ram/power" ;;
		probe) echo probe >"$ram/request" ;;
		malformed) printf 'tf2\nextra\n' >"$ram/storage" ;;
		truncated) printf tf2 >"$ram/storage" ;;
		padded) echo 'live ' >"$ram/power" ;;
		extra-game) touch "$card/ROMs/pulse/Other.pulse" ;;
		nested) echo '/dev/mmcblk0p6 /mnt/sdcard/Saves ext4 rw 0 0' >>"$fixture/proc/mounts" ;;
		missing) rm "$card/ROMs/pulse/Pulse.pulse" ;;
		changed) echo other >"$card/ROMs/pulse/Pulse.pulse" ;;
		fallback) echo '/dev/mmcblk0p7 /mnt/sdcard vfat rw,noatime 0 0' >"$fixture/proc/mounts" ;;
		esac
		if boot; then fail 'unsafe persistent launch'; fi
		absent session
		absent 'mixer '
		grep -qx progress "$card/Saves/Retroflux/keep" || fail 'modified existing save'
		if [[ $fault == missing ]]; then [[ ! -e $card/ROMs/pulse/Pulse.pulse ]] || fail 'seeded card'; fi
		if [[ $fault == changed ]]; then grep -qx other "$card/ROMs/pulse/Pulse.pulse" || fail 'replaced game'; fi
	done

	baseos_fixture 'opt-in idle simulation'
	echo library >"$ram/request"
	echo idle:5 >"$ram/power"
	boot || fail 'idle simulation not passed to supervisor'
	called 'session library'

	baseos_fixture 'opt-in button trial'
	echo library >"$ram/request"
	echo button >"$ram/power"
	boot || fail 'button trial not passed to supervisor'
	called 'session library'
	absent poweroff

	baseos_fixture 'live interactive speaker trial starts low and leaves the preference alone'
	echo listen >"$ram/request"
	echo live >"$ram/power"
	printf '\036\341' >"$trial/../rg40xxv-speaker-v1"
	boot || fail 'live mode not passed to supervisor'
	called 'session listen'
	printf '\036\341' | cmp - "$trial/../rg40xxv-speaker-v1" || fail 'live trial changed preference'
	absent poweroff

	baseos_fixture 'attended suspend starts low and leaves saved volume alone'
	echo listen >"$ram/request"
	echo suspend >"$ram/power"
	printf '\036\341' >"$trial/../rg40xxv-speaker-v1"
	boot || fail 'suspend not passed to supervisor'
	called 'session listen'
	printf '\036\341' | cmp - "$trial/../rg40xxv-speaker-v1" || fail 'suspend changed preference'
	absent poweroff

	baseos_fixture 'malformed suspend request'
	echo listen >"$ram/request"
	printf 'suspend\nextra\n' >"$ram/power"
	if boot; then fail 'ambiguous suspend request'; fi
	absent session

	baseos_fixture 'no button trial with sound'
	echo listen >"$ram/request"
	echo button >"$ram/power"
	if boot; then fail 'button trial allowed in listen mode'; fi
	[[ ! -e "$fixture/record/lowered" ]] || fail 'changed gain before refusing button trial'

	baseos_fixture 'no lifecycle simulation with sound'
	echo listen >"$ram/request"
	echo hold:1 >"$ram/power"
	if boot; then fail 'simulation allowed in listen mode'; fi
	[[ ! -e "$fixture/record/lowered" ]] || fail 'changed gain before refusing simulation'

	baseos_fixture 'listening session starts at zero and restores after a crash'
	echo listen >"$ram/request"
	touch "$fixture/record/crash"
	if boot; then fail 'lost listening crash'; else rc=$?; fi
	[[ $rc == 139 ]] || fail 'listening session not started'
	before 'lineout volume 0' 'session listen'
	before 'session listen' 'SPK off'
	before 'SPK off' 'lineout volume 31'

	baseos_fixture 'remember confirmed speaker level on TF2 after timeout'
	echo listen >"$ram/request"
	printf '\003\374' >"$fixture/record/remember"
	cp "$fixture/record/remember" "$trial/../rg40xxv-speaker-v1"
	touch "$fixture/record/timeout"
	if boot; then fail 'lost timeout'; else rc=$?; fi
	[[ $rc == 124 ]] || fail 'listen did not restore the TF2 preference'
	printf '\004\373' | cmp - "$trial/../rg40xxv-speaker-v1" || fail 'speaker change lost'
	[[ ! -e $fixture/record/lowered ]] || fail 'save skipped mixer recovery'

	baseos_fixture 'failed staging must not restore stale loud gain'
	echo listen >"$ram/request"
	printf '\036\341' >"$fixture/record/remember"
	cp "$fixture/record/remember" "$trial/../rg40xxv-speaker-v1"
	touch "$fixture/record/stage-failed"
	if boot; then fail 'ignored staging failure'; fi
	[[ ! -e $trial/../rg40xxv-speaker-v1 ]] || fail 'stale loud gain retained'
	grep -q 'speaker preference not saved' "$ram/log" || fail 'missing staging diagnostic'

	baseos_fixture 'do not save during USB storage handoff'
	echo listen >"$ram/request"
	printf '\003\374' >"$fixture/record/remember"
	cp "$fixture/record/remember" "$trial/../rg40xxv-speaker-v1"
	touch "$fixture/record/storage"
	ln -s /record/storage "$fixture/run/usb-storage-device"
	if boot; then fail 'ignored blocked speaker save'; fi
	called 'session listen'
	cmp "$fixture/record/remember" "$trial/../rg40xxv-speaker-v1" || fail 'changed saved level'
	grep -q 'speaker preference not saved' "$ram/log" || fail 'missing save diagnostic'

	baseos_fixture 'unconfirmed volume setup'
	echo library >"$ram/request"
	touch "$fixture/record/refuse-zero"
	if boot; then fail 'ignored failed gain readback'; fi
	absent session

	baseos_fixture 'route changed during library session'
	echo library >"$ram/request"
	mv "$fixture/sys/class/switch/extcon0/state" "$fixture/record/jack"
	ln -s /record/jack "$fixture/sys/class/switch/extcon0/state"
	if boot; then fail 'ignored changed output during recovery'; fi
	called 'session library'
	absent 'lineout volume 31'
	grep -q 'mixer restoration failed' "$ram/log" || fail 'missing route diagnostic'

	baseos_fixture 'crash after dimming'
	echo library >"$ram/request"
	touch "$fixture/record/"{dim,crash}
	rc=0
	boot || rc=$?
	[[ $rc == 139 ]] || fail 'lost dimmed child failure'
	called 'restore-panel'
	called 'SPK off'
	[[ ! -e $ram/panel-lease ]] || fail 'panel still leased'

	baseos_fixture 'mixer failure does not skip panel recovery'
	echo library >"$ram/request"
	touch "$fixture/record/"{dim,crash,fail-mixer}
	rc=0
	boot || rc=$?
	[[ $rc == 1 ]] || fail 'lost mixer failure after dimming'
	called 'restore-panel'
	[[ ! -e $ram/panel-lease ]] || fail 'mixer failure left panel leased'

	baseos_fixture 'failed panel restore'
	echo library >"$ram/request"
	touch "$fixture/record/"{dim,fail-panel,crash}
	rc=0
	boot || rc=$?
	[[ $rc == 1 ]] || fail 'lost panel restore failure'
	called 'SPK off'
	grep -q 'panel restoration failed' "$ram/log" || fail 'missing panel diagnostic'

	baseos_fixture 'speaker probe crash'
	echo speaker >"$ram/request"
	touch "$fixture/record/crash"
	rc=0
	boot || rc=$?
	[[ $rc == 139 && $(<"$ram/status") == 139 ]] || fail 'lost child failure'
	called 'session probe rg40xxv vulkan instant'
	grep -qF 'ttable.0.0 0.25' "$ram/alsa.conf" || fail 'missing attenuation'
	before 'SPK off' 'LINEOUT off'
	before 'LINEOUT off' 'lineout volume 31'
	absent poweroff

	baseos_fixture 'interrupted session shell'
	touch "$fixture/record/interrupt"
	rc=0
	boot || rc=$?
	[[ $rc == 143 ]] || fail 'lost session interruption'
	called 'SPK off'

	baseos_fixture 'failed mixer restore'
	touch "$fixture/record/crash" "$fixture/record/fail-mixer"
	rc=0
	boot || rc=$?
	[[ $rc == 1 && $(<"$ram/status") == 1 ]] || fail 'lost mixer failure'
	grep -q 'mixer restoration failed' "$ram/log" || fail 'no mixer diagnostic'
	absent 'lineout volume 31'

	for fault in fallback stacked shutdown storage unarmed wrong-model bad-request unshare missing-profile missing-sdl headphones busy active; do
		baseos_fixture "$fault"
		case $fault in
		fallback) echo '/dev/mmcblk0p7 /mnt/sdcard vfat rw,noatime 0 0' >"$fixture/proc/mounts" ;;
		stacked) echo '/dev/mmcblk0p7 /mnt/sdcard vfat rw,noatime 0 0' >>"$fixture/proc/mounts" ;;
		shutdown) touch "$fixture/run/baseos-shutting-down" ;;
		storage) echo host >"$fixture/run/usb-storage-device" ;;
		unarmed) rm "$ram/request" ;;
		wrong-model) echo BASEOS_TARGET=rg35xxplus >"$fixture/etc/baseos-release" ;;
		bad-request) echo unknown >"$ram/request" ;;
		unshare) touch "$fixture/record/fail-private" ;;
		missing-profile) rm "$trial/profile.json" ;;
		missing-sdl) rm "$trial/lib/libSDL2-2.0.so.0" ;;
		headphones) echo HEADPHONE=1 >"$fixture/sys/class/switch/extcon0/state" ;;
		busy) echo RUNNING >"$fixture/proc/asound/card0/pcm0p/sub0/status" ;;
		active) touch "$fixture/record/speaker-on" ;;
		esac
		if boot; then fail 'unsafe launch'; fi
		absent session
		absent 'mixer '
		absent poweroff
		case $fault in
		fallback | stacked | shutdown | storage) [[ -f $fixture$entry ]] || fail 'touched unavailable card' ;;
		*) [[ -f $trial/used.sh ]] || fail 'left launcher armed' ;;
		esac
	done
}
