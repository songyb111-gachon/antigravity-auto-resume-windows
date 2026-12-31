"""Record independent zipfile/zlib input for the Rust reader. No product is run."""
import sys
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from random import Random
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED, ZIP_STORED

ROOT = Path(__file__).resolve().parents[1] / "src"


def fixture():
    buf = BytesIO()
    with ZipFile(buf, "w") as z:
        for name, data, kind in [
            ("Install.cmd", b"@exit /b 19\r\n", ZIP_DEFLATED),
            ("tree/", b"", ZIP_STORED),
            ("tree/notes.rs", (ROOT / "notes.rs").read_bytes().replace(b"\r\n", b"\n"), ZIP_DEFLATED),
            ("random", Random(42).randbytes(1024), ZIP_DEFLATED),
            ("payload/app/.codex-plugin/plugin.json", b'{"version":"0.6.29"}', ZIP_STORED),
        ]:
            info = ZipInfo(name)
            info.create_system = 0
            z.writestr(info, data, compress_type=kind)
    return buf.getvalue()


class Stream(BytesIO):
    """Non-seekable output asks ZipFile to emit data descriptors."""

    def seek(self, *args):
        raise OSError("stream")


def corpus(directory):
    """Optional larger comparison. Only inputs below this crate are read."""
    cases = [(p.name, p.read_bytes()) for p in sorted(ROOT.glob("*.rs"))]
    random = Random(29)
    for n in [0, 1, 255, 32768, 65535, 65536, 1000000]:
        cases.append((f"random-{n}", random.randbytes(n)))
    cases.append(("matches", (random.randbytes(25000) + b"a" * 5000) * 18))
    stream = Stream()
    with ZipFile(stream, "w") as z:
        for name, data in cases:
            z.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
    zip_bytes = stream.getvalue()
    checks = [sha256(data).hexdigest() for data in [zip_bytes, *(d for _, d in cases)]]
    (directory / "car-v0629-w4a-stream.zip").write_bytes(zip_bytes)
    (directory / "car-v0629-w4a-stream.sha").write_bytes(("\n".join(checks) + "\n").encode())
    print(len(cases), "entries", sum(len(data) for _, data in cases), "bytes")


if __name__ == "__main__" and len(sys.argv) == 2:
    corpus(Path(sys.argv[1]))
elif __name__ == "__main__":
    data = fixture()
    lines = [data[i:i + 48].hex() for i in range(0, len(data), 48)]
    target = ROOT / "carrier" / "fixture.rs"
    target.write_bytes((
        "// Recorded by tests/zip_vectors.py with Python zipfile and zlib.\n"
        f'pub const SHA: &str = "{sha256(data).hexdigest()}";\n'
        'pub const ZIP: &str = "\n' + "\n".join(lines) + '";\n'
    ).encode())
