#!/bin/sh
# The boot script supplies the absolute installation directory and card root.
cd "${RETROFLUX_SYSTEM:?missing system directory}" || exit 1
exec ./retroflux-handheld --device
