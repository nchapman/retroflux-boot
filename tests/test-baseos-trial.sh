#!/bin/sh
# Inspect the staged files without running the launcher or any native binary.
set -eu

root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd -P)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 - "$root" "$work" <<'PY'
from pathlib import Path
import json
import resource
import subprocess
import sys

root, work = map(Path, sys.argv[1:])
tool = root / 'tools/baseos-trial.sh'
payload = work / 'handheld build'
frontend = payload / 'retroflux-handheld'
core = payload / 'Cores/retroflux_pulse_libretro.so'
sdl = work / 'libSDL2.so'
session = work / 'session'
dest = work / 'trial stage'
args = [payload, sdl, session, dest]

core.parent.mkdir(parents=True)
(core.parent / 'other.so').touch()
(payload / 'lib').mkdir()
(payload / 'lib/libc.so.6').touch()
header = bytearray(64)
header[:7] = b'\x7fELF\x02\x01\x01'
header[18] = 183  # EM_AARCH64
for src in (frontend, core, work / 'libSDL2.so.1', session):
    src.write_bytes(header + src.name.encode())
sdl.symlink_to('libSDL2.so.1')


def refuse(*paths):
    result = subprocess.run([tool, *paths], stderr=subprocess.PIPE)
    assert result.returncode != 0 and result.stderr, paths


refuse(*args[:-1])
refuse(*args, 'extra')
refuse(*args[:-1], work / 'System')
assert not (work / 'System').exists()
for src, offset, value in [(frontend, 18, 62), (core, 4, 1), (sdl, 5, 2), (session, 0, 0)]:
    original = src.read_bytes()
    src.write_bytes(original[:offset] + bytes([value]) + original[offset + 1:])
    refuse(*args)
    assert not dest.exists()
    src.write_bytes(original)
original = core.read_bytes()
core.write_bytes(header[:20])
refuse(*args)
assert not dest.exists()
core.unlink()
refuse(*args)
assert not dest.exists()
core.write_bytes(original)

dest.symlink_to(work / 'missing')
refuse(*args)
assert dest.is_symlink() and not dest.exists()
dest.unlink()
dest.mkdir()
refuse(*args)
dest.rmdir()
# Force a real mid-copy write error after small native files have landed.
limit = resource.getrlimit(resource.RLIMIT_FSIZE)
try:
    resource.setrlimit(resource.RLIMIT_FSIZE, (256, limit[1]))
    refuse(*args)
finally:
    resource.setrlimit(resource.RLIMIT_FSIZE, limit)
assert not dest.exists(), 'partial stage blocks retry'
subprocess.run([tool, *args], check=True)
expected = {
    'launch_frontend.sh': root / 'platforms/anbernic/baseos-trial.sh',
    'trial/profile.json': root / 'platforms/anbernic/rg40xxv.json',
    'trial/session.sh': root / 'platforms/anbernic/baseos-session.sh',
    'trial/retroflux-handheld': frontend,
    'trial/Cores/retroflux_pulse_libretro.so': core,
    'trial/lib/libSDL2-2.0.so.0': sdl,
    'trial/retroflux-device-session': session,
}
assert {str(p.relative_to(dest)) for p in dest.rglob('*')} == {*expected, 'trial', 'trial/Cores', 'trial/lib'}
for name, src in expected.items():
    staged = dest / name
    assert not staged.is_symlink() and staged.read_bytes() == src.read_bytes()
    if staged.name == 'profile.json':
        assert not staged.stat().st_mode & 0o111
        assert json.loads(staged.read_bytes()) == {
            'v': 1, 'device': 'rg40xxv', 'size': [640, 480], 'userdata': 'anbernic',
            'pad': {'name': 'ANBERNIC-keys', 'axes': 4, 'hats': 1, 'dpad': 0,
                    'buttons': ['A', 'B', 'Y', 'X', 'L', 'R', 'Select', 'Start', 'Menu',
                                'L3', 'L2', 'R2', None, None, None, 'VolumeDown', 'VolumeUp']},
        }
    elif staged.parent in (dest, dest / 'trial'):
        assert staged.stat().st_mode & 0o111

standalone = work / 'standalone stage'
subprocess.run([tool, '--standalone', *args[:-1], standalone], check=True)
assert not (standalone / 'System').exists()
assert not (standalone / 'trial').exists()
boot = root / 'platforms/anbernic/baseos-standalone.sh'
assert (standalone / 'launch_frontend.sh').read_bytes() == boot.read_bytes()
for path, src in expected.items():
    if path.startswith('trial/'):
        assert (standalone / path.replace('trial/', 'h700/')).read_bytes() == src.read_bytes()
refuse('--standalone', *args)
refuse('--unknown', *args[:-1], work / 'bad')
PY
echo 'BaseOS trial staging tests passed'
