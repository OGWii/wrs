#!/usr/bin/env python3
"""Exercise the pinned hello-wii example through a real HBC in a disposable Dolphin.

Pass --app sdk-default.dol --mode default, or --app sdk-sd.dol --mode sd
(or collision), with the SDK's adjacent .manifest.json and its original ELF.
Supply the verified reference HBCR.wad + sibling return_stub.bin, clean HBC
tools checkout, a private scratch parent, and a new evidence directory.
For a local starter package pass --package-root and --source instead of
--app. This requires the SDK's sibling wii-std-package.py verifier. Only
use trusted local build manifests and SDK tools. Review builds from a dirty
SDK require an explicit --review-sdk-digest and never imply clean acceptance.
The synthetic SD fixture uses no_ios_reload; packages retain their metadata.
Return must relaunch the installed HBC via ES and IOS58 without debugger intervention.
Not a physical Wii test or a test of a different HBC, app, or SD layout.
"""
import argparse
import hashlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import zlib
from contextlib import ExitStack, closing
from datetime import datetime, timezone
from pathlib import Path
from xml.etree import ElementTree

HBC_TOOLS = "e162e0729af2613aa7e66ac563b389076187a432"
WAD = "b0a1708df6e038be6a5e4c0a8ce712c45bc3377c9478ec9ff02d97bd5a1b79cd"
STUB = "1dd16825bf6eff0017c8080f408b6693719fa45c368818caaaf6392f64ef863f"
TITLE = "000100014f484243"
# Uncompressed XFB PNG scanlines (including zero filter bytes) from reviewed
# "Worker joined: HELLO, WII!" frames. Compare pixels, not a zlib version.
FRAMES = {
    "default": "7e4779993f32a8398fddeac60d7689be1a577a18357126fba1e56e97aaadd071",
    "sd": "9da9a3ad81d56b5e0055967e54ea531a5e7e9ab6244688f1e0e3d629d85a14d4",
    "collision": "6beb9f4a7bc9f21741b851631b3502b862bb45dfd4e685a698216c38081db7df",
}
KEEP = b"KEEP INTACT"
MARKER = b"HELLO-WII\n"


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n")


def check(condition, detail):
    if not condition:
        raise RuntimeError(detail)


def fat32(profile, mode):
    """Inspect this fixture's FAT32 root and designated directory after Dolphin exits."""
    with (profile / "Load/WiiSD.raw").open("rb") as disk:
        boot = disk.read(512)
        little = lambda b: int.from_bytes(b, "little")
        check(boot[82:90] == b"FAT32   " and little(boot[44:48]) == 2, "unexpected FAT layout")
        sector = little(boot[11:13])
        size = sector * boot[13]
        check(sector == 512 and 512 <= size <= 65536, "unexpected cluster size")
        root = sector * (little(boot[14:16]) + boot[16] * little(boot[36:40]))
        disk.seek(root)
        buf = disk.read(size)
        check(len(buf) == size, "short root cluster")
        count = 1 if mode == "default" else 2
        # Dolphin may sort upper-case WIISTD before lower-case apps.
        dirs = {buf[i:i+11]: buf[i:i+32] for i in range(0, count * 32, 32)}
        check(b"APPS       " in dirs and all(entry[11] & 16 for entry in dirs.values())
              and not buf[count * 32], "unexpected fixture root")
        media = profile / "Load/WiiSDSync"
        synced = media / "hello-wii.tmp"
        if mode == "default":
            check(not buf[32] and not synced.exists(), "unexpected SD output")
            return dict(state="absent", entry_hex="", payload_hex="")
        check(not synced.exists(), "unexpected root scratch file")
        synced = media / "WIISTD/hello-wii.tmp"
        check(synced.with_name("ALLOW.TXT").read_bytes() == MARKER, "changed marker")

        def data(entry):
            cluster = little(entry[20:22]) * 65536 + little(entry[26:28])
            check(cluster > 2, "invalid fixture cluster")
            disk.seek(root + (cluster - 2) * size)
            block = disk.read(size)
            check(len(block) == size, "short fixture cluster")
            return block

        check(b"WIISTD     " in dirs, "missing marked directory")
        buf = data(dirs[b"WIISTD     "])
        marker = buf[64:96]
        check(marker[:11] == b"ALLOW   TXT" and little(marker[28:]) == len(MARKER)
              and data(marker)[:len(MARKER)] == MARKER, "wrong marker")
        long, entry = buf[96:128], buf[128:160]
        name = long[1:11] + long[14:26] + long[28:32]
        check(name == "hello-wii.tmp".encode("utf-16le") and not buf[160], "wrong file")
        preserve = mode == "collision"
        expected = KEEP if preserve else b"HELLO, WII!"
        short = b"HELLO-~1TMP" if preserve else b"\xe5ELLO-~1TMP"
        check(entry[:11] == short and little(entry[28:]) == len(expected), "wrong short entry")
        payload = data(entry)[:len(expected)]
        cluster = little(entry[20:22]) * 65536 + little(entry[26:28])
        disk.seek(sector * little(boot[14:16]) + cluster * 4)
        fat = disk.read(4)
        check(len(fat) == 4, "short FAT entry")
        link = little(fat) & 0x0fffffff
        check(link >= 0x0ffffff8 if preserve else link == 0, "wrong FAT allocation")
        check(payload == expected, "unexpected FAT payload")
        check(synced.read_bytes() == KEEP if preserve else not synced.exists(), "wrong sync state")
        # Removed content remains in a freed cluster; NOT a persistence claim.
        return dict(state="preserved" if preserve else "removed",
                    cluster=cluster, fat_link=link, marker_hex=MARKER.hex(),
                    entry_hex=entry.hex(), payload_hex=payload.hex())


def symbol(names, name):
    values = [int(line.split()[0], 16) for line in names.splitlines()
              if len(line.split()) >= 3 and line.split()[2] == name]
    check(len(values) == 1, f"expected one symbol: {name}")
    return values[0]


def inspect_exit(dbg, names, out, index, mode):
    from xfb_capture import write_yuyv_png

    # Pinned SDK Runtime layout: Option<i32> at +8, Returned discriminant
    # at +28. Fail closed if either disagrees with the callback's input.
    pc = symbol(names, "ogc_system_sys::sys_exit_callback")
    dbg.breakpoint(pc)
    dbg.send("c")
    dbg.stopped_at(pc, 20)
    dbg.breakpoint(pc, False)
    state = dbg.memory(symbol(names, "ogc_std_runtime::RUNTIME"), 32)
    status = int(dbg.command("p3", require_reply=True), 16)
    observed = dict(pc=hex(pc), runtime=state.hex(), exit_status=status,
                    returned=state[28], status_valid=int.from_bytes(state[8:12], "big"))
    for field in ["STD_STARTUP_RESULT", "STD_RETURN_RESULT"]:
        value = dbg.memory(symbol(names, "ogc_sys::" + field), 4)
        observed[field] = int.from_bytes(value, "big", signed=True)
    suffix = f"-{index}" if index else ""
    save(out / f"runtime{suffix}.json", observed)
    address = symbol(names, "ogc_video::LAST_NEXT_FRAMEBUFFER")
    fb = int.from_bytes(dbg.memory(address, 4), "big") & 0xbfffffff
    check(0x80000000 <= fb <= 0x81800000 - 640*480*2, "unexpected framebuffer")
    frame = out / f"after-main{suffix}.png"
    write_yuyv_png(frame, dbg.memory(fb, 640*480*2), 640, 480)
    # xfb_capture writes one IDAT after IHDR. This text console only has
    # two luma levels; use a stricter per-mode pixel oracle than a GUI test.
    png = frame.read_bytes()
    check(png[37:41] == b"IDAT", "unexpected XFB writer")
    rows = zlib.decompress(png[41:])
    check(hashlib.sha256(rows).hexdigest() == FRAMES[mode], "unexpected app output")
    check(status == int(mode == "collision") and observed["returned"] == 5
          and observed["status_valid"] == 1 and int.from_bytes(state[12:16], "big") == status
          and not observed["STD_STARTUP_RESULT"] and not observed["STD_RETURN_RESULT"],
          "wrong return or cleanup")
    return status, sha(frame)


def setup(profile, args, stack):
    from dolphin_capture_config import configure_capture_profile
    from dolphin_test_support import write_dolphin_config
    from test_hbc_ui_dolphin import configure_profile, RemotePipe

    config = profile / "Config"
    configure_capture_profile(profile)
    # Prevent Dolphin replacing the installed return stub. No codes installed.
    write_dolphin_config(config, "[Core]\nCPUThread=False\nMMU=True\nEnableCheats=True\n"
                         "SIDevice0=0\n[Interface]\nConfirmStop=False\nUsePanicHandlers=False\n"
                         "[Input]\nBackgroundInput=True\n[General]\nHotkeysRequireFocus=False\n")
    media = profile / "Load/WiiSDSync"
    app = media / "apps/hello-wii"
    app.mkdir(parents=True)
    shutil.copyfile(args.app, app / "boot.dol")
    check(sha(app / "boot.dol") == sha(args.app), "SD staging mismatch")
    (app / "meta.xml").write_bytes(args.metadata)
    if args.mode != "default":
        directory = media / "WIISTD"
        directory.mkdir()
        (directory / "ALLOW.TXT").write_bytes(MARKER)
        if args.mode == "collision":
            (directory / "hello-wii.tmp").write_bytes(KEEP)
    fd = configure_profile(profile, config / "Dolphin.ini")
    stack.callback(os.close, fd)
    with (config / "WiimoteNew.ini").open("a") as stream:
        stream.write("IR/Hide = `Pipe/0/hbc-ui-remote:Button Z`\n")
    (config / "Hotkeys.ini").write_text(
        "[Hotkeys]\nDevice = Pipe/0/priiloader-return\nGeneral/Take Screenshot = `Button Y`\n")
    (config / "Logger.ini").write_text(
        "[Options]\nWriteToConsole=True\nWriteToFile=True\nVerbosity=4\n"
        "[Logs]\nOSREPORT=True\nCORE=True\nBOOT=True\nIOS=True\nIOS_ES=True\nIOS_STM=True\n")
    fifo = profile / "Pipes/priiloader-return"
    os.mkfifo(fifo, 0o600)
    hotkey = os.open(fifo, os.O_RDWR | os.O_NONBLOCK)
    stack.callback(os.close, hotkey)
    return RemotePipe(fd), hotkey


def connect(child, port):
    for _ in range(160):
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=.5)
        except OSError:
            check(child.poll() is None, "Dolphin exited during startup")
            time.sleep(.1)
    raise TimeoutError("Dolphin did not listen")


def exercise(args, result, profile, child, remote, key, connection, names, log):
    from dolphin_test_support import (
        Debugger, installed_title, dol_entry_offset, read_hbc_stub, verify_installed_hbc_stub,
    )
    from test_channel_wad_dolphin import capture_screenshot
    from probe_app_launch_dolphin import wait_for

    raw = args.app.read_bytes()
    entry, offset = dol_entry_offset(raw)
    code = args.wad.with_name("return_stub.bin").read_bytes()
    dbg = Debugger(connection, {})
    dbg.command("?")
    result["installed"] = installed_title(profile, TITLE)
    parent = result["installed"]["entry"]

    def capture(label):
        capture_screenshot(key, profile / "ScreenShots", args.out).rename(args.out / (label + ".png"))

    def browser(after, returning):
        # Parent and child have the same entry point. Step a single HBC
        # instruction before arming the next child, never patch guest state.
        dbg.breakpoint(parent)
        dbg.send("c")
        dbg.stopped_at(parent, 30)
        dbg.breakpoint(parent, False)
        dbg.send("s")
        dbg.stopped(10)
        dbg.breakpoint(entry)
        dbg.send("c")
        wait_for(child, log, rb"storage scan applied: volume=Some\(Sd\), apps=1\b",
                 after=after, timeout=22)
        wait_for(child, log, b"name=display_fade direction=in state=complete",
                 after=after, timeout=14)
        markers = [b"IOCTL_ES_LAUNCH 000100014f484243"] if returning else []
        lines = log.read_bytes()
        for event in markers + [
            b"Starting IOS 000000010000003a",
            b"Re-launching title 000100014f484243 after IOS reload.",
            b"BootstrapPPC: /title/00010001/4f484243/content/00000001.app",
            b"HBC: startup complete; entering render loop",
            b"HBC: first rendered frame ready for scanout",
        ]:
            pos = lines.find(event, after)
            check(pos >= 0, f"missing ordered browser event: {event!r}")
            after = pos + len(event)

    browser(0, False)
    for i in range(2):
        remote.send("PRESS Z", .9)  # hide the emulated IR pointer
        capture(f"browser-{i}")
        start = log.stat().st_size
        remote.button("A")
        time.sleep(.6)
        capture(f"details-{i}")
        remote.button("A")
        dbg.stopped_at(entry, 18)
        dbg.breakpoint(entry, False)
        # Skip mutable argv fields, then compare an additional code block.
        loaded = dbg.memory(entry, 32)
        check(loaded[:8] == raw[offset:offset+8] and loaded[20:] == raw[offset+20:offset+32]
              and dbg.memory(entry+64, 128) == raw[offset+64:offset+192], "wrong child")
        segment = log.read_bytes()[start:]
        for marker in (b"name=local_launch_queued", b"selected executable read and validated",
                       args.ios_marker, b"launch runtime shutdown complete"):
            check(marker in segment, f"missing HBC launch event: {marker!r}")
        stub = verify_installed_hbc_stub(read_hbc_stub(dbg), code, TITLE)
        status, digest = inspect_exit(dbg, names, args.out, i, args.mode)
        after = log.stat().st_size
        browser(after, True)
        capture(f"returned-{i}")
        result["cycles"].append(dict(cycle=i+1, status=status, entry=hex(entry), stub=stub,
                                     returned=True, frame_sha256=digest,
                                     launch_log_offset=start, return_log_offset=after))
    # The second launch already proves post-return input. Save a human-review
    # witness from the second return too (opening details without launching).
    remote.send("PRESS Z", .9)
    remote.button("A")
    time.sleep(.6)
    capture("after-return-input")


def deadline(signum, frame):
    raise TimeoutError("HBC lane exceeded its four-minute budget")


def run(args, result, names):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", args.port))
    with ExitStack() as stack:
        profile = Path(stack.enter_context(tempfile.TemporaryDirectory(
            prefix="wii-hbc-", dir=args.scratch.resolve(strict=True))))
        remote, key = setup(profile, args, stack)
        log = args.out / "dolphin.log"
        console = stack.enter_context(log.open("wb"))
        child = subprocess.Popen([
            args.dolphin, "-b", "-u", profile, "-e", args.wad.resolve(),
            "-d", "-C", f"Dolphin.General.GDBPort={args.port}",
        ], stdout=console, stderr=console)
        try:
            signal.signal(signal.SIGALRM, deadline)
            signal.alarm(240)
            with closing(connect(child, args.port)) as connection:
                exercise(args, result, profile, child, remote, key, connection, names, log)
        finally:
            signal.alarm(0)
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=5)
            result["dolphin_exit"] = child.returncode
        check(child.returncode == 0, "unclean Dolphin shutdown")
        result["fat32"] = fat32(profile, args.mode)


def package(args):
    """Verify a local developer package. Its ELF is not a distributed payload."""
    path = args.package_root.resolve(strict=True)
    verifier = Path(__file__).with_name("wii-std-package.py")
    subprocess.run([sys.executable, "-B", verifier, "verify", path], check=True, timeout=20)
    args.app = path / "apps/hello-wii/boot.dol"
    manifest = path / "build.manifest.json"
    identity = json.loads(manifest.read_bytes())
    # Recompute the standalone source fingerprint against explicit source
    # files, not a path taken from a third-party receipt.
    root = args.source.resolve(strict=True)
    digest = hashlib.sha256(b"wii-std-app-v1\0")
    for name in ["Cargo.toml", "Cargo.lock", "src/main.rs"]:
        file = root / name
        check(file.resolve() == file and file.is_file(), f"invalid source: {name}")
        digest.update(name.encode() + b"\0" + sha(file).encode())
    check(identity["source_kind"] == "content-sha256-v1"
          and identity["source_digest"] == digest.hexdigest()
          and identity["source_revision"] == "content-sha256:" + digest.hexdigest(),
          "standalone source changed since packaging")
    changed = bool(identity["sdk_changes"])
    if changed or args.review_sdk_digest:
        check(changed and args.review_sdk_digest == identity["sdk_digest"]
              and len(args.review_sdk_digest) == 64, "dirty SDK: explicitly pin its review digest")
    return manifest, dict(receipt_sha256=sha(path / "package.json"),
                          metadata_sha256=sha(args.app.with_name("meta.xml")),
                          sdk_review_only=changed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--app", type=Path)
    choice.add_argument("--package-root", type=Path)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--review-sdk-digest")
    for flag in ("hbc-tools", "wad", "dolphin", "out", "scratch"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--mode", choices=FRAMES, required=True)
    parser.add_argument("--port", type=int, default=55388)
    parser.add_argument("--llvm-nm", default="llvm-nm")
    args = parser.parse_args()
    tools = args.hbc_tools.resolve(strict=True)
    git = ["git", "--no-optional-locks", "-C", tools]
    check(subprocess.check_output(git + ["rev-parse", "HEAD"], timeout=10).decode().strip()
          == HBC_TOOLS, f"expected hbc-rs tools at {HBC_TOOLS}")
    check(not subprocess.check_output(git + ["status", "--porcelain", "--", "."], timeout=10),
          "use an unmodified HBC tools checkout")
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(tools))
    if bool(args.source) != bool(args.package_root) or (args.app and args.review_sdk_digest):
        parser.error("--package-root and --source must be paired; --app requires a clean SDK")
    if args.package_root:
        manifest, provenance = package(args)
        args.metadata = args.app.with_name("meta.xml").read_bytes()
    else:
        manifest = args.app.with_suffix(".manifest.json")
        provenance = {}
        args.metadata = b'<app version="1"><name>Hello Wii</name><no_ios_reload/></app>'
    reload = ElementTree.fromstring(args.metadata).find("no_ios_reload") is None
    args.ios_marker = b"launch IOS policy: reload=" + (b"true" if reload else b"false")
    identity = json.loads(manifest.read_text())
    elf = Path(identity["elf_path"])
    check(sha(args.app) == identity["dol_sha256"] and sha(elf) == identity["elf_sha256"],
          "DOL or ELF mismatch")
    check(identity["package"] == "hello-wii" and identity["target_triple"] == "powerpc-nintendo-none"
          and identity["features"] == ([] if args.mode == "default" else ["sd"]),
          "wrong application, target or features")
    check((args.package_root or not identity["sdk_changes"]) and not identity["source_changes"]
          and identity["sdk_revision"] and identity["source_revision"], "expected clean sources")
    check(sha(args.wad) == WAD and sha(args.wad.with_name("return_stub.bin")) == STUB,
          "unexpected reference WAD or stub")
    names = subprocess.check_output([args.llvm_nm, "-nC", elf], text=True, timeout=20)
    result = dict(package=provenance, launch_ios_reload=reload, sdk_digest=identity["sdk_digest"],
                  source_digest=identity["source_digest"], completed=False, physical_wii_tested=False, mode=args.mode,
                  dol_sha256=sha(args.app), elf_sha256=sha(elf), manifest_sha256=sha(manifest),
                  sdk_revision=identity["sdk_revision"], source_revision=identity["source_revision"],
                  hbc_tools=HBC_TOOLS, wad_sha256=WAD, stub_sha256=STUB, cycles=[],
                  dolphin_sha256=sha(args.dolphin), runner_sha256=sha(Path(__file__)))
    args.out.mkdir(exist_ok=False)
    start = datetime.now(timezone.utc)
    save(args.out / "run.json", dict(run_id=f"hbc-{args.mode}-{start:%Y%m%dT%H%M%SZ}",
         run_utc=start.strftime("%Y-%m-%dT%H:%M:%SZ"), environment="DOLPHIN",
         runner="hello-wii-hbc", dol_sha256=result["dol_sha256"]))
    try:
        run(args, result, names)
        result["completed"] = True
    finally:
        save(args.out / "result.json", result)
    print(f"{args.mode}: 2 HBC launch/return cycles; review {args.out}/after-return-input.png")


if __name__ == "__main__":
    main()
