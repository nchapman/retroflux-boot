#!/bin/sh
# Inspect release and deployment contents. Never run the composed boot scripts.
set -eu

root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd -P)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
payload="$work/handheld build"
export RETROFLUX_BT="$work/stub bt"
printf 'stub bt\n' >"$RETROFLUX_BT"
export SHUI="$work/stub shui" DIST_DIR="$work/releases" VERSION=1.2.3-test
mkdir -p "$payload/lib/plugins" "$payload/sdk-unused"
printf 'stub shui\n' >"$SHUI"
printf '#!/bin/sh\nprintf "%%s\\n" "$@"\n' >"$payload/retroflux-handheld"
printf 'stub library\n' >"$payload/lib/plugins/test.so"
ln -s "$work" "$payload/sdk-unused/cache"
sh "$root/tools/compose.sh" "$work/composed" >/dev/null

for family in tg5040 rg35xxplus; do
	card="$work/card $family"
	mkdir -p "$card/Saves"
	echo keep >"$card/Saves/game"
	# Exercise both version inputs and argument quoting through the public tasks.
	if [ "$family" = tg5040 ]; then
		env VERSION=ignored mise -C "$root" run package "$family" "$payload" --version "$VERSION"
	else
		mise -C "$root" run package -- "$family" "$payload"
	fi
	mise -C "$root" run deploy -- "$family" --path "$card" "$payload"
	python3 - "$root" "$work" "$family" "$card" <<'PY'
import io
import os
from pathlib import Path
import stat
import sys
import tarfile
import zipfile

root, work, family, card = sys.argv[1:]
boot = (Path(work) / 'composed' / f'boot-{family}.sh').read_bytes()
handoff = 'System/starts/retroflux.sh' if family == 'tg5040' else 'dmenu.bin'
expected = {
    'PLATFORM': (family + '\n').encode(), 'VERSION': b'1.2.3-test\n',
    'boot.sh': boot, 'launch.sh': (Path(root) / 'payload/launch.sh').read_bytes(),
    'shui': b'stub shui\n', 'lib/plugins/test.so': b'stub library\n',
    'retroflux-handheld': (Path(work) / 'handheld build/retroflux-handheld').read_bytes(),
}
if family == 'tg5040':
    expected['retroflux-bt'] = b'stub bt\n'
    expected['retroflux-device'] = (Path(work) / 'composed/retroflux-device-brick').read_bytes()
expected[Path(handoff).name] = boot
release = Path(os.environ['DIST_DIR']) / f'retroflux-boot-1.2.3-test-{family}.zip'
with zipfile.ZipFile(release) as z:
    assert sorted(z.namelist()) == sorted([handoff, 'Retroflux.tar.gz', 'README.txt'])
    assert not any(stat.S_ISLNK(i.external_attr >> 16) for i in z.infolist())
    assert z.getinfo(handoff).external_attr >> 16 & 0o111
    assert z.read(handoff) == boot
    instructions = z.read('README.txt')
    assert instructions.startswith(b'Retroflux Boot 1.2.3-test ')
    assert b'Retroflux.tar.gz' in instructions and handoff.encode() in instructions
    with tarfile.open(fileobj=io.BytesIO(z.read('Retroflux.tar.gz')), mode='r:gz') as tar:
        assert sorted(tar.getnames()) == sorted([*expected, 'lib', 'lib/plugins'])
        for item in tar:
            if item.name in expected:
                assert item.isfile() and tar.extractfile(item).read() == expected[item.name]
                if item.name not in ('PLATFORM', 'VERSION', 'lib/plugins/test.so'):
                    assert item.mode & 0o111
            else:
                assert item.isdir()

files = {handoff: boot, 'Saves/game': b'keep\n'}
files.update({f'.retroflux/{family}/{name}': data for name, data in expected.items()})
card = Path(card)
assert not any(p.is_symlink() for p in card.rglob('*'))
assert {str(p.relative_to(card)): p.read_bytes() for p in card.rglob('*') if p.is_file()} == files
PY
	# The composed boot tests exercise launch.sh inside Bubblewrap.
done

refuse() {
	if "$@" >"$work/output" 2>&1; then
		echo "unexpected success: $*" >&2
		exit 1
	fi
}

package=$root/tools/package.sh
deploy=$root/tools/deploy.sh
refuse mise -C "$root" run deploy tg5040 "$payload"
refuse sh "$package" ../tg5040 "$payload"
ln -s "$payload" "$work/link"
refuse sh "$package" tg5040 "$work/link/"
ln -s "$work" "$payload/lib/plugins/loop"
refuse sh "$package" tg5040 "$payload"
mv "$payload/lib" "$work/unused-lib"
sh "$package" tg5040 "$payload" >/dev/null
ln -s "$work/unused-lib" "$payload/lib"
refuse sh "$package" tg5040 "$payload"
unlink "$payload/lib"
ln -s "$SHUI" "$work/linked-shui"
refuse env SHUI="$work/linked-shui" sh "$package" tg5040 "$payload"
refuse env VERSION=../bad sh "$package" tg5040 "$payload"
mkdir "$work/outside" "$work/unsafe"
ln -s "$work/outside" "$work/unsafe/System"
refuse sh "$deploy" tg5040 --path "$work/unsafe" "$payload"
[ ! -e "$work/unsafe/.retroflux" ]
[ ! -e "$work/outside/starts" ]
refuse sh "$deploy" tg5040 --path "$work/unsafe/System" "$payload"
echo keep >"$work/outside/file"
ln -s "$work/outside/file" "$work/unsafe/dmenu.bin"
refuse sh "$deploy" rg35xxplus --path "$work/unsafe" "$payload"
[ "$(cat "$work/outside/file")" = keep ]
refuse env DIST_DIR="$work/unsafe/System" sh "$package" tg5040 "$payload"
mv "$payload/retroflux-handheld" "$work/frontend"
refuse sh "$package" tg5040 "$payload"
ln -s "$work/frontend" "$payload/retroflux-handheld"
refuse sh "$package" tg5040 "$payload"
# The Mini targets ARMv7, not the Brick's launcher or shui. Its recurring
# runtime path would collide with existing systems, even on a hidden-only card.
mkdir "$work/mini build" "$work/mini scratch"
refuse sh "$package" miyoo "$payload"
printf 'mini binary\n' >"$work/mini build/retroflux-miyoo"
export SHUI="$work/no-shui"
mise -C "$root" run package -- miyoo "$work/mini build"
mise -C "$root" run deploy -- miyoo --path "$work/mini scratch" "$work/mini build"
python3 - "$work" <<'PY'
import io
from pathlib import Path
import sys
import tarfile
import zipfile

work = Path(sys.argv[1])
card = work / 'mini scratch'
handoff = '.tmp_update/runtime.sh'
boot = (work / 'composed/boot-miyoo.sh').read_bytes()
with zipfile.ZipFile(work / 'releases/retroflux-boot-1.2.3-test-miyoo.zip') as z:
    assert set(z.namelist()) == {handoff, 'Retroflux.tar.gz', 'README.txt'}
    assert b'Do not install' in z.read('README.txt')
    assert z.read(handoff) == boot == (card / handoff).read_bytes()
    with tarfile.open(fileobj=io.BytesIO(z.read('Retroflux.tar.gz')), mode='r:gz') as tar:
        assert set(tar.getnames()) == {'boot.sh', 'runtime.sh', 'launch.sh', 'retroflux-miyoo', 'PLATFORM', 'VERSION'}
        assert tar.extractfile('retroflux-miyoo').read() == b'mini binary\n'
        for item in tar:
            assert tar.extractfile(item).read() == (card / '.retroflux/miyoo' / item.name).read_bytes()
PY
mkdir -p "$work/onion/.tmp_update"
echo preserve >"$work/onion/.tmp_update/runtime.sh"
refuse sh "$deploy" miyoo --path "$work/onion" "$work/mini build"
[ "$(cat "$work/onion/.tmp_update/runtime.sh")" = preserve ]
[ ! -e "$work/onion/.retroflux" ]
echo 'package and deploy tests passed'
