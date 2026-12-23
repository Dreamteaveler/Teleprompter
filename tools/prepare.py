"""Fetch only the pinned, integrity-checked offline renderer assets. No npm scripts."""

from __future__ import annotations

import base64
import hashlib
import io
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "web" / "vendor"
PACKAGES = {
    "katex": (
        "0.19.1",
        "jG8uKntjSEcm2EpQOh0XturpPuuC9r3Sq5HLHdsFdWZT27E672SF19QEi+of0/YeOy15lDgRhKvr5614uRrEfA==",
    ),
    "dompurify": (
        "3.5.2",
        "RvrJuC66vrhoj+qX7KJCM8b4831WYkav0NakRZhnAT283CIBYTfl87wAkqO6r9OPKJDoaNcMexNQRIDW94azOg==",
    ),
}


def prepare(name: str, version: str, checksum: str) -> None:
    url = f"https://registry.npmjs.org/{name}/-/{name}-{version}.tgz"
    with urllib.request.urlopen(url, timeout=75) as response:
        blob = response.read()
    if hashlib.sha512(blob).digest() != base64.b64decode(checksum):
        raise ValueError(f"Package integrity failure: {name}")
    expected = {
        "katex": ["katex.min.js", "katex.min.css", "contrib/mhchem.min.js"],
        "dompurify": ["purify.min.js"],
    }[name]
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
        assets = {f"package/dist/{path}": Path(path).name for path in expected}
        assets["package/LICENSE"] = f"{name}.LICENSE"
        if name == "katex":
            for path in archive.getnames():
                if path.startswith("package/dist/fonts/") and path.endswith(".woff2"):
                    assets[path] = f"fonts/{Path(path).name}"
        for item, dest in assets.items():
            member = archive.getmember(item)
            if not member.isfile():
                raise ValueError(f"Unexpected archive entry: {item}")
            data = archive.extractfile(member).read()
            path = OUTPUT / dest
            if not path.is_file() or data != path.read_bytes():
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
    print(f"{name} {version} · {len(assets)} files")


if __name__ == "__main__":
    for package, (version, digest) in PACKAGES.items():
        prepare(package, version, digest)
