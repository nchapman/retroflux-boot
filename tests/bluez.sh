#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# shellcheck disable=SC2046
cc -Wall -Wextra -Werror -o "$work/retroflux-bt" bluetooth/bluez.c $(pkg-config --cflags --libs gio-2.0)
/usr/bin/python3 -I tests/bluez.py "$work/retroflux-bt"
