#!/bin/sh
# Exercise a Brick release offline, without mounting the checkout or registering binfmt.
set -eu
cd "$(dirname "$0")/.."
umask 022

sysroot=$PWD/target/brick/sysroot
if [ ! -x dist/shui ] || [ ! -d "$sysroot" ] || [ ! -x ../retroflux/target/brick/retroflux-handheld ]; then
	echo 'Build shui and the sibling retroflux-handheld before running the Docker test' >&2
	exit 1
fi
busybox=${BUSYBOX:-$(command -v busybox || echo /usr/lib/initcpio/busybox)}
[ -x "$busybox" ] || {
	echo 'Install BusyBox or set BUSYBOX=/path/to/busybox' >&2; exit 1
}
qemu=$(command -v qemu-aarch64) || {
	echo 'Missing qemu-aarch64' >&2
	exit 1
}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
context=$work/context
fs=$context/rootfs
mkdir -p "$fs/bin" "$fs/sdk"
cp tests/docker/Dockerfile "$context/"
cp tests/docker/run.sh "$fs/test.sh"
cp platforms/anbernic/rg40xxv.json "$fs/profile.json"
cp -L "$busybox" "$fs/bin/busybox"
cp -L "$qemu" "$fs/bin/qemu-aarch64"
for applet in sh cat unzip mkdir tar mv chmod; do
	ln -s busybox "$fs/bin/$applet"
done

# Only inspect trusted native tools. Keep both the ELF interpreter path and
# its resolved path when ldd reports /lib64/... => /usr/lib64/....
unset LD_PRELOAD LD_LIBRARY_PATH LD_AUDIT
for tool in "$busybox" "$qemu"; do
	if ! deps=$(LC_ALL=C ldd "$tool" 2>&1); then
		case $deps in
		*'not a dynamic executable'*) continue ;;
		*)
			echo "$deps" >&2; exit 1
			;;
		esac
	fi
	printf '%s\n' "$deps" | awk '{for (i=1; i<=NF; i++) if ($i ~ /^\//) print $i}' |
		while IFS= read -r lib; do
			cp -L --parents "$lib" "$fs"
		done
done
(
	cd "$sysroot"
	# Match stock 1.1.1's paths using SDK libraries, not a firmware dump.
	mkdir -p "$fs/sdk/lib" "$fs/sdk/usr/lib" "$fs/sdk/usr/trimui/lib"
	cp -L lib/ld-linux-aarch64.so.1 usr/lib64/libgcc_s.so.1 lib64/libdl.so.2 \
		lib64/libpthread.so.0 lib64/libm.so.6 lib64/libc.so.6 "$fs/sdk/lib/"
	cp -L usr/lib/libSDL2-2.0.so.0 "$fs/sdk/usr/trimui/lib/"
	cp -L usr/lib/libasound.so.2 "$fs/sdk/usr/lib/"
)

# Keep the private zip outside the build context and send it only to the container.
DIST_DIR=$work VERSION=dev SHUI=$PWD/dist/shui tools/package.sh tg5040
image=retroflux-boot-test:${work##*/}
docker build --network=none --pull=false -q -t "$image" "$context"
trap 'rm -rf "$work"; docker image rm --no-prune "$image" >/dev/null' EXIT
docker run --rm -i --pull=never --network none --cap-drop ALL \
	--security-opt no-new-privileges --read-only --user 65534:65534 \
	--tmpfs /tmp:rw,nosuid,nodev,noexec,mode=1777,size=128m \
	--tmpfs /mnt/SDCARD:rw,nosuid,nodev,exec,mode=1777,size=128m \
	"$image" <"$work/retroflux-boot-dev-tg5040.zip"
