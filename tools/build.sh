#!/bin/sh
# Requires the aarch64-unknown-linux-gnu Rust target and pkg-config on x86_64 Linux.
set -eu
cd "$(dirname "$0")/.."

case ${1:-build} in
build | check | bluetooth | session) mode=${1:-build} ;;
*)
	echo 'Usage: tools/build.sh [build|check|bluetooth|session]' >&2; exit 2
	;;
esac

out=$PWD/target/brick
target=aarch64-unknown-linux-gnu
digest=e8ccd1d9356b796125406b7c8ac76e78ee08e5641b52ce8dec498fba89a908b8
sdk=$PWD/../retroflux/target/brick/sdk-$digest
mkdir -p "$out/linker" dist
if [ ! -d "$sdk" ]; then
	sdk=$out/sdk-$digest
fi

# Extract only the toolchain into our own cache. Never run the image.
if [ ! -d "$sdk" ]; then
	(
		image=ghcr.io/lessui-hq/union-tg5040-toolchain@sha256:$digest
		tmp=$(mktemp -d "$out/sdk.XXXXXXXX")
		container=
		trap 'rm -rf "$tmp"; if [ -n "$container" ]; then docker rm "$container" >/dev/null; fi' EXIT
		container=$(docker create --platform linux/amd64 "$image" /bin/true)
		docker cp "$container:/opt/aarch64-linux-gnu/." "$tmp"
		mv -T "$tmp" "$sdk"
	)
fi

prefix=$sdk/bin/aarch64-linux-gnu
sysroot=$("$prefix-gcc" -print-sysroot)
export CC_aarch64_unknown_linux_gnu="$prefix-gcc"
export AR_aarch64_unknown_linux_gnu="$prefix-ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$prefix-gcc"
export PKG_CONFIG_SYSROOT_DIR_aarch64_unknown_linux_gnu="$sysroot"
export PKG_CONFIG_LIBDIR_aarch64_unknown_linux_gnu="$sysroot/usr/lib/pkgconfig"
export PKG_CONFIG_PATH_aarch64_unknown_linux_gnu=''

if [ "$mode" != check ] && [ "$mode" != session ]; then
	# Both firmwares ship GIO. Link against the older Brick ABI.
	gio=$(PKG_CONFIG_SYSROOT_DIR="$sysroot" PKG_CONFIG_LIBDIR="$sysroot/usr/lib/pkgconfig" \
		PKG_CONFIG_PATH='' pkg-config --cflags --libs gio-2.0)
	# shellcheck disable=SC2086
	"$prefix-gcc" -Os -s -Wall -Wextra -Werror bluetooth/bluez.c $gio -o dist/retroflux-bt
	if [ "$mode" = bluetooth ]; then exit 0; fi
fi

set -- --locked --release --target "$target" --target-dir "$out/cargo"
if [ "$mode" = check ]; then
	exec cargo clippy "$@" --workspace --all-targets -- -D warnings
fi

# Keep GCC's startup files but use LLD: the SDK's ld rejects Rust's AArch64 notes.
ln -sf "$(rustc --print target-libdir)/../bin/rust-lld" "$out/linker/ld"
if [ "$mode" = session ]; then
	cargo rustc "$@" -p retroflux-device-session --bin retroflux-device-session -- -C "link-arg=-B$out/linker" -C strip=symbols
	cp "$out/cargo/$target/release/retroflux-device-session" dist/
	exit 0
fi
cargo rustc "$@" -p shui --bin shui -- -C "link-arg=-B$out/linker" -C strip=symbols
cp "$out/cargo/$target/release/shui" dist/shui
ln -sfn "$sysroot" "$out/sysroot"
echo dist/shui
