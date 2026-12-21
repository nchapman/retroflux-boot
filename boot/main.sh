# shellcheck shell=sh
# tools/compose.sh appends this after lib.sh and the family's platform.sh.

main() {
	# Refuse accidental execution on a development machine before even copying
	# to RAM. Tests provide the actual vendor paths inside a private namespace.
	if [ ! -f "$VENDOR_UI" ]; then
		echo "retroflux-boot: missing vendor firmware: $VENDOR_UI" >&2
		exit 1
	fi
	run_from_ram "$@"
	RETROFLUX_DEVICE=$(detect_device) || resume_stock "$@"
	setup_storage || resume_stock "$@"
	SYSTEM=$STORAGE/$SYSTEM_DIR
	PREV=$SYSTEM.prev
	STAGE=$SYSTEM.stage
	ARCHIVE=$STORAGE/$UPDATE_ARCHIVE
	if [ ! -x "$SYSTEM/$ENTRY" ] && [ ! -d "$PREV" ] && [ ! -f "$ARCHIVE" ]; then
		resume_stock "$@"
	fi
	USERDATA_PATH=$STORAGE/.userdata/$PLATFORM
	LOGS_PATH=$USERDATA_PATH/logs
	log_init
	log "device $RETROFLUX_DEVICE, storage $STORAGE"

	# A previous version without a current one means a rename was interrupted.
	# Both together mean a trial is pending. Never overwrite its backup.
	if [ ! -e "$SYSTEM" ] && [ -d "$PREV" ]; then
		mv "$PREV" "$SYSTEM" || resume_stock "$@"
	fi
	if ! prepare_session; then
		log 'session prerequisites unavailable; returning to stock'
		resume_stock "$@"
	fi
	export LD_LIBRARY_PATH="$SYSTEM/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
	if [ -f "$ARCHIVE" ] && [ ! -e "$PREV" ]; then
		if [ "$TRIALS" = no ] && [ -e "$SYSTEM" ]; then
			log 'deferring update: frontend lacks first-frame signaling'
		else
			apply_update
		fi
	fi
	if [ ! -x "$SYSTEM/$ENTRY" ] && [ ! -d "$PREV" ]; then
		log "no payload in $SYSTEM; starting stock"
		resume_stock "$@"
	fi

	# Keep the known-good handoff during a trial. Install it immediately on
	# first boot, where no previous system exists. First-install-only
	# platforms always keep the original card hook.
	if [ "$TRIALS" = yes ] && [ ! -d "$PREV" ]; then handoff || log 'could not refresh boot handoff'; fi
	unset RETROFLUX_READY
	export RETROFLUX_DEVICE RETROFLUX_STORAGE="$STORAGE" RETROFLUX_SYSTEM="$SYSTEM"
	mkdir -p "$STORAGE/Roms" "$STORAGE/Saves" "$STORAGE/Bios" 2>/dev/null
	if [ -f "$USERDATA_PATH/auto.sh" ]; then
		log 'running auto.sh'
		run_logged "$LOGS_PATH/auto.sh.log" sh "$USERDATA_PATH/auto.sh"
	fi
	if [ -f "$LOGS_PATH/retroflux.log" ]; then
		mv "$LOGS_PATH/retroflux.log" "$LOGS_PATH/retroflux.log.1"
	fi
	if [ -d "$PREV" ]; then export RETROFLUX_READY="${0%/*}/ready"; fi
	log "starting $ENTRY"
	run_logged "$LOGS_PATH/retroflux.log" "$SYSTEM/$ENTRY"
	log "$ENTRY exited with status $?"
	if [ -n "${RETROFLUX_READY:-}" ]; then
		finish_trial || log 'could not finalize trial; check backup on next boot'
	fi

	# PID 1 owns shutdown. A successful request may also return before the
	# system stops; don't let the vendor launcher start another session.
	sync
	poweroff || log 'poweroff failed; waiting for manual shutdown'
	while :; do sleep 3600; done
}

main "$@"
