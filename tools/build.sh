#!/bin/sh
# Requires the aarch64-unknown-linux-gnu Rust target and pkg-config on x86_64 Linux.
set -eu
cd "$(dirname "$0")/.."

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

# Keep GCC's startup files but use LLD: the SDK's ld rejects Rust's AArch64 notes.
ln -sf "$(rustc --print target-libdir)/../bin/rust-lld" "$out/linker/ld"
cargo rustc --locked --release --target "$target" --target-dir "$out/cargo" \
	-p shui --bin shui -- -C "link-arg=-B$out/linker" -C strip=symbols
cp "$out/cargo/$target/release/shui" dist/shui
ln -sfn "$sysroot" "$out/sysroot"
echo dist/shui
