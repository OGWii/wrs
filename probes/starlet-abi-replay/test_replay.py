"""Assertions for the SDK controller decoder linked behind a synthetic C ABI."""
# SPDX-License-Identifier: Zlib

import argparse
from pathlib import Path
import sys
import tempfile
import unittest

from arm_replay import ArmReplay

# The third record has wireless-status 0x22; the second and fourth are absent.
REPORT = bytes.fromhex(
    "21 10 01 10 80 81 82 83 11 12 00 00 00 00 00 00 00 00 00 "
    "22 02 00 91 92 93 94 99 aa 00 00 00 00 00 00 00 00 00"
)
INITIAL = b"\xa5" * 32
PUBLISHED = bytes.fromhex("12 00 30 05 00 00 00 25") + INITIAL[8:]


class ReplayTests(unittest.TestCase):
    def setUp(self):
        self.arm = ArmReplay(ELF)
        self.src = self.arm.address("probe_input")
        self.mailbox = self.arm.address("probe_mailbox")
        self.assertEqual(self.src % 32, 0)
        self.assertEqual(self.mailbox % 32, 0)
        self.arm.write(self.src, bytes(96))
        self.arm.write(self.mailbox, INITIAL)

    def replay(self, length, offset, report, span, accepted):
        events = []

        def invalidate(cpu, regs):
            self.assertEqual(regs[:2], span)
            self.assertEqual(cpu.read(self.mailbox, 32), INITIAL)
            self.assertEqual(cpu.read(self.src + offset, 37), bytes(37))
            # Model visibility at the hook to detect reading before invalidation.
            cpu.write(self.src + offset, report)
            events.append("invalidate")

        def flush(cpu, regs):
            self.assertEqual(regs[:2], (self.mailbox, 32))
            self.assertEqual(cpu.read(self.mailbox, 32), PUBLISHED)
            events.append("flush")

        expected = (["invalidate"] if span else []) + (["flush"] if accepted else [])

        def requeue(cpu, _):
            self.assertEqual(events, expected)
            self.assertEqual(cpu.read(self.mailbox, 32), PUBLISHED if accepted else INITIAL)
            events.append("requeue")

        result = self.arm.run(
            "probe_complete", length, offset,
            hooks={"probe_invalidate": invalidate, "probe_flush": flush, "probe_requeue": requeue},
        )
        self.assertEqual(events, expected + ["requeue"])
        self.assertEqual(result, 0 if accepted else 0xFFFFFFFF)
        self.assertEqual(self.arm.read(self.mailbox, 32), PUBLISHED if accepted else INITIAL)

    def test_native_big_endian_publish(self):
        self.replay(37, 0, REPORT, (self.src, 64), True)

    def test_unaligned_input_spans_three_lines(self):
        self.replay(37, 31, REPORT, (self.src, 96), True)

    def test_last_valid_offset(self):
        self.replay(37, 59, REPORT, (self.src + 32, 64), True)

    def test_reject_truncated_completion(self):
        self.replay(36, 0, REPORT, None, False)

    def test_reject_oversize_completion(self):
        self.replay(38, 0, REPORT, None, False)

    def test_reject_failed_completion(self):
        self.replay(-1, 0, REPORT, None, False)

    def test_out_of_buffer_offset(self):
        self.replay(37, 60, REPORT, None, False)

    def test_unsigned_offset_does_not_wrap(self):
        self.replay(37, 0xFFFFFFFF, REPORT, None, False)

    def test_bad_report_id_does_not_publish(self):
        self.replay(37, 0, b"\x00" + REPORT[1:], (self.src, 64), False)

    def test_missing_hook_is_a_fault(self):
        with self.assertRaisesRegex(RuntimeError, "faulted"):
            self.arm.run("probe_complete", -1, 0)

    def test_rejects_data_symbol_as_function(self):
        with self.assertRaisesRegex(ValueError, "not an ARM-state code symbol"):
            self.arm.run("probe_mailbox")

    def test_instruction_budget(self):
        with self.assertRaisesRegex(RuntimeError, "within budget"):
            self.arm.run("probe_complete", -1, 0, steps=1)

    def test_rejects_wrong_elf_byte_order(self):
        data = bytearray(ELF.read_bytes())
        data[5] = 1  # Mark ELF encoding little-endian before loader validation.
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "wrong-endian.elf")
            path.write_bytes(data)
            with self.assertRaisesRegex(ValueError, "big-endian"):
                ArmReplay(path)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("elf", type=Path)
    ELF = cli.parse_args().elf
    unittest.main(argv=[sys.argv[0]], verbosity=2)
