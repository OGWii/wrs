"""Verify ANSND cold startup from Dolphin's DSP LLE IFX capture."""

import struct
from pathlib import Path


def _events(path: Path):
    with path.open("rb") as capture:
        header = capture.read(24)
        endian = {b"\xd4\xc3\xb2\xa1": "<", b"\xa1\xb2\xc3\xd4": ">"}.get(header[:4])
        if len(header) != 24 or endian is None:
            raise ValueError("invalid DSP capture header")
        if struct.unpack(endian + "HHiIII", header[4:]) != (2, 4, 0, 0, 65535, 147):
            raise ValueError("unexpected Dolphin DSP capture format")

        while record := capture.read(16):
            if len(record) != 16:
                raise ValueError("truncated DSP capture record header")
            _, usec, stored, original = struct.unpack(endian + "IIII", record)
            if not 0 < stored == original <= 65535 or usec >= 1_000_000:
                raise ValueError("invalid or truncated DSP capture record")
            payload = capture.read(stored)
            if len(payload) != stored:
                raise ValueError("truncated DSP capture payload")
            if payload[0] == 0 and stored == 6:
                _, read, address, value = struct.unpack(endian + "BBHH", payload)
                if read not in (0, 1):
                    raise ValueError("invalid DSP IFX access type")
                yield read, address & 0xFF, value
            elif payload[0] == 1 and stored >= 11:
                _, _, _, length = struct.unpack_from(endian + "HIHH", payload, 1)
                if stored != 11 + length:
                    raise ValueError("invalid DSP DMA record length")
            else:
                raise ValueError("unknown DSP capture record type or size")


def verify_dsp_startup(
    path: Path, *, work: int, banks: tuple[int, int], attachments: int
) -> dict:
    """Check each INIT, its five acknowledged words, and the RESTART IRQ."""
    if len(banks) != 2 or attachments < 1 or not all(
        0 < address < 0x80000000 and address % 32 == 0 for address in (work, *banks)
    ):
        raise ValueError("invalid independent ANSND layout or attachment count")
    expected = (0xFACE3333, work, *banks, 0xFACE4444)
    # Reading the mailbox low half consumes the word. The preceding high
    # half includes bit 31 (busy), independent of the original address.
    expected_busy = [word | 0x80000000 for word in expected]
    pending = None
    consumed = None
    incoming_high = None
    outgoing_high = None
    completed = []

    for read, register, value in _events(path):
        if read:
            if consumed is not None and register == 0xFE:
                incoming_high = value
            elif consumed is not None and register == 0xFF:
                if incoming_high is None or not incoming_high & 0x8000:
                    raise ValueError("DSP consumed startup mail without a busy high half")
                word = (incoming_high << 16) | value
                incoming_high = None
                index = len(consumed)
                if index >= len(expected_busy) or word != expected_busy[index]:
                    raise ValueError(f"unexpected DSP startup word {index + 1}: {word:#010x}")
                consumed.append(word)
        elif register == 0xFC:
            outgoing_high = value
        elif register == 0xFD:
            if outgoing_high == 0xDCD1 and (value == 0 or consumed is not None):
                if pending is not None:
                    raise ValueError("DSP replaced startup reply before the interrupt")
                pending = value
            outgoing_high = None
        elif register == 0xFB and value == 1 and pending is not None:
            if pending == 0 and consumed is None:
                incoming_high = None
                consumed = []
            elif pending == 4 and consumed == expected_busy:
                completed.append({
                    "busy_mailbox_words": [f"{word:#010x}" for word in consumed],
                    "restart_irq": True,
                })
                consumed = None
            else:
                raise ValueError(f"unexpected DSP startup interrupt: {pending:#06x}")
            pending = None

    if pending is not None or consumed is not None or len(completed) != attachments:
        raise ValueError(
            f"expected {attachments} complete DSP startup handshakes; observed {len(completed)}"
        )
    return {"attachments": completed, "expected_mail_words": [f"{w:#010x}" for w in expected]}
