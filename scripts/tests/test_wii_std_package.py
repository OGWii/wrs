"""Offline fixture checks. An integration build is a separate acceptance test."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("starter", Path(__file__).resolve().parents[1] / "wii-std-package.py")
starter = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(starter)


class Starter(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name).resolve()
        self.app = self.base / 'owner "A" project'

    def test_demo_is_external_and_storage_is_opt_in(self):
        for args, expected in [((), False), ((True,), True)]:
            with self.subTest(sd=expected), patch.object(starter, "package") as build:
                root = self.base / f"Hello Wii {expected}"
                starter.demo(root, *args)
                build.assert_called_once_with(root / "source", root / "package", expected)
                self.assertTrue((root / "source/src/main.rs").is_file())
                with self.assertRaises(FileExistsError):
                    starter.demo(root)
                self.assertTrue((root / "source/src/main.rs").is_file())

    def test_demo_never_writes_inside_sdk_or_leaves_a_failed_build(self):
        with self.assertRaisesRegex(ValueError, "outside"):
            starter.demo(starter.ROOT / "demo")
        with patch.object(starter, "package", side_effect=ValueError("failed")):
            with self.assertRaisesRegex(ValueError, "failed"):
                starter.demo(self.app)
        self.assertFalse(self.app.exists())

    def test_metadata_keeps_the_active_ios(self):
        for sd in (False, True):
            root = starter.ET.fromstring(starter.metadata(sd))
            self.assertEqual(len(root.findall("no_ios_reload")), 1)
            self.assertIsNone(root.find("ahb_access"))

    def test_sd_metadata_describes_the_only_destination(self):
        for sd in (False, True):
            root = starter.ET.fromstring(starter.metadata(sd))
            self.assertIsNone(root.find("arguments"))
            self.assertEqual("sd:/WIISTD/hello-wii.tmp" in root.findtext("short_description"), sd)

    def test_new_requires_a_fresh_directory(self):
        starter.new(self.app)
        with self.assertRaises(FileExistsError):
            starter.new(self.app)
        self.assertEqual(starter.sha(self.app / "Cargo.lock"), starter.sha(starter.EXAMPLE / "Cargo.lock"))
        self.assertEqual(starter.sha(self.app / "src/main.rs"), starter.sha(starter.EXAMPLE / "src/main.rs"))
        self.assertFalse((self.app / ".git").exists())
        text = (self.app / "Cargo.toml").read_text()
        for line in text.splitlines():
            if "path = " in line:
                dep, _ = json.JSONDecoder().raw_decode(line.split("path = ")[1])
                self.assertTrue((self.app / dep).resolve().is_relative_to(starter.ROOT / "crates"))

    def test_failure_does_not_leave_partial_package(self):
        with self.assertRaisesRegex(ValueError, "failed"):
            with starter.fresh(self.app):
                (self.app / "partial").touch()
                raise ValueError("failed")
        self.assertFalse(self.app.exists())

    def test_refuses_an_existing_link(self):
        self.app.symlink_to(self.base / "missing")
        with self.assertRaises(FileExistsError):
            starter.new(self.app)
        self.assertTrue(self.app.is_symlink())

    def test_modified_or_linked_payload_fails_verification(self):
        starter.new(self.app)
        output = self.base / "package"
        payload = output / starter.APP
        payload.mkdir(parents=True)
        dol = payload / "boot.dol"
        dol.write_bytes(b"test payload")
        (payload / "meta.xml").write_bytes(starter.metadata(False))
        build = output / "build.manifest.json"
        build.write_text(json.dumps({"dol_sha256": starter.sha(dol), "dol_bytes": dol.stat().st_size,
            "features": [], "target": "hello-wii", "package": "hello-wii",
            "target_kind": "--bin", "target_triple": "powerpc-nintendo-none", "standard_library": "std,panic_abort"}))
        starter.seal(output, False)
        starter.verify(output)
        meta = payload / "meta.xml"
        for override in (b"sd:/outside.tmp", b"../outside.tmp"):
            meta.write_bytes(starter.metadata(False).replace(
                b"</app>", b"<arguments><arg>" + override + b"</arg></arguments></app>"))
            with self.assertRaisesRegex(ValueError, "unexpected HBC metadata"):
                starter.seal(output, False)
        meta.write_bytes(starter.metadata(False))
        dol.write_bytes(b"TEST payload")
        with self.assertRaises(ValueError):
            starter.verify(output)
        dol.unlink()
        dol.symlink_to(build)
        with self.assertRaises(ValueError):
            starter.verify(output)

    def test_bad_byte_identity_cannot_be_sealed(self):
        output = self.base
        payload = output / starter.APP
        payload.mkdir(parents=True)
        (payload / "boot.dol").write_bytes(b"test")
        (payload / "meta.xml").write_bytes(starter.metadata(False))
        (output / "build.manifest.json").write_text('{"dol_sha256":"wrong"}')
        with self.assertRaises(ValueError):
            starter.seal(output, False)
