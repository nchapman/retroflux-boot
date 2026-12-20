#!/bin/sh
# Run the last cross-build against the same SDK, without a display.
set -eu
cd "$(dirname "$0")/.."
sysroot=$PWD/target/brick/sysroot
if [ ! -x dist/shui ] || [ ! -d "$sysroot" ]; then
	echo 'Run tools/build.sh before tools/smoke.sh' >&2
	exit 1
fi

expect_status() {
	expected=$1
	shift
	status=0
	# Prefer the loader's glibc over older fragments beside SDL2.
	qemu-aarch64 -cpu cortex-a53 -L "$sysroot" \
		-E LD_LIBRARY_PATH=/lib64:/usr/lib64:/usr/lib -E LD_BIND_NOW=1 \
		dist/shui --headless "$@" || status=$?
	if [ "$status" -ne "$expected" ]; then
		echo "shui $1: expected exit $expected, got $status" >&2
		exit 1
	fi
}

expect_status 124 message 'Update failed' --timeout 1
output=$(expect_status 3 progress 'Installing' -- sh -c 'echo "$1"; exit 3' sh 'child output')
if [ "$output" != 'child output' ]; then
	echo "shui progress: unexpected stdout: $output" >&2
	exit 1
fi
echo 'shui smoke passed'
