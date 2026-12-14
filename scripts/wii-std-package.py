#!/usr/bin/env python3
"""Offline Wii std starter. Keep raw build provenance separate from HBC app files."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = ROOT / "examples/hello-wii"
APP = Path("apps/hello-wii")
BUILD = Path("build.manifest.json")
PAYLOAD = (APP / "boot.dol", APP / "meta.xml", BUILD)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def environment():
    return dict(os.environ, CARGO_NET_OFFLINE="true", RUSTUP_AUTO_INSTALL="0")


def doctor():
    """Check the actual lookup used by xtask; do not install or update a toolchain."""
    for tool in ("rustup", "cargo", "git", "python3"):
        if not shutil.which(tool):
            raise ValueError(f"install {tool} and make it available on PATH")
    if not (ROOT / ".git").exists():
        raise ValueError("use the SDK Git checkout, not a source archive")
    pin = json.loads((ROOT / "rust-std/source-lock.json").read_bytes())
    rustup = os.environ.get("RUSTUP", "rustup")
    try:
        compiler = subprocess.check_output(
            [rustup, "which", "--toolchain", "nightly", "rustc"], env=environment(), text=True
        ).strip()
    except subprocess.CalledProcessError as exc:
        raise ValueError("install the pinned nightly and its rust-src before going offline") from exc
    version = subprocess.check_output([compiler, "-Vv"], text=True)
    if "commit-hash: " + pin["compiler_commit"] not in version.splitlines():
        raise ValueError(f"nightly must match {pin['compiler_commit']}; check rustup run nightly rustc -Vv")
    sysroot = subprocess.check_output([compiler, "--print", "sysroot"], text=True).strip()
    library = Path(sysroot) / "lib/rustlib/src/rust/library"
    digest = runpy.run_path(str(ROOT / "scripts/prepare-wii-std.py"))["tree_digest"]
    if not library.is_dir() or digest(library) != pin["library_sha256"]:
        raise ValueError("install matching rust-src; compare rust-std/source-lock.json")
    subprocess.run(
        [rustup, "run", "nightly", "cargo", "metadata", "--locked", "--offline",
         "--format-version=1", "--manifest-path", str(EXAMPLE / "Cargo.toml")],
        env=environment(), cwd=ROOT, check=True, stdout=subprocess.DEVNULL,
    )
    print("Compiler, rust-src and locked example metadata verified:", pin["compiler_commit"])


@contextmanager
def fresh(path):
    # Exclusive creation, including dangling links. Only clean up this invocation.
    path.mkdir()
    try:
        yield
    except BaseException:
        shutil.rmtree(path)
        raise


def new(path):
    prefix = Path(os.path.relpath(ROOT / "crates", path)).as_posix() + "/"
    manifest = (EXAMPLE / "Cargo.toml").read_text(encoding="utf-8")
    marker = 'path = "../../crates/'
    if marker not in manifest:
        raise ValueError("example no longer has the expected SDK dependency layout")
    manifest = manifest.replace(marker, "path = " + json.dumps(prefix, ensure_ascii=False)[:-1])
    with fresh(path):
        (path / "src").mkdir()
        (path / "Cargo.toml").write_text(manifest, encoding="utf-8")
        for name in ("Cargo.lock", "src/main.rs"):
            shutil.copyfile(EXAMPLE / name, path / name)


def metadata(sd):
    root = ET.Element("app", version="1")
    description = "Runs a Rust worker and prints the result."
    if sd:
        description += " Uses sd:/WIISTD/hello-wii.tmp on marked disposable FAT media only."
    for key, text in (("name", "Hello Wii" + (" (SD test)" if sd else "")),
                      ("coder", "libogc-rs"), ("version", "0.1.0"),
                      ("short_description", description)):
        ET.SubElement(root, key).text = text
    ET.SubElement(root, "no_ios_reload")
    ET.indent(root)
    return ET.tostring(root, encoding="utf-8", xml_declaration=True)


def receipt(path, sd):
    for name in PAYLOAD:
        file = path / name
        if not file.is_file() or file.resolve() != path.resolve() / name:
            raise ValueError(f"missing or linked payload: {name}")
    dol = path / APP / "boot.dol"
    expected = {"target": "hello-wii", "package": "hello-wii", "target_kind": "--bin",
                "standard_library": "std,panic_abort", "target_triple": "powerpc-nintendo-none",
                "features": ["sd"] if sd else [], "dol_sha256": sha(dol), "dol_bytes": dol.stat().st_size}
    build = json.loads((path / BUILD).read_bytes())
    if not isinstance(build, dict) or not expected["dol_bytes"] or any(
            build.get(key) != value for key, value in expected.items()):
        raise ValueError("payload does not match the requested Wii std application and build manifest")
    if (path / APP / "meta.xml").read_bytes() != metadata(sd):
        raise ValueError("unexpected HBC metadata")
    return {"schema_version": 1, "app": "hello-wii", "sd": sd,
            "files": {name.as_posix(): sha(path / name) for name in PAYLOAD}}


def verify(path):
    path = path.resolve()
    index = path / "package.json"
    if index.is_symlink() or not index.is_file():
        raise ValueError("expected a regular package.json")
    data = json.loads(index.read_bytes())
    if not isinstance(data, dict) or not isinstance(data.get("sd"), bool) or data != receipt(path, data["sd"]):
        raise ValueError("package.json mismatch")
    print("Verified packaged bytes:", data["files"][(APP / "boot.dol").as_posix()])


def seal(path, sd):
    data = receipt(path, sd)
    (path / "package.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    verify(path)


def package(app, output, sd):
    app = app.resolve(strict=True)
    if output.resolve().is_relative_to(ROOT) or output.resolve().is_relative_to(app):
        raise ValueError("use a new output directory outside both source trees")
    doctor()
    env = environment()
    if any(env.get(key) for key in ("CARGO_ENCODED_RUSTFLAGS", "RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER")):
        raise ValueError("unset custom compiler overrides and Rust flags for the starter")
    # Remap the prepared compiler tree independently: its name includes a hash
    # of the absolute SDK directory. Preserve the real paths in the local receipt.
    wrapper = Path(subprocess.check_output(
        [sys.executable, "scripts/prepare-wii-std.py"], cwd=ROOT, env=env, text=True
    ).strip())
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(
        f"--remap-path-prefix={path}={alias}" for path, alias in
        ((ROOT, "/wii-sdk"), (app, "/wii-app"), (wrapper.parent, "/wii-compiler"))
    )
    with fresh(output):
        destination = output / APP
        destination.mkdir(parents=True)
        command = ["cargo", "xtask", "build-wii-std-app", "hello-wii", "--bin", "hello-wii",
                   "--manifest-path", str(app / "Cargo.toml"), "--frozen", "--output", str(destination / "boot.dol")]
        if sd:
            command.extend(["--features", "sd"])
        subprocess.run(command, check=True, cwd=ROOT, env=env)
        (destination / "boot.manifest.json").rename(output / BUILD)
        (destination / "meta.xml").write_bytes(metadata(sd))
        seal(output, sd)


def demo(output, sd=False):
    """Create and package a standalone starter; never install or launch it."""
    if output.resolve().is_relative_to(ROOT):
        raise ValueError("choose a new demo directory outside the SDK")
    with fresh(output):
        app = output / "source"
        destination = output / "package"
        new(app)
        package(app, destination, sd)
    print("Built and verified package; not run:", destination / APP)
    print("SD: marked FAT32 test only." if sd else "SD: not selected.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("doctor")
    commands.add_parser("new").add_argument("app", type=Path)
    commands.add_parser("verify").add_argument("output", type=Path)
    example = commands.add_parser("demo", help="create, build and verify an external Hello Wii app")
    example.add_argument("output", type=Path, help="new directory outside the SDK")
    example.add_argument("--sd", action="store_true", help="opt into the marked FAT32 test")
    build = commands.add_parser("package")
    build.add_argument("app", type=Path)
    build.add_argument("output", type=Path)
    build.add_argument("--sd", action="store_true", help="test disposable SD media")
    args = parser.parse_args()
    try:
        if args.command == "doctor":
            doctor()
        elif args.command == "demo":
            demo(args.output.absolute(), args.sd)
        elif args.command == "new":
            new(args.app.absolute())
        elif args.command == "verify":
            verify(args.output)
        else:
            package(args.app, args.output.absolute(), args.sd)
    except FileExistsError as exc:
        parser.error(f"use a fresh destination; refusing to replace {exc.filename}")
    except subprocess.CalledProcessError as exc:
        parser.error(f"{exc}; check the pinned toolchain, lockfiles and offline Cargo cache")
    except (OSError, ValueError, KeyError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
