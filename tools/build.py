"""Build and verify the 64-bit Windows portable executable."""

from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import struct
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "dist" / "提词器" / "提词器.exe"
ASSET_DIGEST = "528c1d5351a40b8bebcb15004335a2864bac08350cb26d5fb99c4bc497a331a0"


def environment(custom: Path | None = None) -> Path:
    scratch = (
        custom
        or Path(os.environ.get("TELEPROMPTER_BUILD", "H:/CodexTemp/TeleprompterRust"))
    ).absolute()
    if not scratch.anchor or not Path(scratch.anchor).is_dir():
        raise RuntimeError("请用 --scratch 指定可写的构建缓存目录")
    scratch.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(scratch).free < 2 * 1024**3:
        raise RuntimeError("构建盘可用空间不足 2 GiB")
    dirs = {
        "CARGO_HOME": "cargo",
        "CARGO_TARGET_DIR": "cargo_target_dir",
        "XDG_CACHE_HOME": "cache",
        "PLAYWRIGHT_BROWSERS_PATH": "playwright_browsers_path",
        "npm_config_cache": "npm_config_cache",
        "TMP": "temp",
        "TEMP": "temp",
        "TMPDIR": "temp",
        "RUFF_CACHE_DIR": "ruff_cache",
    }
    for key, subdir in dirs.items():
        folder = scratch / subdir
        folder.mkdir(exist_ok=True)
        os.environ[key] = str(folder)
    os.environ.update(
        RUSTUP_NO_UPDATE_CHECK="1", PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"
    )
    return scratch


def run(*args):
    subprocess.run(list(args), cwd=ROOT, check=True)


def renderers_ready():
    vendor = ROOT / "web/vendor"
    digest = hashlib.sha256()
    for path in sorted(
        (v for v in vendor.rglob("*") if v.is_file()),
        key=lambda p: p.relative_to(vendor).as_posix(),
    ):
        digest.update(path.relative_to(vendor).as_posix().encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest() == ASSET_DIGEST


def inspect_exe(file: Path) -> str:
    data = file.read_bytes()
    start = struct.unpack_from("<I", data, 60)[0]
    signature = data[start : start + 4]
    machine = struct.unpack_from("<H", data, start + 4)[0]
    subsystem = struct.unpack_from("<H", data, start + 24 + 68)[0]
    if (
        data[:2] != b"MZ"
        or signature != b"PE\0\0"
        or machine != 0x8664
        or subsystem != 2
    ):
        raise ValueError("Expected a 64-bit Windows GUI executable")
    return hashlib.sha256(data).hexdigest()


def preserve(path: Path):
    folder = ROOT / "Backup" / path.relative_to(ROOT).parent
    folder.mkdir(parents=True, exist_ok=True)
    while True:
        store = folder / (path.name + time.strftime("_%Y-%m-%d_%H%M%S.bak"))
        if not store.exists():
            break
        time.sleep(1)
    shutil.copy2(path, store)
    versions = sorted(folder.glob(path.name + "_????-??-??_??????.bak"), reverse=True)
    for old in versions[30:]:
        if old.is_file() and old.resolve().parent == folder.resolve():
            old.unlink()
    return store


def install(source: Path):
    digest = inspect_exe(source)
    DEST.parent.mkdir(parents=True, exist_ok=True)
    if DEST.is_file() and hashlib.sha256(DEST.read_bytes()).hexdigest() == digest:
        return
    backup = preserve(DEST) if DEST.exists() else None
    try:
        shutil.copy2(source, DEST)
        if inspect_exe(DEST) != digest:
            raise OSError("文件复制校验失败")
    except Exception:
        if backup and DEST.read_bytes() != backup.read_bytes():
            shutil.copy2(backup, DEST)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--scratch", type=Path, help="Workspace for Cargo, output and tests"
    )
    parser.add_argument(
        "--offline", action="store_true", help="Only use already downloaded packages"
    )
    parser.add_argument(
        "--check", action="store_true", help="Also run Rust and JavaScript checks"
    )
    parser.add_argument(
        "--desktop",
        action="store_true",
        help="Check interactive windows on a private copy before installation",
    )
    parser.add_argument(
        "--build-only", action="store_true", help="Leave dist untouched"
    )
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Run from Windows x64 with the Rust MSVC toolchain")
    scratch = environment(args.scratch)
    if not renderers_ready():
        if args.offline:
            parser.error(
                "Offline assets missing or changed. Run tools/prepare.py while online."
            )
        run(sys.executable, "-B", "-X", "utf8", ROOT / "tools/prepare.py")
        if not renderers_ready():
            raise ValueError("离线公式和图文组件校验未通过")
    flags = ["--locked"] + (["--offline"] if args.offline else [])
    if args.check:
        run("cargo", "fmt", "--check")
        run("cargo", "clippy", *flags, "--all-targets", "--", "-D", "warnings")
        run("cargo", "test", *flags, "--all-targets")
        for script in sorted((ROOT / "web").glob("*.js")):
            run("node", "--check", script)
        run("node", "--test", *sorted((ROOT / "tests").glob("*.mjs")))
    # Keep the host-side proc macros and the test harness on the default CRT.
    # Only the portable Windows target links its C runtime into the executable.
    target = "x86_64-pc-windows-msvc"
    os.environ["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS"] = (
        "-C target-feature=+crt-static"
    )
    run(
        "cargo",
        "build",
        "--release",
        *flags,
        "--target",
        target,
        "--bin",
        "teleprompter",
    )
    source = Path(os.environ["CARGO_TARGET_DIR"]) / target / "release/teleprompter.exe"
    digest = inspect_exe(source)
    if args.desktop:
        os.environ.pop("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS", None)
        run("cargo", "build", "--release", *flags, "--example", "measure")
        run(
            sys.executable,
            "-B",
            "-X",
            "utf8",
            ROOT / "tools/verify_desktop.py",
            "--binary",
            source,
            "--scratch",
            scratch,
        )
    output = source
    if not args.build_only:
        install(source)
        output = DEST
    print(f"{output}\n{output.stat().st_size:,} bytes  SHA-256 {digest}")


if __name__ == "__main__":
    main()
