"""Read the production ANSND probe's explicit completion record in private Dolphin."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from dolphin_test_support import (
    Debugger, LocalDebuggerEndpoint, dol_entry_offset, unattended_command,
    verified_artifact, write_dolphin_config,
)
from qualify_nogui import connect, shutdown

run, profiles, sdk, binary, dol = map(Path, sys.argv[1:6])
manifest = json.loads(dol.with_suffix(".manifest.json").read_text())
assert manifest["development"] is False
elf = Path(manifest["elf_path"])
names, digest, _ = verified_artifact(dol, elf, run, sdk)
entry, offset = dol_entry_offset(dol.read_bytes())
assert entry == names["_start"]
expected = (0x414E534E, 128, 32, 0x2000, 0x200B, 0x2004, 0x2006, 0xC0004000, 1, 1)
out = {"dol_sha256": digest, "elf_sha256": manifest["elf_sha256"], "expected": expected}
try:
    with tempfile.TemporaryDirectory(prefix="a", dir=profiles) as folder:
        profile = Path(folder)
        config = profile / "Config"
        config.mkdir()
        write_dolphin_config(config, "[Core]\nCPUThread=False\nWiiSDCard=False\n"
                            "[Interface]\nConfirmStop=False\nUsePanicHandlers=False\n"
                            "[DSP]\nBackend=No Audio Output\n")
        (config / "Logger.ini").write_text("[Options]\nWriteToConsole=True\nWriteToWindow=False\nVerbosity=4\n[Logs]\nCORE=True\nBOOT=True\n")
        endpoint = LocalDebuggerEndpoint(profile)
        endpoint.require_unused()
        command = unattended_command(binary, screenshots=False) + [
            "-e", str(dol), "-v", "Null", "-u", str(profile), "-C", endpoint.config,
            "-C", "Dolphin.Interface.DebugModeEnabled=True",
        ]
        with (run / (dol.stem + "-guest.log")).open("xb") as log:
            p = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
            try:
                with connect(p, endpoint) as sock:
                    debug = Debugger(sock, names)
                    out["entry"] = int(debug.command("p40"), 16)
                    assert out["entry"] == entry
                    assert debug.memory(entry, 32) == dol.read_bytes()[offset:offset + 32]
                    address = names["ansnd_probe_complete"]
                    debug.breakpoint(address)
                    debug.send("c")
                    out["completed"] = debug.stopped_at(address)
                    raw = debug.memory(names["ANSND_PROBE_RESULT"], 40)
                    got = tuple(int.from_bytes(raw[i:i + 4], "big") for i in range(0, 40, 4))
                    out["actual"] = got
                    assert got == expected, (got, expected)
                    debug.breakpoint(address, False)
                    debug.send("c")
                    time.sleep(.35)
            finally:
                shutdown(p, out)
                endpoint.remove_socket()
        assert not out["forced"] and out["exit_code"] == 0
    out["success"] = True
finally:
    (run / (dol.stem + "-result.json")).write_text(json.dumps(out, indent=2) + "\n")
print(json.dumps(out))
