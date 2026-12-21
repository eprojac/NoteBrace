#!/usr/bin/env python3
"""Repack two verified, signed copies of the official Windows executables.

This is a packaging step, not a signature verifier. It writes a signed-payload
ZIP and an *unsigned* setup EXE for the final signing and validation step.
"""

import argparse
import hashlib
from pathlib import Path
import re
import stat
import struct
import subprocess
import sys
import tempfile
import tomllib
import zipfile

EXES = ("notebrace-app.exe", "notebrace.exe")
LIMIT = 128 * 1024 * 1024
REPO = Path(__file__).resolve().parents[2]


def require(value, why):
    if not value:
        raise ValueError(why)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def regular(path, limit=LIMIT):
    require(not path.is_symlink() and path.is_file(), f"not a regular file: {path}")
    require(path.stat().st_size <= limit, f"file too large: {path}")
    return path.read_bytes()


def sums(path):
    out = {}
    for line in regular(path, 4096).decode("ascii").splitlines():
        m = re.fullmatch(r"([0-9a-fA-F]{64}) [ *]([a-z.-]+)", line)
        require(m and m[2] in EXES and m[2] not in out, "unexpected or duplicate signed hash entry")
        out[m[2]] = m[1].lower()
    require(out.keys() == set(EXES), "signed hash file must name exactly the app and CLI")
    return out


def pe(data):
    def unsigned(offset, code):
        return struct.unpack_from("<" + code, data, offset)[0]

    require(data[:2] == b"MZ", "missing DOS header")
    head = unsigned(0x3C, "I")
    require(data[head:head + 4] == b"PE\0\0" and unsigned(head + 4, "H") == 0x8664,
            "expected an AMD64 PE executable")
    opt = head + 24
    cert = opt + 112 + 8 * 4
    require(unsigned(opt, "H") == 0x20B and opt + unsigned(head + 20, "H") >= cert + 8
            and unsigned(opt + 108, "I") >= 5, "expected PE32+ with a security directory")
    offset, size = struct.unpack_from("<II", data, cert)
    return opt + 64, cert, offset, size


def check_same_payload(unsigned, signed):
    # The Windows signer already verified trust, timestamp and publisher. This
    # independent identity check permits only normal PE signing mutations:
    # checksum, certificate directory, alignment and appended certificate.
    before = pe(unsigned)
    after = pe(signed)
    checksum, entry, offset, size = after
    require(before == (checksum, entry, 0, 0), "source executable is not the expected unsigned PE")
    require(offset == (len(unsigned) + 7) // 8 * 8 and offset + size == len(signed)
            and size >= 8 and not any(signed[len(unsigned):offset]), "invalid appended certificate layout")
    require(
        unsigned[:checksum] == signed[:checksum]
        and unsigned[checksum + 4:entry] == signed[checksum + 4:entry]
        and unsigned[entry + 8:] == signed[entry + 8:len(unsigned)],
        "signed executable differs from the official build beyond signature metadata",
    )


def originals(archive, version):
    root = f"NoteBrace-{version}/"
    files = {}
    seen = set()
    with zipfile.ZipFile(archive) as source:
        infos = source.infolist()
        require(0 < len(infos) <= 256 and sum(info.file_size for info in infos) <= 2 * LIMIT,
                "unexpected portable ZIP size")
        for info in infos:
            name = info.filename
            require(name.startswith(root) and name.casefold() not in seen,
                    f"unexpected or duplicate portable ZIP entry: {name!r}")
            seen.add(name.casefold())
            rel = name[len(root):]
            mode = stat.S_IFMT(info.external_attr >> 16)
            if info.is_dir():
                require(rel in ("", "Licences/") and mode in (0, stat.S_IFDIR), "unexpected directory")
                continue
            licence = (
                rel.startswith("Licences/")
                and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.+-]*", rel.removeprefix("Licences/"))
                and not rel.endswith(".")
            )
            require((rel in EXES or licence) and mode in (0, stat.S_IFREG),
                    f"unexpected portable ZIP file: {name!r}")
            require(info.file_size <= LIMIT, f"portable ZIP member too large: {name!r}")
            files[rel] = source.read(info)
    require(all(files.get(p) for p in (*EXES, "Licences/OTHERS.txt")), "missing executable or licence inventory")
    return files


def repack(args):
    expected = tomllib.loads((REPO / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", args.version) and args.version == expected,
            "version must match Cargo.toml at the verified release tag")
    require(re.fullmatch(r"[0-9a-fA-F]{64}", args.source_sha256), "invalid official ZIP SHA-256")
    archive = regular(args.source_zip)
    require(digest(archive) == args.source_sha256.lower(), "official ZIP SHA-256 does not match")
    require(not args.out.exists() and not args.out.is_symlink() and args.out.parent.is_dir(),
            "output directory must not exist and its parent must exist")

    import io

    payload = originals(io.BytesIO(archive), args.version)
    signed_hashes = sums(args.signed_sums)
    require(not args.signed_dir.is_symlink() and {p.name for p in args.signed_dir.iterdir()} == set(EXES),
            "signed directory must contain exactly the app and CLI")
    for name in EXES:
        signed = regular(args.signed_dir / name)
        require(digest(signed) == signed_hashes[name], f"signed SHA-256 does not match: {name}")
        check_same_payload(payload[name], signed)
        payload[name] = signed

    name = f"NoteBrace-{args.version}"
    prefix = f"{name}-windows-x64"
    from os import environ

    with tempfile.TemporaryDirectory(prefix=".notebrace-repack-", dir=args.out.parent) as temp:
        work = Path(temp)
        files, packages = work / name, work / "packages"
        packages.mkdir()
        for path, data in payload.items():
            dest = files / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)

        with zipfile.ZipFile(packages / f"{prefix}.zip", "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as out:
            for path, data in sorted(payload.items()):
                entry = zipfile.ZipInfo(f"{name}/{path}")
                entry.external_attr = (stat.S_IFREG | 0o644) << 16
                out.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)

        setup = packages / f"{prefix}-setup-unsigned.exe"
        subprocess.run([
            args.makensis, "-V2", "-INPUTCHARSET", "UTF8", f"-DVERSION={args.version}", f"-DFILES={files}",
            f"-DICON={REPO / 'assets/app-icon/icon.ico'}", f"-DOUT={setup}", str(REPO / "packaging/windows/installer.nsi"),
        ], check=True, env={**environ, "TZ": "UTC", "SOURCE_DATE_EPOCH": "0"})
        require(pe(regular(setup))[2:] == (0, 0), "expected an unsigned AMD64 setup")
        require(not args.out.exists() and not args.out.is_symlink(), "output path appeared while repacking")
        packages.rename(args.out)
    print("ZIP and unsigned AMD64 setup staged; sign and verify the setup before publishing anything.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--source-zip", required=True, type=Path)
    parser.add_argument("--source-sha256", required=True)
    parser.add_argument("--signed-dir", required=True, type=Path)
    parser.add_argument("--signed-sums", required=True, type=Path)
    parser.add_argument("--out", required=True, type=lambda p: Path(p).absolute())
    parser.add_argument("--makensis", default="makensis")
    try:
        repack(parser.parse_args())
    except (OSError, ValueError, RuntimeError, struct.error, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        parser.exit(1, f"repack-signed: {error}\n")


if __name__ == "__main__":
    main()
