#!/bin/sh
# Adapt Boot's card layout to the ARMv7 host's LessUI interface. The
# framebuffer, SDL 1.2 runtime and audio setup are session prerequisites.
set -eu
cd "${RETROFLUX_SYSTEM:?}"
export LESSUI_PLATFORM=miyoomini LESSUI_DEVICE="${RETROFLUX_DEVICE:?}"
export SDCARD_PATH="${RETROFLUX_STORAGE:?}"
export SAVES_PATH="$SDCARD_PATH/Saves" USERDATA_PATH="$SDCARD_PATH/.userdata/miyoomini"
export GFX_FLIPWAIT=1 GFX_BLOCKING=1 SDL_HIDE_BATTERY=1
exec ./retroflux-miyoo --lessui
