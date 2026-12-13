"""Check project files against windows in a private capture without displaying them."""
from pathlib import Path
import os
import re
import subprocess
import sys

PACKAGE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PACKAGE))
# Documents written from this package's results are checked with it.
EXTRA = [PACKAGE.parents[1] / 'docs' / 'rust-rewrite' / name
         for name in ('STOCK_BOOTLOADER.md', 'END_TO_END_SIMULATION.md')]
# So are the stand-in images' sources and the end-to-end simulation, which are written from those documents.
EXTRA_TREES = [PACKAGE.parent / 'standin', PACKAGE.parent / 'e2e']
from stockboot.evidence import Absent, Found, Misconfigured, locate


def check(image_path):
    image = image_path.read_bytes()
    windows = {image[i:i + 12] for i in range(len(image) - 11)
               if len(set(image[i:i + 12])) > 2}
    env = dict(os.environ, GIT_CONFIG_GLOBAL='/dev/null', GIT_CONFIG_NOSYSTEM='1')
    files = subprocess.check_output(
        ['git', '-c', 'core.excludesfile=/dev/null', 'ls-files', '-z',
         '--cached', '--others', '--exclude-standard', '--', '.'],
        cwd=PACKAGE, env=env).split(b'\0')
    hits = []
    paths = [PACKAGE / os.fsdecode(entry) for entry in files if entry]
    paths += [doc for doc in EXTRA if doc.is_file()]
    for tree in EXTRA_TREES:
        listed = subprocess.check_output(
            ['git', '-c', 'core.excludesfile=/dev/null', 'ls-files', '-z',
             '--cached', '--others', '--exclude-standard', '--', '.'], cwd=tree, env=env).split(b'\0')
        paths += [tree / os.fsdecode(entry) for entry in listed if entry]
    for path in paths:
        if not path.is_file():
            continue
        data = path.read_bytes()
        name = os.path.relpath(path, PACKAGE)
        hits.extend((name, i) for i in range(len(data) - 11) if data[i:i + 12] in windows)
        try:
            text = data.decode('utf-8')
        except UnicodeDecodeError:
            continue
        # Hex-pair sequences only: preserve offsets and never display values.
        for match in re.finditer(r'(?<![0-9a-fA-F])(?:[0-9a-fA-F]{2}[\s,;:]+){5,}[0-9a-fA-F]{2}(?![0-9a-fA-F])', text):
            pairs = re.findall(r'[0-9a-fA-F]{2}', match.group())
            if bytes.fromhex(''.join(pairs)) in image:
                hits.append((name, len(text[:match.start()].encode())))
    return hits


def main():
    result = locate(PACKAGE)
    if isinstance(result, Misconfigured):
        print('misconfigured: ' + result.msg, file=sys.stderr)
        return 2
    if isinstance(result, Absent):
        print('SKIP: private evidence bundle absent')
        return 0
    hits = check(result.path)
    for name, offset in hits:
        print(f'{name}:{offset}')
    print(f'{len(hits)} matching windows or token runs')
    return bool(hits)

if __name__ == '__main__':
    sys.exit(main())
