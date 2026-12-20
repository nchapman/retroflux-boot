#!/bin/sh
# Starts the Retroflux frontend from .retroflux/<family>. The boot script has
# exported SDCARD_PATH and the RETROFLUX_* variables; the frontend reads them.
cd "$(dirname "$0")" || exit 1
exec ./retroflux-brick --device
