#!/usr/bin/env python3
"""Read the retained ANSND PCM banks from private Dolphin."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import time


PROFILES = {"single": 0, "clip": 1, "order-a": 2, "order-b": 3, "gains": 4, "loop": 5, "loop-exit": 6, "adpcm": 7, "adpcm-end": 8, "adpcm-stream": 9, "adpcm-starve": 10, "adpcm-restart": 11, "adpcm-loop": 12, "adpcm-loop-exit": 13, "adpcm-half-rate": 14, "adpcm-half-rate-end": 15, "pcm-32k": 16, "pcm-96k": 17, "pcm-stereo": 18, "pcm-mono8": 19, "pcm-stereo8": 20, "pcm-delay": 21, "pcm-delay-long": 22, "pcm-pause": 23, "pcm-live-gain": 24}


def capture(args):
    valid_rates = ((24000, 48000) if args.profile == "single" else (32000,) if args.profile == "pcm-32k"
                   else (96000,) if args.profile == "pcm-96k"
                   else (24000,) if args.profile in ("adpcm-half-rate", "adpcm-half-rate-end") else (48000,))
    if args.source_rate not in valid_rates:
        if len(valid_rates) > 1:
            raise ValueError(f"{args.profile} profile requires a 24000 or 48000 Hz source")
        raise ValueError(f"{args.profile} profile requires a {valid_rates[0]} Hz source")
    is_exit = args.profile in ("loop-exit", "adpcm-loop-exit")
    is_adpcm_end = args.profile in ("adpcm-end", "adpcm-half-rate-end")
    is_adpcm_stream = args.profile == "adpcm-stream"
    is_adpcm_starve = args.profile == "adpcm-starve"
    is_adpcm_restart = args.profile == "adpcm-restart"
    is_adpcm_loop = args.profile == "adpcm-loop"
    is_long_delay = args.profile == "pcm-delay-long"
    is_pause = args.profile == "pcm-pause"
    is_live_gain = args.profile == "pcm-live-gain"
    bank_count = 6 if is_pause else 10 if is_adpcm_restart else 5 if is_exit or is_adpcm_starve or is_live_gain else 4 if is_adpcm_end or is_long_delay else 3
    meta_words = (13 if is_live_gain else 16 if is_pause else 22 if is_adpcm_restart else 17 if is_adpcm_starve else 14 if is_exit else
                  12 if is_adpcm_end else 11 if is_long_delay else 10 if is_adpcm_stream or is_adpcm_loop or args.profile == "pcm-delay" else 9)
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(args.support.resolve()))
    from dolphin_test_support import Debugger, LocalDebuggerEndpoint, write_dolphin_config

    run = args.run.resolve()
    run.mkdir(mode=0o700)
    rebuilt = run / "converted.dol"
    command = [str(args.converter.resolve())]
    if args.backend == "rust":
        command.append("elf-to-dol")
    subprocess.run([*command, str(args.elf.resolve()), str(rebuilt)], check=True, timeout=10,
                   capture_output=True)
    dol_bytes = args.dol.read_bytes()
    if rebuilt.read_bytes() != dol_bytes:
        raise RuntimeError("ELF does not reproduce the run's DOL")

    tracked = {"PCM_BANKS", "PCM_META", "pcm_complete"}
    names = {}
    nm = subprocess.check_output([str(args.nm), "--defined-only", str(args.elf)],
                                 text=True, timeout=10)
    for line in nm.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[2] in tracked:
            if parts[2] in names:
                raise RuntimeError(f"duplicate ELF symbol: {parts[2]}")
            names[parts[2]] = int(parts[0], 16)
    if names.keys() != tracked:
        raise RuntimeError("missing guest report symbol")
    config = run / "Config"
    config.mkdir()
    trace = run / "Dump" / "DSP" / "dsp.pcap"
    trace.parent.mkdir(parents=True)
    write_dolphin_config(config, """
[Core]
CPUThread=False
SerialPort1=0
WiiSDCard=False
[Interface]
UsePanicHandlers=False
DebugModeEnabled=True
""")
    log_categories = ("BOOT", "WII_IPC", "IOS_STM", "IOS_ES", "IOS_FS")
    (config / "Logger.ini").write_text(
        "[Options]\nWriteToFile=True\nVerbosity=5\n[Logs]\n"
        + "".join(f"{category}=True\n" for category in log_categories)
    )
    endpoint = LocalDebuggerEndpoint(run)
    endpoint.require_unused()
    command = [str(args.dolphin.resolve()), "-p", "headless", "-u", str(run),
               "-e", str(args.dol.resolve()), "-v", "Null", "-C", endpoint.config,
               "-C", "Dolphin.Core.SerialPort1=0", "-C", "Dolphin.Core.DSPHLE=False",
               "-C", "Dolphin.DSP.EnableJIT=False", "-C", "Dolphin.DSP.CaptureLog=True",
               "-C", "Dolphin.DSP.Backend=No Audio Output"]
    with (run / "stdout.log").open("wb") as log:
        process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 8
            while True:
                try:
                    conn = endpoint.connect(.25)
                    break
                except OSError:
                    if process.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError("private debugger did not start")
                    time.sleep(.05)
            with conn:
                debugger = Debugger(conn, names)
                debugger.command("?")
                debugger.breakpoint(names["pcm_complete"])
                debugger.send("c")
                debugger.stopped_at(names["pcm_complete"], 20)
                meta = struct.unpack(f">{meta_words}I", debugger.memory(names["PCM_META"], meta_words * 4))
                samples = debugger.memory(names["PCM_BANKS"], bank_count * 960)
                debugger.breakpoint(names["pcm_complete"], install=False)
                debugger.send("c")
                # Keep the debugger socket open until the emulator exits.
                # Wait for the frontend's startup work before asking it to stop.
                deadline = time.monotonic() + 3
                while process.poll() is None and time.monotonic() < deadline:
                    if b"| LLE" in (run / "stdout.log").read_bytes():
                        break
                    time.sleep(.05)
                process.terminate()
                process.wait(timeout=10)
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=10)
            endpoint.remove_socket()
    output = (run / "stdout.log").read_text(errors="replace")
    if output.count(f"Starting core = {args.mode} mode") != 1:
        raise RuntimeError("wrong console mode")
    # The LLE core creates this stream. The status text can be skipped
    # if a short guest finishes before the frontend prints its title.
    with trace.open("rb") as stream:
        if stream.read(4) not in (b"\xd4\xc3\xb2\xa1", b"\xa1\xb2\xc3\xd4") or trace.stat().st_size <= 24:
            raise RuntimeError("missing LLE DSP activity")
    if process.returncode != 0:
        raise RuntimeError(f"Dolphin did not shut down cleanly: {process.returncode}")
    marker, status, leading, count, first, second, third, source_rate, profile_id = meta[:9]
    if marker != 0x50434D42 or status != 1 or count != bank_count:
        raise RuntimeError(f"guest result mismatch: {meta!r}")
    if source_rate != args.source_rate:
        raise RuntimeError(f"guest source rate {source_rate} does not match {args.source_rate}")
    if profile_id != PROFILES[args.profile]:
        raise RuntimeError(f"guest profile id {profile_id} does not match {args.profile}")
    extra = (meta[9:11] if is_live_gain else meta[9:12] if is_pause else meta[15:22] if is_adpcm_restart else meta[14:16] if is_adpcm_starve else
             meta[11:12] if is_adpcm_end else meta[10:11] if is_long_delay else meta[12:14])
    pointers = [first, second, third, *extra]
    if not (first != second and pointers == ([first, second] * ((bank_count + 1) // 2))[:bank_count]
            and all(0x80000000 <= addr < 0x81800000 and addr % 32 == 0
                    for addr in (first, second))):
        raise RuntimeError(f"output banks did not alternate: {meta!r}")
    banks = [samples[i:i+960] for i in range(0, len(samples), 960)]
    # Saturation can make the first and third clip banks equal.
    min_distinct = 1 if is_long_delay or is_pause else 2 if args.profile == "clip" else 3
    if not any(banks[0]) or len(set(banks)) < min_distinct:
        raise RuntimeError(f"expected a nonzero first bank and {min_distinct} distinct banks")
    if args.profile == "adpcm-half-rate" and any(not any(bank) for bank in banks):
        raise RuntimeError("ADPCM half-rate requires three active banks")
    if args.profile in ("pcm-32k", "pcm-96k") and any(not any(bank) for bank in banks):
        rate_khz = 96 if args.profile == "pcm-96k" else 32
        raise RuntimeError(f"PCM {rate_khz} kHz requires three active banks")
    if args.profile == "pcm-stereo" and any(not any(bank) for bank in banks):
        raise RuntimeError("PCM stereo requires three active banks")
    if args.profile == "pcm-mono8" and any(not any(bank) for bank in banks):
        raise RuntimeError("PCM mono8 requires three active banks")
    if args.profile == "pcm-stereo8" and any(not any(bank) for bank in banks):
        raise RuntimeError("PCM stereo8 requires three active banks")
    if (is_exit or is_adpcm_end) and any(banks[-1]):
        raise RuntimeError(f"{args.profile} terminal bank is not silent")
    if is_adpcm_restart and any(banks[-1]):
        raise RuntimeError("ADPCM restart terminal bank is not silent")
    if is_adpcm_starve and any(any(bank) for bank in banks[-2:]):
        raise RuntimeError("ADPCM starvation terminal two banks are not silent")
    receipt = dict(mode=args.mode, backend=args.backend, source_rate=source_rate,
                   profile=args.profile,
                   dsp="LLE interpreter",
                   dol_sha256=hashlib.sha256(dol_bytes).hexdigest(),
                   elf_sha256=hashlib.sha256(args.elf.read_bytes()).hexdigest(),
                   leading_silent_callbacks=leading, bank_pointers=pointers,
                   bank_sha256=[hashlib.sha256(bank).hexdigest() for bank in banks])
    if is_exit:
        command_count, finished_count, trigger_ordinal = meta[9:12]
        expected_trigger = 0 if args.backend == "c" else 2
        if (command_count, finished_count, trigger_ordinal) != (1, 1, expected_trigger):
            raise RuntimeError(f"wrong loop-exit command, completion, or trigger: {meta[9:12]!r}")
        receipt.update(command_count=command_count, finished_count=finished_count,
                       trigger_ordinal=trigger_ordinal)
    if is_adpcm_end:
        finished_count, finished_retained = meta[9:11]
        if finished_count != 1 or finished_retained > bank_count:
            raise RuntimeError(f"invalid ADPCM completion metadata: {meta[9:11]!r}")
        receipt.update(finished_count=finished_count, finished_retained=finished_retained)
    if is_adpcm_stream:
        if meta[9] != 1:
            raise RuntimeError(f"expected exactly one offered ADPCM refill, saw {meta[9]}")
        receipt["refill_offers"] = meta[9]
    if is_adpcm_starve:
        pre, finished, late, post, offers = meta[9:14]
        retained = meta[16]
        if pre == 0 or (finished, late, post, offers) != (1, 1, 0, 0) or retained > bank_count - 2:
            raise RuntimeError(f"wrong ADPCM starvation observations: {meta[9:14]!r}, retained={retained}")
        receipt.update(pre_finish_invites=pre, finished_count=finished, late_available_flips=late,
                       post_finish_invites=post, b_offers=offers, finished_retained=retained)
    if is_adpcm_restart:
        finishes, restarts, requested, a_finished, b_finished, allocated = meta[9:15]
        if ((finishes, restarts, allocated) != (2, 1, 1) or
                not 0 <= a_finished <= requested <= b_finished <= bank_count or requested < 5):
            raise RuntimeError(f"wrong ADPCM restart observations: {meta[9:15]!r}")
        receipt.update(finished_count=finishes, restart_count=restarts, requested_retained=requested,
                       a_finished_retained=a_finished, b_finished_retained=b_finished,
                       allocation_count=allocated)
    if is_adpcm_loop:
        if meta[9] != 0:
            raise RuntimeError(f"looping ADPCM unexpectedly finished: {meta[9]}")
        receipt["finished_count"] = meta[9]
    if args.profile in ("pcm-delay", "pcm-delay-long"):
        delay_us = 12500 if is_long_delay else 2500
        if meta[9] != delay_us:
            raise RuntimeError(f"PCM delay requires a reported request of {delay_us} us, saw {meta[9]}")
        if any(left != 4096 for _, left in struct.iter_unpack(">hh", samples)):
            raise RuntimeError("PCM delay left marker must span all retained frames")
        if is_long_delay:
            onset = next((i for i, (right, _) in enumerate(struct.iter_unpack(">hh", samples)) if right), None)
            if onset != 360:
                raise RuntimeError(f"PCM delay-long first right output must be frame 360, saw {onset}")
        receipt["requested_delay_us"] = meta[9]
    if is_pause:
        if meta[12:14] != (1, 1) or not 0 <= meta[14] < meta[15] < bank_count:
            raise RuntimeError(f"invalid PCM pause commands or trigger ordinals: {meta[12:16]!r}")
        if any(left != 4096 for _, left in struct.iter_unpack(">hh", samples)):
            raise RuntimeError("PCM pause left marker must span all retained frames")
        receipt.update(pause_count=meta[12], resume_count=meta[13],
                       pause_trigger_ordinal=meta[14], resume_trigger_ordinal=meta[15])
    if is_live_gain:
        if meta[11] != 1 or meta[12] >= bank_count:
            raise RuntimeError(f"invalid PCM live gain change metadata: {meta[11:13]!r}")
        if any(left != 4096 for _, left in struct.iter_unpack(">hh", samples)):
            raise RuntimeError("PCM live gain left marker must span all retained frames")
        receipt.update(gain_change_count=meta[11], gain_trigger_ordinal=meta[12])
    (run / "banks.pcm").write_bytes(samples)
    (run / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("elf", "dol", "dolphin", "support", "converter", "nm", "run"):
        parser.add_argument(f"--{flag}", type=Path, required=True)
    parser.add_argument("--mode", choices=("Wii", "GameCube"), required=True)
    parser.add_argument("--backend", choices=("c", "rust"), required=True)
    parser.add_argument("--profile", choices=PROFILES, default="single")
    parser.add_argument("--source-rate", type=int, choices=(24000, 32000, 48000, 96000), default=48000)
    try:
        capture(parser.parse_args())
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        raise SystemExit(f"FAIL: {error}")
