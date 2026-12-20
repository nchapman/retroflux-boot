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
	setup_storage || exec "$STOCK_ENTRY" "$@"
	SYSTEM="$STORAGE/$SYSTEM_DIR"
	RETROFLUX_PLATFORM=$PLATFORM
	RETROFLUX_DEVICE=$(detect_device)
	RETROFLUX_PATH=$SYSTEM
	SDCARD_PATH=$STORAGE
	SAVES_PATH=$STORAGE/Saves
	BIOS_PATH=$STORAGE/Bios
	USERDATA_PATH=$STORAGE/.userdata/$PLATFORM
	LOGS_PATH=$USERDATA_PATH/logs
	log_init
	log "device $RETROFLUX_DEVICE, storage $STORAGE"

	# Power may have failed between the two directory renames.
	if [ ! -e "$SYSTEM" ] && [ -d "$SYSTEM.prev" ]; then
		mv "$SYSTEM.prev" "$SYSTEM" || exec "$STOCK_ENTRY" "$@"
	fi
	platform_env
	LD_LIBRARY_PATH="$SYSTEM/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
	export LD_LIBRARY_PATH
	if [ -f "$STORAGE/$UPDATE_ARCHIVE" ]; then apply_update; fi
	if [ ! -x "$SYSTEM/$ENTRY" ]; then
		log "no payload in $SYSTEM; starting stock"
		exec "$STOCK_ENTRY" "$@"
	fi

	handoff || log 'could not refresh boot handoff'
	RETROFLUX_VERSION=$(cat "$SYSTEM/VERSION" 2>/dev/null)
	RETROFLUX_VERSION=${RETROFLUX_VERSION:-unknown}
	PATH="$SYSTEM/bin:$PATH"
	export SDCARD_PATH SAVES_PATH BIOS_PATH USERDATA_PATH LOGS_PATH
	export RETROFLUX_PATH RETROFLUX_PLATFORM RETROFLUX_DEVICE RETROFLUX_VERSION
	mkdir -p "$STORAGE/Roms" "$SAVES_PATH" "$BIOS_PATH" 2>/dev/null
	if [ -f "$USERDATA_PATH/auto.sh" ]; then
		log 'running auto.sh'
		run_logged "$LOGS_PATH/auto.sh.log" sh "$USERDATA_PATH/auto.sh"
	fi
	setup_hardware
	if [ -f "$LOGS_PATH/retroflux.log" ]; then
		mv "$LOGS_PATH/retroflux.log" "$LOGS_PATH/retroflux.log.1"
	fi
	log "starting $ENTRY"
	run_logged "$LOGS_PATH/retroflux.log" "$SYSTEM/$ENTRY"
	log "$ENTRY exited with status $?"

	# Never return to the stock launcher after a frontend session.
	sync
	shutdown
	log 'shutdown returned'
	sleep 60
}

main "$@"
