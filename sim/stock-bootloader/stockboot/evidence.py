"""Locate the private flash capture without reading it."""
from dataclasses import dataclass
import os
from pathlib import Path
from typing import Mapping

RELATIVE_IMAGE = Path('analysis/v21-rollback/current-flash-read1.bin')

@dataclass(frozen=True)
class Found:
    path: Path

@dataclass(frozen=True)
class Absent:
    pass

@dataclass(frozen=True)
class Misconfigured:
    msg: str


def locate(package_dir: Path, environ: Mapping[str, str] | None = None):
    """Resolve overrides first, then search ancestors through the repository root."""
    env = os.environ if environ is None else environ
    direct = env.get('AP3H_STOCK_FLASH')
    if direct:
        path = Path(direct)
        return Found(path) if path.is_file() else Misconfigured('AP3H_STOCK_FLASH is not a file')
    root = env.get('AP3H_EVIDENCE_DIR')
    if root:
        path = Path(root)
        if not path.is_dir():
            return Misconfigured('AP3H_EVIDENCE_DIR is not a directory')
        image = path / RELATIVE_IMAGE
        if not image.is_file():
            return Misconfigured('AP3H_EVIDENCE_DIR has no flash capture at ' + str(RELATIVE_IMAGE))
        return Found(image)
    if env.get('AP3H_EVIDENCE_SEARCH') == '0':
        return Absent()
    directory = Path(package_dir).resolve()
    for ancestor in (directory, *directory.parents):
        image = ancestor / '.evidence' / RELATIVE_IMAGE
        if image.is_file():
            return Found(image)
        if (ancestor / '.git').exists():
            break
    return Absent()
