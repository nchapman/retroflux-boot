#!/bin/sh
# Stock Apps only. Keep the trial library and preferences under this app.
set -eu
cd "$(dirname "$0")"
./retroflux-device describe >/dev/null
export RETROFLUX_DEVICE=brick RETROFLUX_SYSTEM="$PWD" RETROFLUX_STORAGE="$PWD"
export LD_LIBRARY_PATH="$PWD/lib:/usr/trimui/lib"
mkdir -p Roms
exec ./bluetooth.sh
