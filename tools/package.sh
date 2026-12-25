#!/bin/sh
# Build a release zip, or prepare a fresh, uncompressed tree for deploy.sh.
set -eu

root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd -P)
stage=
if [ "${1-}" = --stage ]; then
	stage=${2:?missing staging directory}
	shift 2
fi
if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
	echo 'usage: tools/package.sh FAMILY [PAYLOAD_DIR]' >&2
	exit 2
fi
family=$1
case $family in
'' | *[!a-zA-Z0-9_-]*)
	echo 'invalid family' >&2; exit 2
	;;
esac
facts=$root/platforms/$family/platform.sh
if [ -L "$root/platforms" ] || [ -L "$root/platforms/$family" ] || [ -L "$facts" ] || [ ! -f "$facts" ]; then
	echo "unknown or unsafe platform: $family" >&2
	exit 1
fi
# Read only the packaging facts; never call a platform hook.
# shellcheck disable=SC1090
. "$facts"
export PLATFORM SYSTEM_DIR ENTRY UPDATE_ARCHIVE HANDOFF_FILE FRONTEND BOOT_UI
target=brick
if [ "$family" = miyoo ]; then target=miyoo; fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sh "$root/tools/compose.sh" "$work" >/dev/null
python3 - "$root" "$work" "${2:-$root/../retroflux/target/$target}" "$stage" <<'PY'
import os
from pathlib import Path
import re
import shutil
import sys
import tarfile
import tempfile
import zipfile

root, work, payload = map(Path, sys.argv[1:4])
stage = sys.argv[4]
family = os.environ['PLATFORM']
handoff = os.environ['HANDOFF_FILE']
entry_name = Path(handoff).name
archive = os.environ['UPDATE_ARCHIVE']
version = os.getenv('VERSION', 'dev')
if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._+-]*', version):
    sys.exit('invalid VERSION')


def checked(path):
    for part in (*reversed(path.parents), path):
        if part.is_symlink():
            sys.exit(f'refusing symlink: {part}')
    return path


def copy_file(src, dst, mode):
    if not checked(src).is_file():
        sys.exit(f'expected regular file: {src}')
    shutil.copyfile(src, dst)
    dst.chmod(mode)


def copy_lib(src, dst):
    if not checked(src).is_dir():
        sys.exit(f'expected library directory: {src}')
    dst.mkdir()
    for item in src.iterdir():
        if checked(item).is_dir():
            copy_lib(item, dst / item.name)
        else:
            copy_file(item, dst / item.name, 0o644)


card = checked(Path(stage)) if stage else work / 'card'
card.mkdir()
system = card / os.environ['SYSTEM_DIR']
system.mkdir(parents=True)
boot = work / f'boot-{family}.sh'
(card / handoff).parent.mkdir(parents=True, exist_ok=True)
copy_file(boot, card / handoff, 0o755)
copy_file(boot, system / 'boot.sh', 0o755)
copy_file(boot, system / entry_name, 0o755)
launcher = root / ('platforms/miyoo/launch.sh' if family == 'miyoo' else 'payload/launch.sh')
copy_file(launcher, system / os.environ['ENTRY'], 0o755)
if family == 'tg5040':
    copy_file(work / 'retroflux-device-brick', system / 'retroflux-device', 0o755)
    copy_file(Path(os.getenv('RETROFLUX_BT', root / 'dist/retroflux-bt')), system / 'retroflux-bt', 0o755)
if ui := os.environ['BOOT_UI']:
    copy_file(Path(os.getenv('SHUI', root / 'dist/shui')), system / ui, 0o755)
frontend = os.environ['FRONTEND']
copy_file(payload / frontend, system / frontend, 0o755)
if checked(payload / 'lib').exists():
    copy_lib(payload / 'lib', system / 'lib')
(system / 'PLATFORM').write_text(family + '\n')
(system / 'VERSION').write_text(version + '\n')
if stage:
    sys.exit(0)

with tarfile.open(work / archive, 'w:gz') as tar:
    for item in sorted(system.iterdir()):
        tar.add(item, arcname=item.name)

if family == 'miyoo':
    instructions = (
        f"Simulation only. Do not install on a device. {handoff} would replace Onion's runtime or bypass LessUI's updater.\n"
        f'{archive} is for a first install on an empty fixture only. No shui or update trials.'
    )
elif family == 'rg35xxplus':
    instructions = f'Copy {handoff} to the TF1 root and {archive} to the TF2 root.'
else:
    instructions = (
        f'Experimental: stock TrimUI Brick firmware 1.1.1. Copy {handoff} to the same path on the card '
        f'and {archive} to the card root. Keep other startup scripts intact.\n'
        f'For later updates copy only {archive}. Remove {handoff} to disable Retroflux Boot.'
    )
readme = f'Retroflux Boot {version} ({family})\n{instructions}\n'
if family != 'miyoo':
    readme += f'Upgrading from a build with the old frontend name? Copy both {handoff} and {archive} from this ZIP.\n'
    readme += 'Boot the device. The first install is silent.\n'
readme += '\n' + (root / 'LICENSE').read_text()
readme += '\nInter Tight\n' + (root.parent / 'retroflux/crates/retroflux-ui/fonts/OFL.txt').read_text()

out = checked(Path(os.getenv('DIST_DIR', root / 'dist')))
out.mkdir(parents=True, exist_ok=True)
target = checked(out / f'retroflux-boot-{version}-{family}.zip')
with tempfile.TemporaryDirectory(dir=out) as tmp:
    release = Path(tmp) / target.name
    with zipfile.ZipFile(release, 'w') as z:
        z.write(card / handoff, handoff)
        z.write(work / archive, archive)
        z.writestr('README.txt', readme)
    release.replace(target)
print(target)
PY
