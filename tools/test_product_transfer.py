#!/usr/bin/env python3
"""Exercise the simulator transport with an ephemeral, local P-256 test key."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import product_matter as matter
from product_transfer import BOARDS, fingerprint, pack, receive, simulate


def ephemeral_key(directory, name):
    key, public = directory / name, directory / (name + ".pub")
    subprocess.run(
        [
            "openssl",
            "genpkey",
            "-algorithm",
            "EC",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-out",
            key,
        ],
        check=True,
    )
    subprocess.run(
        ["openssl", "pkey", "-in", key, "-pubout", "-out", public], check=True
    )
    return key, public


class ProductTransfer(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        work = Path(temp.name)
        key, cls.public = ephemeral_key(work, "test")
        _, cls.unrelated = ephemeral_key(work, "unrelated")
        cls.inputs = {}
        for board in BOARDS:
            binary = pack(board, work, fingerprint(cls.public))
            metadata = binary.with_suffix(".json")
            signature = binary.with_suffix(".sig")
            subprocess.run(
                [
                    "openssl",
                    "dgst",
                    "-sha256",
                    "-sign",
                    key,
                    "-out",
                    signature,
                    metadata,
                ],
                check=True,
            )
            cls.inputs[board] = binary.read_bytes(), metadata.read_bytes(), signature

    def test_fragmented_transfer(self):
        for board, (data, metadata, signature) in self.inputs.items():
            with self.subTest(board=board):
                fragments = (data[i : i + 137] for i in range(0, len(data), 137))
                received = receive(board, fragments, metadata, signature, self.public)
                self.assertEqual(received, data)
                # 1: Renode; cortexsim: the same scenarios on CortexSim.
                if (simulator := os.environ.get("SIMULATE_PRODUCTS")) == "1":
                    simulate(board, received)
                elif simulator == "cortexsim":
                    simulate(board, received, simulator)
                else:
                    self.assertIsNone(simulator, "unknown simulator")

    def test_truncated_or_damaged_transfer(self):
        for board, (data, metadata, signature) in self.inputs.items():
            with self.subTest(board=board):
                for broken in (
                    data[:-1],
                    data[:32] + bytes([data[32] ^ 1]) + data[33:],
                ):
                    with self.assertRaisesRegex(ValueError, "CRC"):
                        receive(board, [broken], metadata, signature, self.public)

    def test_different_signer_or_changed_manifest(self):
        data, metadata, signature = self.inputs["meb1"]
        for message, key in [
            (metadata, self.unrelated),
            (metadata.rstrip(), self.public),
        ]:
            with self.assertRaisesRegex(ValueError, "signature"):
                receive("meb1", [data], message, signature, key)

    def test_shared_layout_is_not_shared_identity(self):
        data, metadata, signature = self.inputs["mb5"]
        with self.assertRaisesRegex(ValueError, "wrong board"):
            receive("vb4", [data], metadata, signature, self.public)
        with self.assertRaisesRegex(ValueError, "wrong board"):
            receive("mb5", [self.inputs["vb4"][0]], metadata, signature, self.public)

    @staticmethod
    def simulator_ota(board, body):
        tlv = matter.expected_tlv(board, body)
        total = matter.FIXED.size + len(tlv) + len(body)
        return matter.FIXED.pack(matter.MAGIC, total, len(tlv)) + tlv + body

    def test_matter_simulator_transfers(self):
        for board, (data, metadata, signature) in self.inputs.items():
            with self.subTest(board=board):
                body = matter.frame(metadata, signature.read_bytes(), data)
                ota = self.simulator_ota(board, body)
                self.assertEqual(
                    matter.verify(board, ota, self.public, signature.parent), data
                )
                with self.assertRaisesRegex(ValueError, "magic or size"):
                    matter.verify(board, ota[:-1], self.public)
                with self.assertRaisesRegex(ValueError, "SHA-256"):
                    matter.verify(board, ota[:-1] + bytes([ota[-1] ^ 1]), self.public)
                if chip_tool := os.environ.get("CHIP_OTA_TOOL"):
                    target = signature.with_suffix(".ota")
                    matter.pack(
                        board, signature.parent, target, self.public, Path(chip_tool)
                    )
                    self.assertEqual(target.read_bytes(), ota)

    def test_matter_header_cannot_relabel_signed_controller(self):
        data, metadata, signature = self.inputs["mb5"]
        body = matter.frame(metadata, signature.read_bytes(), data)
        with self.assertRaisesRegex(ValueError, "wrong simulator header"):
            matter.verify("vb4", self.simulator_ota("mb5", body), self.public)
        with self.assertRaisesRegex(ValueError, "wrong board"):
            matter.verify("vb4", self.simulator_ota("vb4", body), self.public)
        with self.assertRaisesRegex(ValueError, "Renode controller envelope"):
            matter.verify(
                "mb5", self.simulator_ota("mb5", b"!" + body[1:]), self.public
            )
        changed = matter.frame(metadata.rstrip(), signature.read_bytes(), data)
        with self.assertRaisesRegex(ValueError, "signature"):
            matter.verify("mb5", self.simulator_ota("mb5", changed), self.public)


if __name__ == "__main__":
    unittest.main()
