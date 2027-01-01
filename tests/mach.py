#!/usr/bin/env python3
"""Programs for macOS on x86-64, without a Mac: mach.py QX IMAGE.

IMAGE is a quench for it: what its start copies lies where no variable of the runtime does. Then QX builds one that has the calls of Linux but all else of macOS, and
its files run here, start and all: an ELF header in front, and in the start the numbers of four calls and of their flags. So this says nothing of the calls of macOS."""
import pathlib
import shutil
import struct
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "bench"))
from qc_sources import stage_generated

QX = pathlib.Path(sys.argv[1]).resolve()
TESTS = pathlib.Path("tests")
ENTRY, PAGE, RECORDS, ROOMS = 1024, 16384, 128, 1 << 30
FILE = 0x10000000


def copies(image):
    """What the start copies: to where, from which place of the file, how much. Each is mov rdi, lea rsi, mov rcx, rep movsb."""
    at, found = ENTRY, []
    while at < PAGE:
        if image[at:at + 2] == b"\x48\xbf" and image[at + 10:at + 13] == b"\x48\x8d\x35" and image[at + 27:at + 29] == b"\xf3\xa4":
            to, far, size = struct.unpack_from("<Q", image, at + 2)[0], struct.unpack_from("<i", image, at + 13)[0], struct.unpack_from("<Q", image, at + 19)[0]
            found.append((to, at + 17 + far, size))
        at += 1
    return found


def checked(path):
    image = path.read_bytes()
    found = sorted(copies(image))
    table, last = found[0][0], 0
    for to, place, size in found:
        start = to - table
        assert start >= last and place + size <= len(image), f"{path}: {start:#x} is written twice, or from behind the file"
        last = start + size
        assert last <= RECORDS or PAGE <= start and last <= ROOMS, f"{path}: {size} bytes at {start:#x} lie where the runtime has its variables"
    return image


def linux(path):
    image = bytearray(checked(path))
    for old, new in ((b"\xb8\xc5\0\0\x02", b"\xb8\x09\0\0\0"), (b"\x41\xba\x02\x10\0\0", b"\x41\xba\x22\x40\0\0"), (b"\xb8\x4a\0\0\x02", b"\xb8\x0a\0\0\0"), (b"\xb8\x01\0\0\x02", b"\xb8\x3c\0\0\0")):
        assert old in image[ENTRY:PAGE], f"{path}: the start has no {old.hex()}"
        image[ENTRY:PAGE] = image[ENTRY:PAGE].replace(old, new)
    start = b"\x48\x8b\x3c\x24\x48\x8d\x74\x24\x08\xe9"   # mov rdi, [rsp]; lea rsi, [rsp + 8]; jmp to the start
    start += struct.pack("<i", PAGE + ENTRY - (120 + len(start) + 4))
    size = PAGE + len(image)
    head = b"\x7fELF\2\1\1" + bytes(9) + struct.pack("<HHIQQQIHHHHHH", 2, 62, 1, FILE + 120, 64, 0, 0, 64, 56, 1, 0, 0, 0) + struct.pack("<IIQQQQQQ", 1, 7, 0, FILE, FILE, size, size, 4096)
    run = path.with_suffix(".elf")
    run.write_bytes((head + start).ljust(PAGE, b"\0") + image)
    run.chmod(0o755)
    return run.resolve()


def says(*command):
    result = subprocess.run(command, capture_output=True, text=True, timeout=50)
    assert result.returncode == 0, f"{command}: {result.returncode} {result.stderr[-300:]}"
    return result.stdout


checked(pathlib.Path(sys.argv[2]))
place = pathlib.Path("target/mach")
shutil.rmtree(place, ignore_errors=True)
shutil.copytree("qc", place / "qc")
stage_generated(ROOT, place)
shutil.copy(place / "qc/js/import/linux.qc", place / "qc/js/import/mac.qc")
for ours, theirs in (("linux-x86", "darwin-x86"), ("linux-exec", "mac-exec")):
    shutil.copy(place / f"qc/print/{ours}.qc", place / f"qc/print/{theirs}.qc")
subprocess.run([QX, "qx/mac-x86.qc", "qx"], cwd=place, check=True)
subprocess.run(["./qx", "quench/mac-x86.qc", "quench"], cwd=place, check=True)
quench = linux(place / "quench")
for name, *words in (("lua",), ("objects", "x"), ("library", "x")):
    source = TESTS / f"{name}.lua"
    expected = source.with_suffix(".txt").read_text() if words else ""
    says(quench, "aot", source, place / name)
    for command in ([quench], [quench, "--no-jit"], [linux(place / name)]):
        printed = says(*command, *([source] if command[0] == quench else []), *words)
        assert printed.strip() == expected.strip(), f"{name}: wrong output of {command}"
shutil.rmtree(place)
print("Programs for macOS on x86-64 start and run")
