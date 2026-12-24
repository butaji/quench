"""A packed program must be P1 even when its runtime key matches."""
from pathlib import Path
from struct import pack_into, unpack_from
import subprocess
import sys
import tempfile


def check(binary, directory, lang, code):
    src = directory / f"program.{lang}"
    src.write_text(code)
    exe = directory / lang
    subprocess.run([binary, "aot", src, exe], check=True)
    assert subprocess.check_output([exe]).strip() == b"42"
    image = bytearray(exe.read_bytes())
    size, magic = unpack_from("<Q8s", image, len(image) - 16)
    assert magic == b"QNCHI3\0\0"
    entries = {}
    for line in image[-16-size:-16].splitlines():
        name, start, length = line.split(b"\t")
        entries[bytes(name)] = (int(start), int(length))
    runtime, length = entries[b"first.*"]
    program = runtime + length
    assert entries[b"*"][0] == runtime
    for at in (runtime, program):
        assert image[at:at+8] == b"QKNATIV4"
    key, = unpack_from("<Q", image, runtime + 56)
    assert unpack_from("<Q", image, program + 56) == (key + 1,)
    pack_into("<Q", image, program + 56, key + 2)
    exe.write_bytes(image)
    bad = subprocess.run([exe], capture_output=True)
    assert bad.returncode != 0 and b"linked to another runtime" in bad.stderr + bad.stdout, bad


with tempfile.TemporaryDirectory() as tmp:
    check(sys.argv[1], Path(tmp), "lua", "print(42)")
    check(sys.argv[1], Path(tmp), "js", "console.log(42)")
