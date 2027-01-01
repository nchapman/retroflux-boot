#!/bin/sh
# Stage attended Apps trials only, never write a card or produce a boot hook.
set -eu
cd "$(dirname "$0")/.."
frontends=${1:-../retroflux/target}
build=${2:-dist}
out=$(mktemp -d "$build/bluetooth-apps.XXXXXXXX")
brick=$out/brick/Apps/Retroflux
v=$out/rg40xxv/.retroflux/rg40xxv-trial
mkdir -p "$brick/Roms" "$v/Roms" "$out/rg40xxv/Roms/APPS"
for model in brick rg40xxv; do
	if [ "$model" = brick ]; then
		app=$brick
		abi=brick
	else
		app=$v
		abi=alsa
		cp platforms/anbernic/rg40xxv.json "$app/profile.json"
	fi
	cp "$build/retroflux-device-$model" "$app/retroflux-device"
	cp "$build/shui" "$build/retroflux-bt" payload/bluetooth.sh payload/bluealsa.conf "$frontends/$abi/retroflux-handheld" "$app/"
done
cp platforms/trimui/Retroflux.sh "$brick/launch.sh"
printf '%s\n' '{"label":"Retroflux","icon":"","launch":"launch.sh","description":"Retroflux Bluetooth trial"}' >"$brick/config.json"
cp platforms/anbernic/Retroflux.sh "$out/rg40xxv/Roms/APPS/"
echo "$out"
