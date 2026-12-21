#!/usr/bin/env python3
"""Exercise the repacker with Debian makensis and inert synthetic PE fixtures."""

import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zipfile

HERE = Path(__file__).resolve().parent
VERSION = tomllib.loads((HERE.parents[1] / "Cargo.toml").read_text())["workspace"]["package"]["version"]
NAME = f"NoteBrace-{VERSION}"
EXES = ("notebrace-app.exe", "notebrace.exe")


def fixture(marker, signed=False):
    # Not executable and not Authenticode-signed. Enough PE fields to exercise
    # byte identity/layout while the real compiler packages these inert bytes.
    data = bytearray(512)
    data[:2], data[0x80:0x84] = b"MZ", b"PE\0\0"
    struct.pack_into("<I", data, 0x3C, 0x80)
    struct.pack_into("<H", data, 0x84, 0x8664)
    struct.pack_into("<H", data, 0x94, 240)
    opt = 0x98
    struct.pack_into("<H", data, opt, 0x20B)
    struct.pack_into("<I", data, opt + 108, 16)
    data[-1] = marker
    if signed:
        struct.pack_into("<I", data, opt + 64, 42)
        struct.pack_into("<II", data, opt + 112 + 8 * 4, len(data), 16)
        data += struct.pack("<IHH8s", 16, 0x0200, 2, b"testonly")
    return bytes(data)


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Repack(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.source_zip = self.root / "original.zip"
        self.signed_dir = self.root / "signed"
        self.signed_dir.mkdir()
        self.signed_sums = self.root / "signed.sha256"
        self.out = self.root / "out"
        self.loose = {"Licences/OTHERS.txt": b"original, not rewritten\r\n", "Licences/NOTICE": b"notice"}
        self.make_zip()
        self.make_signed()

    def make_zip(self, extra=None):
        with zipfile.ZipFile(self.source_zip, "w") as archive:
            for i, exe in enumerate(EXES):
                archive.writestr(f"{NAME}/{exe}", fixture(i + 1))
            for path, data in self.loose.items():
                archive.writestr(f"{NAME}/{path}", data)
            if extra:
                archive.writestr(*extra)

    def make_signed(self, delta=0):
        for i, exe in enumerate(EXES):
            (self.signed_dir / exe).write_bytes(fixture(i + 1 + delta, signed=True))
        self.signed_sums.write_text("".join(f"{sha((self.signed_dir / p).read_bytes())} *{p}\n" for p in EXES))

    def call(self, *more):
        return subprocess.run([
            sys.executable, HERE / "repack-signed.py", "--version", VERSION, "--source-zip", self.source_zip,
            "--source-sha256", sha(self.source_zip.read_bytes()), "--signed-dir", self.signed_dir,
            "--signed-sums", self.signed_sums, "--out", self.out,
            "--makensis", os.environ.get("MAKENSIS", "makensis"), *more,
        ], capture_output=True, text=True)

    def rejected(self, message, *more):
        run = self.call(*more)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn(message, run.stderr)
        self.assertFalse(self.out.exists())

    def test_real_debian_nsis_repack(self):
        run = self.call()
        self.assertEqual(run.returncode, 0, run.stderr)
        setup = (self.out / f"{NAME}-windows-x64-setup-unsigned.exe").read_bytes()
        self.assertGreater(len(setup), 8192)
        pe = struct.unpack_from("<I", setup, 0x3C)[0]
        self.assertEqual(struct.unpack_from("<H", setup, pe + 4)[0], 0x8664)
        portable = self.out / f"{NAME}-windows-x64.zip"
        with zipfile.ZipFile(portable) as z:
            self.assertEqual(set(z.namelist()), {f"{NAME}/{p}" for p in (*EXES, *self.loose)})
            for exe in EXES:
                self.assertEqual(z.read(f"{NAME}/{exe}"), (self.signed_dir / exe).read_bytes())
            for path, data in self.loose.items():
                self.assertEqual(z.read(f"{NAME}/{path}"), data)
        other = self.root / "other"
        again = self.call("--out", other)
        self.assertEqual(again.returncode, 0, again.stderr)
        self.assertEqual(portable.read_bytes(), (other / portable.name).read_bytes())

    def test_reject_wrong_source_zip_hash(self):
        self.rejected("official ZIP SHA-256", "--source-sha256", "0" * 64)

    def test_reject_wrong_signed_hash(self):
        (self.signed_dir / EXES[0]).write_bytes(b"wrong")
        self.rejected("signed SHA-256")

    def test_reject_replacement_even_with_correct_signed_hash(self):
        self.make_signed(delta=1)
        self.rejected("differs from the official build")

    def test_reject_extra_signed_input(self):
        (self.signed_dir / "extra.exe").write_bytes(b"extra")
        self.rejected("must contain exactly")

    def test_reject_path_traversal(self):
        self.make_zip((f"{NAME}/Licences/../../escape", b"escape"))
        self.rejected("unexpected portable ZIP file")
        self.assertFalse((self.root / "escape").exists())

    def test_reject_licence_collision(self):
        self.make_zip((f"{NAME}/Licences/others.txt", b"other"))
        self.rejected("duplicate portable ZIP entry")

    def test_no_outputs_after_compiler_failure(self):
        self.rejected("non-zero", "--makensis", "false")


if __name__ == "__main__":
    unittest.main(verbosity=2)
