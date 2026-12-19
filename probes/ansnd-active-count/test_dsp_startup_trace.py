"""Verify trace framing and startup-order rejection without an emulator."""

import io
import struct
import unittest

from dsp_startup_trace import verify_dsp_startup


WORDS = (0xFACE3333, 0x4000, 0x6000, 0x63C0, 0xFACE4444)


class Capture:
    def __init__(self, data):
        self.data = data

    def open(self, mode):
        if mode != "rb":
            raise ValueError("expected binary capture mode")
        return io.BytesIO(self.data)


def sample(endian, words=WORDS, response=4):
    def access(read, register, value):
        return struct.pack(endian + "IIIIBBHH", 0, 0, 6, 6, 0, read, register, value)

    def irq(reply):
        return b"".join((access(0, 0xFFFC, 0xDCD1), access(0, 0xFFFD, reply), access(0, 0xFFFB, 1)))

    header = struct.pack(endian + "IHHIIII", 0xA1B2C3D4, 2, 4, 0, 0, 65535, 147)
    mail = b"".join(
        access(1, 0xFFFE, 0)
        + access(1, 0xFFFE, (word >> 16) | 0x8000)
        + access(1, 0xFFFF, word & 0xFFFF)
        for word in words
    )
    return header + irq(0) + mail + irq(response)


class VerifyDspStartupTests(unittest.TestCase):
    def check(self, data, attachments=1):
        return verify_dsp_startup(
            Capture(data), work=0x4000, banks=(0x6000, 0x63C0), attachments=attachments
        )

    def test_accepts_both_byte_orders_and_busy_words(self):
        for endian in ("<", ">"):
            with self.subTest(endian=endian):
                actual = self.check(sample(endian))
                self.assertEqual(actual["expected_mail_words"], [f"{w:#010x}" for w in WORDS])
                self.assertEqual(actual["attachments"], [{
                    "busy_mailbox_words": [f"{w | 0x80000000:#010x}" for w in WORDS],
                    "restart_irq": True,
                }])

    def test_rejects_malformed_or_wrong_handshakes(self):
        for endian in ("<", ">"):
            good = sample(endian)
            cases = {
                "header": (good[:23], 1),
                "record header": (good + b"\x00", 1),
                "record payload": (good[:-1], 1),
                "missing handshake": (good[:24], 1),
                "missing restart": (sample(endian, WORDS[:-1]), 1),
                "reversed words": (sample(endian, reversed(WORDS)), 1),
                "wrong reply": (sample(endian, response=2), 1),
                "wrong count": (good, 2),
            }
            for case, (data, count) in cases.items():
                with self.subTest(endian=endian, case=case), self.assertRaises(ValueError):
                    self.check(data, attachments=count)


if __name__ == "__main__":
    unittest.main()
