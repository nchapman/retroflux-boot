# shellcheck shell=sh
# Shared by the composed BusyBox ash scripts. Hardware steps are best effort;
# check each update operation explicitly rather than relying on set -e.

log() {
	echo "retroflux-boot: $*" >&2
	if [ -n "${LOG_FILE:-}" ]; then
		echo "$(date '+%H:%M:%S') $*" 2>/dev/null >>"$LOG_FILE"
	fi
}

log_init() {
	LOG_FILE=$LOGS_PATH/boot.log
	mkdir -p "$LOGS_PATH" 2>/dev/null
	echo "===== $(date '+%Y-%m-%d %H:%M:%S') $PLATFORM =====" 2>/dev/null >>"$LOG_FILE"
}

# A failed redirection skips the whole group. If the command did run, return
# its status immediately: a nonzero exit must never cause a second launch.
run_logged() {
	output=$1
	shift
	if {
		"$@"
		status=$?
	} >"$output" 2>&1; then
		return "$status"
	fi
	log "cannot open $output; using console"
	"$@"
}

# The update can replace the script on the card while this shell is reading it.
run_from_ram() {
	case $0 in /tmp/retroflux-boot.*/boot.sh) return ;; esac
	ram=$(mktemp -d /tmp/retroflux-boot.XXXXXX) || exit 1
	cp "$0" "$ram/boot.sh" || exit 1
	exec sh "$ram/boot.sh" "$@"
}

# Require an explicit copy for this entry point. Older Brick boot.sh files
# installed a firmware shim and must never become System/starts hooks.
valid_handoff() {
	[ -x "$1/${HANDOFF_FILE##*/}" ] && cmp -s "$1/boot.sh" "$1/${HANDOFF_FILE##*/}"
}

handoff() {
	source_file=$SYSTEM/${HANDOFF_FILE##*/}
	destination=$HANDOFF_ROOT/$HANDOFF_FILE
	valid_handoff "$SYSTEM" || return 1
	cmp -s "$source_file" "$destination" && return 0
	# A failed copy leaves the current hook intact. The temporary suffix
	# also keeps unfinished copies out of TrimUI's *.sh glob.
	[ ! -d "$destination" ] && [ ! -L "$destination.new" ] || return 1
	# Unlink a partial copy before retrying so cp creates a fresh executable.
	rm -f "$destination.new" && cp "$source_file" "$destination.new" &&
		mv "$destination.new" "$destination" || return 1
	log "updated $destination"
}

# No shui before the first install. During an update the old copy wraps tar
# and propagates its exit status.
with_progress() {
	if [ -n "$BOOT_UI" ] && [ -x "$SYSTEM/$BOOT_UI" ]; then
		"$SYSTEM/$BOOT_UI" --fullscreen progress 'Updating Retroflux…' --subtext 'Do not power off' -- "$@"
	else
		"$@"
	fi
}

update_fail() {
	rm -rf "$STAGE"
	if [ -d "$PREV" ] && [ ! -e "$SYSTEM" ]; then
		mv "$PREV" "$SYSTEM" || log "could not restore $PREV"
	fi
	# Reject bad input once; keep valid updates for retry after storage errors.
	if [ "${2:-}" = invalid ]; then rm -f "$ARCHIVE"; fi
	log "update failed: $1"
	if [ -n "$BOOT_UI" ] && [ -x "$SYSTEM/$BOOT_UI" ]; then
		"$SYSTEM/$BOOT_UI" --fullscreen message 'Update failed' --subtext "$1. Keeping the previous version." --confirm OK --timeout 30
	fi
	return 1
}

# Packages contain only regular files and directories. Check with the same
# tar that will extract them, before it writes even a single member. This is
# a format guard, not authentication: an accepted payload runs as root.
check_archive() {
	listing=$(LC_ALL=C tar -tvzf "$ARCHIVE") || return 1
	while IFS= read -r member; do
		case $member in
		-* | d*) ;;
		*) return 1 ;;
		esac
		# BusyBox can print hard links as regular files with a link suffix.
		case $member in
		*' link to '* | *' -> '* | *' /'* | *' ../'* | *'/../'* | *'/..' | *' ..') return 1 ;;
		esac
	done <<EOF
$listing
EOF
}

complete_payload() {
	for file in "$ENTRY" "$FRONTEND" "$BOOT_UI" boot.sh; do
		[ -n "$file" ] || continue
		[ -f "$STAGE/$file" ] && [ -x "$STAGE/$file" ] || return 1
	done
	[ -s "$STAGE/VERSION" ] || return 1
	valid_handoff "$STAGE"
}

apply_update() {
	log "installing $ARCHIVE"

	if ! rm -rf "$STAGE" || ! mkdir -p "$STAGE"; then
		update_fail 'Cannot create staging directory'
		return
	fi
	if ! check_archive; then
		update_fail 'Invalid archive' invalid
		return
	fi
	if ! with_progress tar -xzf "$ARCHIVE" -C "$STAGE"; then
		update_fail 'Cannot extract archive'
		return
	fi
	if [ "$(cat "$STAGE/PLATFORM" 2>/dev/null)" != "$PLATFORM" ]; then
		update_fail 'Archive is for another device' invalid
		return
	fi
	if ! complete_payload; then
		update_fail 'Archive is incomplete' invalid
		return
	fi
	if [ -e "$SYSTEM" ] && ! mv "$SYSTEM" "$PREV"; then
		update_fail 'Cannot back up current system'
		return
	fi
	if ! mv "$STAGE" "$SYSTEM"; then
		update_fail 'Cannot activate update'
		return
	fi
	sync
	rm -f "$ARCHIVE" || log 'could not remove update archive'
	log 'installation complete'
}

# A trial spans one frontend session. Check the private RAM marker only once,
# after the process exits. Power loss leaves .prev for another attempt.
finish_trial() {
	if [ "$(cat "$RETROFLUX_READY" 2>/dev/null)" = ready ]; then
		# Retire by rename before deleting: an interrupted cleanup must never
		# look like a usable backup on the next boot.
		log 'first frame presented; accepting update'
		rm -rf "$STAGE" && mv "$PREV" "$STAGE" || return 1
		rm -rf "$STAGE" || log 'could not clean up retired system'
	elif rm -rf "$STAGE" && mv "$SYSTEM" "$STAGE" && mv "$PREV" "$SYSTEM"; then
		log 'startup failed; restored previous system for next boot'
		rm -rf "$STAGE"
	else
		log 'rollback failed; keeping previous system for recovery'
		return 1
	fi
	handoff || log 'could not refresh boot handoff'
}
