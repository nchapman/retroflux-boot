#!/bin/sh
# Deploy to an existing local card root without deleting old or unrelated files.
set -eu

if [ "$#" -lt 3 ] || [ "$#" -gt 4 ] || [ "$2" != --path ] || [ -z "$3" ]; then
	echo 'usage: tools/deploy.sh FAMILY --path CARD_ROOT [PAYLOAD_DIR]' >&2
	exit 2
fi
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd -P)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
family=$1
card=$3
shift 3
sh "$root/tools/package.sh" --stage "$work/card" "$family" "$@"

# Check the whole write set before changing the card. Absolute paths also
# prevent rsync interpreting a colon in a local directory as a remote host.
python3 - "$work/card" "$card" "$family" <<'PY'
from pathlib import Path
import subprocess
import sys

stage, card = (Path(p).absolute() for p in sys.argv[1:3])
for path in (*reversed(card.parents), card):
    if path.is_symlink() or not path.is_dir():
        sys.exit(f'expected a real directory: {path}')
if card.samefile('/'):
    sys.exit('refusing to deploy to /')
if sys.argv[3] == 'miyoo' and any(card.iterdir()):
    sys.exit('Miyoo simulation requires an empty scratch directory; refusing to replace any card files')
for src in stage.rglob('*'):
    dst = card / src.relative_to(stage)
    matches = dst.is_dir if src.is_dir() else dst.is_file
    if dst.is_symlink() or (dst.exists() and not matches()):
        sys.exit(f'unsafe deployment destination: {dst}')
subprocess.run(['rsync', '-rc', '--executability', '--', f'{stage}/', f'{card}/'], check=True)
PY
