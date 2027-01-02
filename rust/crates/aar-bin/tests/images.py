"""Read every debug image without loading its code. Run in rust with the build environment."""
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import types

from programs import DEBUG, HERE, RUST, SCRATCH

BASE = RUST / "base"
sys.path[:0] = [str(BASE / "src/rust/tools"), str(BASE / "scripts/build")]
# The extracted core omits tests/rustscan.py. Only apply_names' source
# tokenizer needs it. Leave those calls unavailable.
sys.modules.setdefault("rustscan", types.ModuleType("rustscan"))
sys.path.append(str(RUST / "product"))
import release_names
import apply_names
import names
import product_release as release
import rust_release as rust


def table():
    assert Path(os.environ["CAR_PRODUCT_NAMES"]).resolve() == RUST / "product/names.rs"
    assert Path(os.environ["USERPROFILE"]).resolve().is_relative_to(SCRATCH)
    work = Path(tempfile.mkdtemp(dir=SCRATCH))
    program = work / "table.exe"
    subprocess.run(["rustc", "--edition=2024", *os.environ["RUSTFLAGS"].split(),
                    HERE / "support/table.rs", "-o", program], check=True,
                   creationflags=subprocess.CREATE_NO_WINDOW, timeout=90)
    data = subprocess.check_output([program], creationflags=subprocess.CREATE_NO_WINDOW, timeout=60)
    return {k: apply_names.meaning(v) for k, v in
            (row.split(" ", 1) for row in data.decode("utf8").splitlines())}


class Image(rust.WindowImage):
    """Use the core's resource directory reader for console and DLL files too."""
    def __init__(self, data):
        self.data = data
        pe = struct.unpack_from("<I", data, 60)[0]
        self.sections = rust._sections(data, pe)
        self.directories = pe + 24 + 112
        self.root, self.size = self.directory(2)


def inspect(n):
    version = release.version_of(n)
    assert version == "0.1.4"
    gui = {n["host"], n["settings"], n["setup"], n["link"], "pythonw.exe"}
    windows = {n["host"]: ("host_title", "host.manifest"),
               n["settings"]: ("settings_title", "app.manifest")}
    files = release.programs(n).values()
    assert {Path(entry).name for entry in files} == set(names.FILES)
    for entry in files:
        name = Path(entry).name
        data = (DEBUG / name).read_bytes()
        release_names.reject(name, data, debug=True)
        image = Image(data)
        if name == n["library"]:
            for key in ("start", "stop", "free", "bridge", "post_action", "next_event"):
                assert (n["abi_" + key] + "\0").encode() in data
        else:
            assert rust.subsystem(data) == (2 if name in gui else 3), name
            xml = image.read(24, 1)
            assert b'level="asInvoker"' in xml and b"longPathAware" in xml
        if name in windows:
            title, source = windows[name]
            manifest = release.manifest(release.BIN / source, n).replace(b"\r\n", b"\n")
            if name == n["host"]:
                app = (release.BIN / "app.manifest").read_bytes().replace(b"\r\n", b"\n")
                dpi = b"".join(row for row in app.splitlines(True) if b"<dpi" in row)
                manifest = manifest.replace(b"      <longPathAware", dpi + b"      <longPathAware")
            rust.WindowImage(data).check(name, n[title], version, manifest, release.BIN / n["build_icon"])
        info = image.read(16, 1)
        for word in (n["name"], n["publisher"], name, version, version + ".0"):
            assert (word + "\0").encode("utf-16-le") in info, name
        imports = rust.imports(data)
        assert imports and not any(rust.VC_RUNTIME.match(lib) for lib in imports), name
    print("9 images passed resource, ABI and import checks", flush=True)
    names.main()


if __name__ == "__main__":
    for marker in release_names.FORBIDDEN:
        for codec in ("utf8", "utf-16-le"):
            try:
                release_names.reject("probe", b"!" + marker.encode(codec))
            except ValueError as error:
                assert marker in str(error)
            else:
                raise AssertionError(marker)
    inspect(table())
