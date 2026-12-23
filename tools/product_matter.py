#!/usr/bin/env python3
"""Wrap or verify a signed controller transfer for the simulator in a Matter OTA file.

The official CHIP tool writes and extracts the Matter container. An offline
receiver checks this simulator's exact header and the embedded signed transfer.
No ESP32 or physical controller accepts this application format.
"""

import argparse
import hashlib
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

from product_transfer import BOARDS, VERSION, receive, simulate


# CHIPVendorIdentifiers.hpp defines TestVendor4. PIDs are local to this simulator.
VENDOR = 0xFFF4
PRODUCTS = {"meb1": 0xC101, "mb5": 0xC102, "vb4": 0xC103, "za1": 0xC104}
MAGIC = 0x1BEEF11E
FIXED = struct.Struct("<IQI")
# The names in the format date from the first simulator and stay.
MARKER = b"RENODE-MCU\x00\x01"
PREFIX = struct.Struct("<12sIH")


def version_number():
    major, minor, patch = map(int, VERSION.split("."))
    return major * 1_000_000 + minor * 1_000 + patch


def version_string(board):
    return f"{VERSION}-renode-{board}"


def expected_tlv(board, body):
    """Canonical CHIP header for this profile, with no optional TLV fields."""

    def unsigned(tag, value):
        # Context-specific unsigned int, encoded in the smallest allowed width.
        index = next(i for i in range(4) if value < (1 << (8 << i)))
        return bytes([0x24 + index, tag]) + value.to_bytes(1 << index, "little")

    text = version_string(board).encode("ascii")
    return b"".join(
        [
            b"\x15",  # Anonymous structure.
            unsigned(0, VENDOR),
            unsigned(1, PRODUCTS[board]),
            unsigned(2, version_number()),
            bytes([0x2C, 3, len(text)]) + text,
            unsigned(4, len(body)),
            unsigned(8, 1),  # SHA-256.
            bytes([0x30, 9, 32]) + hashlib.sha256(body).digest(),
            b"\x18",
        ]
    )


def native_files(board, directory):
    return tuple(
        (directory / f"{board}.sim.{ext}").read_bytes()
        for ext in ("json", "sig", "bin")
    )


def frame(metadata, signature, transfer):
    return (
        PREFIX.pack(MARKER, len(metadata), len(signature))
        + metadata
        + signature
        + transfer
    )


def verify(board, ota, public_key, compare=None):
    """Return only the native bytes authenticated by the signed simulator manifest."""
    if len(ota) < FIXED.size:
        raise ValueError("truncated Matter header")
    magic, total, tlv_size = FIXED.unpack_from(ota)
    if magic != MAGIC or total != len(ota):
        raise ValueError("invalid Matter magic or size")
    start = FIXED.size + tlv_size
    body = ota[start:]
    if ota[FIXED.size : start] != expected_tlv(board, body):
        raise ValueError("wrong simulator header, model, version or SHA-256")
    if len(body) < PREFIX.size:
        raise ValueError("truncated simulator payload")
    marker, meta_len, sig_len = PREFIX.unpack_from(body)
    end_meta = PREFIX.size + meta_len
    end_sig = end_meta + sig_len
    if marker != MARKER or end_sig >= len(body) or not meta_len or not sig_len:
        raise ValueError("invalid simulator controller envelope")
    metadata, signature, transfer = (
        body[PREFIX.size : end_meta],
        body[end_meta:end_sig],
        body[end_sig:],
    )
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "manifest.sig"
        path.write_bytes(signature)
        image = receive(board, [transfer], metadata, path, public_key)
    if compare is not None and (metadata, signature, image) != native_files(
        board, compare
    ):
        raise ValueError("simulator OTA differs from native files")
    return image


def pack(board, directory, destination, public_key, chip_tool):
    """Use CHIP for both creation and an independent extraction round trip."""
    metadata, signature, transfer = native_files(board, directory)
    body = frame(metadata, signature, transfer)
    with tempfile.TemporaryDirectory() as work:
        payload = Path(work) / "renode-mcu.payload"
        output = Path(work) / "renode-mcu.ota"
        extracted = Path(work) / "extracted.payload"
        payload.write_bytes(body)
        tool = [sys.executable, "-B", chip_tool]
        subprocess.run(
            [
                *tool,
                "create",
                "-v",
                hex(VENDOR),
                "-p",
                hex(PRODUCTS[board]),
                "-vn",
                str(version_number()),
                "-vs",
                version_string(board),
                "-da",
                "sha256",
                payload,
                output,
            ],
            check=True,
        )
        subprocess.run([*tool, "extract", output, extracted], check=True)
        if extracted.read_bytes() != body:
            raise ValueError("CHIP extraction differs from input")
        ota = output.read_bytes()
        verify(board, ota, public_key, compare=directory)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open("xb") as stream:
        stream.write(ota)
    return transfer


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    for action in ("pack", "verify"):
        command = sub.add_parser(action)
        command.add_argument("board", choices=BOARDS)
        command.add_argument("ota", type=Path)
        command.add_argument("--public-key", required=True, type=Path)
        command.add_argument(
            "--native",
            required=action == "pack",
            type=Path,
            help="directory with signed *.sim.* files",
        )
        if action == "pack":
            command.add_argument(
                "--chip-tool",
                required=True,
                type=Path,
                help="CHIP src/app/ota_image_tool.py",
            )
        else:
            command.add_argument("--simulate", action="store_true")
    args = parser.parse_args()
    if args.action == "pack":
        image = pack(args.board, args.native, args.ota, args.public_key, args.chip_tool)
    else:
        image = verify(args.board, args.ota.read_bytes(), args.public_key, args.native)
    print(
        f"{version_string(args.board)} verified Matter simulator transfer SHA-256 {hashlib.sha256(image).hexdigest()}",
        flush=True,
    )
    if args.action == "verify" and args.simulate:
        simulate(args.board, image)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError, struct.error) as error:
        raise SystemExit(str(error)) from error
