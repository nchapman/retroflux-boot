# shellcheck shell=sh
# TrimUI Brick, Allwinner A133P. Stock runs trimui/app/MainUI on the card.
PLATFORM=tg5040
SYSTEM_DIR=.retroflux/tg5040
ENTRY=launch.sh
UPDATE_ARCHIVE=Retroflux.tar.gz
STORAGE=/mnt/SDCARD
VENDOR_UI=/usr/trimui/bin/MainUI
SHIM=/usr/trimui/bin/runtrimui.sh
STOCK_ENTRY=/usr/trimui/bin/runtrimui-original.sh
if [ ! -f "$STOCK_ENTRY" ]; then STOCK_ENTRY=$SHIM; fi

# Packaging facts, read by tools/package.sh.
# shellcheck disable=SC2034
{
	DEVICES=brick
	HANDOFF_FILE=trimui/app/MainUI
	HANDOFF_IN_ARCHIVE=''
}

write_shim() {
	cat <<'EOF'
#!/bin/sh
# Retroflux: stock mounts the card late.
n=0
while ! grep -q ' /mnt/SDCARD ' /proc/mounts && [ "$n" -lt 40 ]; do
	sleep 0.25
	n=$((n + 1))
done
system=/mnt/SDCARD/.retroflux/tg5040
if [ -x "$system/boot.sh" ]; then
	exec "$system/boot.sh" "$@"
fi
# A power loss between update renames can leave only the backup.
if [ ! -e "$system" ] && [ -x "$system.prev/boot.sh" ]; then
	exec "$system.prev/boot.sh" "$@"
fi
exec /usr/trimui/bin/runtrimui-original.sh "$@"
EOF
}

handoff() {
	# Never remove the stock entry while preparing its replacement. Stage both
	# writes beside their destinations so a failed copy leaves a working boot.
	if ! write_shim | cmp -s - "$SHIM"; then
		if [ "$STOCK_ENTRY" = "$SHIM" ]; then
			cp "$SHIM" "$SHIM.backup" && mv "$SHIM.backup" /usr/trimui/bin/runtrimui-original.sh || return 1
		fi
		write_shim >"$SHIM.new" && chmod +x "$SHIM.new" && mv "$SHIM.new" "$SHIM" || return 1
		log 'installed shim'
	fi
	# A card can contain other TrimUI apps. Only consume our own installer.
	installer=$STORAGE/$HANDOFF_FILE
	if cmp -s "$installer" "$0"; then rm -f "$installer"; fi
}

setup_storage() {
	grep -q " $STORAGE " /proc/mounts
}

detect_device() {
	strings "$VENDOR_UI" | grep -qx 'Trimui Brick' && echo brick
}

platform_env() {
	PATH="$PATH:/usr/trimui/bin"
	LD_LIBRARY_PATH="${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}/usr/trimui/lib"
}
