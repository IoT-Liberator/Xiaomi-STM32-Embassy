#!/usr/bin/env python3
"""Build a native simulator transfer or verify one with its detached signature.

The four layouts have no shared signature field. Leave the uploaded bytes
unchanged and bind the model, version and exact transfer in a sidecar.
Verification and reception take place on the host. No writer is invoked.
"""

import argparse
import hashlib
import json
import re
import struct
import subprocess
import tempfile
import tomllib
import zlib
from dataclasses import dataclass
from functools import reduce
from operator import xor
from pathlib import Path


MCU = Path(__file__).resolve().parents[1] / "mcu"
VERSION = tomllib.loads((MCU / "Cargo.toml").read_text())["workspace"]["package"][
    "version"
]


@dataclass(frozen=True)
class Profile:
    model: str
    base: int
    ram_kib: int
    padded_length: int | None


BOARDS = {
    "meb1": Profile("zhimi.airp.meb1", 0x08008000, 256, None),
    "mb5": Profile("zhimi.airp.mb5", 0x08008000, 48, 227324),
    "vb4": Profile("zhimi.airp.vb4", 0x08008000, 48, 227324),
    "za1": Profile("zhimi.airpurifier.za1", 0x08002000, 64, 236689),
}


def crc(data):
    # The controller transfer CRC starts at zero and has no final XOR.
    return zlib.crc32(data, 0xFFFFFFFF) ^ 0xFFFFFFFF


def payload(board, image):
    profile = BOARDS[board]
    if len(image) < 12 or crc(image[:-4]) != int.from_bytes(image[-4:], "little"):
        raise ValueError("invalid transfer CRC or truncated transfer")
    if profile.padded_length is None:
        checksum, length = struct.unpack_from("<II", image)
        body = image[8:-4]
        if len(body) != length or not 8 <= length <= 0x38000 or checksum != crc(body):
            raise ValueError("invalid Elite transfer")
    else:
        body = image[:-6]
        if len(body) != profile.padded_length:
            raise ValueError("invalid padded transfer length")
        if image[-6:-4] != bytes([sum(body) % 256, reduce(xor, body)]):
            raise ValueError("invalid sum or XOR")
    sp, pc = struct.unpack_from("<II", body)
    if sp % 8 or not 0x20000000 < sp <= 0x20000000 + profile.ram_kib * 1024:
        raise ValueError("invalid initial stack pointer")
    if not pc & 1 or not profile.base + 8 <= pc - 1 < profile.base + len(body):
        raise ValueError("invalid reset entry")
    return body


def manifest(board, image, key_id):
    """Canonical JSON including a single trailing LF, ready for detached signing."""
    if not re.fullmatch(r"[a-f0-9]{12}", key_id):
        raise ValueError("expected a 12-digit lowercase hex key ID")
    body = payload(board, image)
    profile = BOARDS[board]
    fields = {
        "format": "iot-liberator-mcu-transfer-v1",
        "target": "renode",
        "board": board,
        "model": profile.model,
        "version": VERSION,
        "key_id": key_id,
        "algorithm": "ECDSA-P256-SHA256-DER",
        "transfer_bytes": len(image),
        "transfer_sha256": hashlib.sha256(image).hexdigest(),
        "payload_bytes": len(body),
        "payload_sha256": hashlib.sha256(body).hexdigest(),
        "vector_offset": 8 if profile.padded_length is None else 0,
        "vector_address": profile.base,
    }
    return (json.dumps(fields, sort_keys=True, separators=(",", ":")) + "\n").encode()


def pack(board, directory, key_id):
    # xtask reads PURIFIER_MODEL from the linked ELF. This matters because
    # mb5 and vb4 have the same envelope and cannot be told apart by length.
    directory.mkdir(parents=True, exist_ok=True)
    path = directory.resolve() / f"{board}.sim.bin"
    subprocess.run(
        ["cargo", "xtask", "pack", "--locked", "--board", board, "--out", path],
        check=True,
        cwd=MCU,
    )
    path.with_suffix(".json").write_bytes(manifest(board, path.read_bytes(), key_id))
    return path


def fingerprint(public_key):
    # DER SPKI prefix for id-ecPublicKey + prime256v1, uncompressed point.
    prefix = bytes.fromhex("3059301306072a8648ce3d020106082a8648ce3d03010703420004")
    spki = subprocess.check_output(
        ["openssl", "pkey", "-pubin", "-in", public_key, "-outform", "DER"]
    )
    if not spki.startswith(prefix) or len(spki) != len(prefix) + 64:
        raise ValueError("expected an uncompressed P-256 public key")
    return hashlib.sha256(spki[len(prefix) :]).hexdigest()[:12]


def receive(board, chunks, metadata, signature, public_key):
    """Verify using the caller's trusted public key before returning transfer bytes."""
    key_id = fingerprint(public_key)
    result = subprocess.run(
        ["openssl", "dgst", "-sha256", "-verify", public_key, "-signature", signature],
        input=metadata,
        capture_output=True,
    )
    if result.returncode:
        raise ValueError("invalid manifest signature")
    image = b"".join(chunks)
    if metadata != manifest(board, image, key_id):
        raise ValueError("wrong board, version, key ID or transfer")
    return image


def simulate(board, image, simulator="renode"):
    # Pass a snapshot of the verified bytes, never reopen the caller's path.
    with tempfile.TemporaryDirectory() as work:
        transfer = Path(work) / f"{board}.sim.bin"
        transfer.write_bytes(image)
        subprocess.run(
            [
                "cargo",
                "xtask",
                "sim",
                "--locked",
                "--board",
                board,
                "--transfer",
                transfer,
                *(["--cortexsim"] if simulator == "cortexsim" else []),
            ],
            check=True,
            cwd=MCU,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    for name in ("pack", "verify"):
        command = sub.add_parser(name)
        command.add_argument("board", choices=BOARDS)
        command.add_argument("directory", type=Path)
        if name == "pack":
            command.add_argument("--key-id", required=True)
        else:
            command.add_argument("--public-key", required=True, type=Path)
            command.add_argument("--simulate", action="store_true")
    args = parser.parse_args()
    if args.action == "pack":
        path = pack(args.board, args.directory, args.key_id)
        print(f"{path.with_suffix('.json')} ready for detached signing")
        return
    path = args.directory / f"{args.board}.sim.bin"
    with path.open("rb") as stream:
        image = receive(
            args.board,
            iter(lambda: stream.read(4096), b""),
            path.with_suffix(".json").read_bytes(),
            path.with_suffix(".sig"),
            args.public_key,
        )
    digest = hashlib.sha256(payload(args.board, image)).hexdigest()
    print(
        f"{args.board} {VERSION} verified simulator payload SHA-256 {digest}",
        flush=True,
    )
    if args.simulate:
        simulate(args.board, image)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
