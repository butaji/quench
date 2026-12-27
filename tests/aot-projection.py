"""Check the image identity for whole programs and the P1 key for linked programs."""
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
    # Exercise argument storage beyond the former 64 KiB bootstrap heap.
    assert subprocess.check_output([exe, "x" * 100_000]).strip() == b"42"
    image = bytearray(exe.read_bytes())
    size, magic = unpack_from("<Q8s", image, len(image) - 16)
    assert magic == b"QNCHI3\0\0"
    entries = {}
    for line in image[-16-size:-16].splitlines():
        name, start, length = line.split(b"\t")
        for alias in name.split():
            entries[bytes(alias)] = (int(start), int(length))
    runtime, length = entries[b"first.*"]
    start, total = entries[b"*"]
    assert start == runtime and 0 < length <= total
    assert image[runtime:runtime+8] == b"QKNATIV8"
    if length == total:
        assert unpack_from("<Q", image, runtime + 80)[0] != 0
        image[runtime + 32] ^= 1
        expected = b"built for another quench"
    else:
        program = runtime + length
        assert image[program:program+8] == b"QKNATIV8"
        key, = unpack_from("<Q", image, runtime + 56)
        assert unpack_from("<Q", image, program + 56) == (key + 1,)
        pack_into("<Q", image, program + 56, key + 2)
        expected = b"linked to another runtime"
    exe.write_bytes(image)
    bad = subprocess.run([exe], capture_output=True)
    assert bad.returncode != 0 and expected in bad.stderr + bad.stdout, bad


with tempfile.TemporaryDirectory() as tmp:
    check(sys.argv[1], Path(tmp), "lua", "print(42)")
    check(sys.argv[1], Path(tmp), "js", "console.log(42)")
