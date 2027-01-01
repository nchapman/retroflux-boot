#!/bin/sh
# Stage on the host only. Keep the launcher outside System/.
set -eu

mode=trial
if [ "${1-}" = --standalone ]; then
	mode=standalone
	shift
fi
if [ "$#" -ne 4 ]; then
	echo 'usage: tools/baseos-trial.sh [--standalone] PAYLOAD SDL2 SESSION DEST' >&2
	exit 2
fi
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd -P)
python3 - "$mode" "$root" "$@" <<'PY'
from pathlib import Path
import shutil
import sys

mode = sys.argv[1]
if not all(sys.argv[3:]):
    sys.exit('expected four non-empty paths')
root, payload, sdl, session, dest = map(Path, sys.argv[2:])
launcher = root / f'platforms/anbernic/baseos-{mode}.sh'
trial = dest / ('h700' if mode == 'standalone' else 'trial')
core = 'Cores/retroflux_pulse_libretro.so'
binaries = [
    (payload / 'retroflux-handheld', trial / 'retroflux-handheld', 0o755),
    (payload / core, trial / core, 0o644),
    (sdl, trial / 'lib/libSDL2-2.0.so.0', 0o644),
    (session, trial / 'retroflux-device-session', 0o755),
]

if dest.name.lower() == 'system' or any(p.is_symlink() for p in dest.parents):
    sys.exit(f'unsafe staging directory: {dest}')
if not launcher.is_file():
    sys.exit(f'missing launcher: {launcher}')
for src, _, _ in binaries:
    if not src.is_file():
        sys.exit(f'expected regular file: {src}')
    with src.open('rb') as f:
        header = f.read(64)
    # ELF64, little endian, EM_AARCH64 (183).
    if len(header) != 64 or header[:6] != b'\x7fELF\x02\x01' or header[18:20] != b'\xb7\x00':
        sys.exit(f'expected AArch64 ELF64 little endian: {src}')

try:
    dest.mkdir()
except OSError as error:
    sys.exit(f'cannot create staging directory: {error}')
try:
    (trial / 'Cores').mkdir(parents=True)
    (trial / 'lib').mkdir()
    scripts = [(launcher.with_name('rg40xxv.json'), trial / 'profile.json', 0o644),
               (launcher.with_name('baseos-session.sh'), trial / 'session.sh', 0o755),
               (launcher, dest / 'launch_frontend.sh', 0o755)]
    for src, dst, mode in [*binaries, *scripts]:
        shutil.copyfile(src, dst)  # Dereference SDK library symlinks.
        dst.chmod(mode)
except (OSError, KeyboardInterrupt) as error:
    shutil.rmtree(dest)  # Only after our exclusive mkdir succeeded.
    sys.exit(f'cannot stage trial: {error}')
PY
