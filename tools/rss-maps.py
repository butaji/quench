#!/usr/bin/env python3
"""Linux diagnostic: rss-maps.py [--copy-sweep | --accesses] PROGRAM [ARGS...]. Guest output goes to stderr.

VmHWM is the peak. Mapping totals are a separate snapshot just before exit.
Use the normal board for scores. This launcher also reads smaps while stopped.
--copy-sweep runs the original and three byte-identical copies in temporary
directories. Write granularity can affect resident file pages on Linux.
Use only with relocatable executables that can safely run four times.
--accesses runs a fixed-address ELF twice. Compare native exit RSS with
pages touched under Valgrind Lackey. Different runs can take different
paths. Both columns use the native mapping permissions at exit.
"""
import collections
import csv
import hashlib
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

from lib.proc import LAUNCHER_C

PAGE = os.sysconf("SC_PAGE_SIZE")


def breakdown(lines, binary, image=None):
    totals = collections.Counter()
    for line in lines:
        if re.match(r"^[0-9a-f]+-", line):
            fields = line.split(None, 5)
            path = fields[5] if len(fields) == 6 else ""
            if not path or path.startswith("["):
                group = path or "anonymous"
            elif path == binary:
                group = "executable " + fields[1]
                if image is not None:
                    lo, hi = (int(addr, 16) for addr in fields[0].split("-"))
                    image[fields[1]].update(page_range(lo, hi - lo))
            else:
                group = path
        elif line.startswith("Rss:"):
            totals[group] += int(line.split()[1])
    return totals


def measure(launcher, peak, binary, argv, image=None):
    result = subprocess.run([launcher, peak, *argv], stdout=subprocess.PIPE, check=True)
    totals = breakdown(os.fsdecode(result.stdout).splitlines(), os.path.realpath(binary), image)
    high = int(peak.read_text())
    if not totals or high < 0:
        sys.exit("Could not read VmHWM and smaps at exit")
    return high, totals


def digest(path):
    with path.open("rb") as image:
        return hashlib.file_digest(image, "sha256").hexdigest()


def copy_sweep(launcher, peak, binary, args):
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["sha256", "write_bytes", "peak_KiB", "exit_KiB",
                     "text_KiB", "readonly_KiB", "writable_KiB", "anonymous_KiB"])
    original = digest(binary)
    for block in (0, 4096, 65536, 1048576):
        with tempfile.TemporaryDirectory(dir=launcher.parent) as directory:
            image = binary
            if block:
                image = pathlib.Path(directory, binary.name)
                with binary.open("rb") as src, image.open("xb", buffering=0) as dst:
                    shutil.copyfileobj(src, dst, length=block)
                image.chmod(0o700)
                if digest(image) != original:
                    sys.exit("Image changed while copying")
            high, totals = measure(launcher, peak, image, [image, *args])
            pages = [totals["executable " + mode] for mode in ("r-xp", "r--p", "rw-p")]
            if not pages[0]:
                sys.exit("Expected a mapped executable")
            anon = sum(n for k, n in totals.items() if k == "anonymous" or k.startswith("["))
            writer.writerow([original, block or "original", high, sum(totals.values()), *pages, anon])


def page_range(address, size):
    return range(address // PAGE, (address + size + PAGE - 1) // PAGE) if size else range(0)


def accessed_pages(argv):
    """Stream Lackey's instruction and data references separately from guest output."""
    read, write = os.pipe()
    with os.fdopen(read, "rb") as trace:
        try:
            process = subprocess.Popen(
                ["valgrind", "--tool=lackey", "--trace-mem=yes", f"--log-fd={write}", *argv],
                pass_fds=(write,), stdout=sys.stderr,
            )
        finally:
            os.close(write)
        pages = set()
        with process:
            for line in trace:
                if line[:3] in (b"I  ", b" L ", b" M ", b" S "):
                    address, size = line[3:].split(b",")
                    pages.update(page_range(int(address, 16), int(size)))
        if process.returncode or not pages:
            sys.exit(f"Lackey trace failed (exit {process.returncode})")
    return pages


def compare_accesses(launcher, peak, binary, argv):
    headers = subprocess.check_output(["readelf", "-hW", binary], env=dict(os.environ, LC_ALL="C"))
    if not re.search(rb"Type:\s+EXEC\b", headers):
        sys.exit("--accesses needs a fixed-address ELF executable")
    image = collections.defaultdict(set)
    high, totals = measure(launcher, peak, binary, argv, image)
    touched = accessed_pages(argv)
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["peak_KiB", "exit_KiB", "mapping", "resident_KiB", "traced_KiB"])
    for mode in ("r-xp", "r--p", "rw-p"):
        traced = len(touched & image[mode]) * PAGE // 1024
        writer.writerow([high, sum(totals.values()), mode, totals["executable " + mode], traced])


def main(argv):
    sweep = argv[:1] == ["--copy-sweep"]
    accesses = argv[:1] == ["--accesses"]
    if sweep or accesses:
        argv = argv[1:]
    if not argv or not (binary := shutil.which(argv[0])):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as work:
        launcher = pathlib.Path(work, "maps")
        peak = pathlib.Path(work, "peak")
        subprocess.run(["cc", "-O2", "-DRSS_MAPS", "-x", "c", "-", "-o", launcher],
                       text=True, input=LAUNCHER_C, check=True)
        if accesses:
            return compare_accesses(launcher, peak, binary, argv)
        if sweep:
            return copy_sweep(launcher, peak, pathlib.Path(binary), argv[1:])
        high, totals = measure(launcher, peak, binary, argv)
        print(f"Peak {high} KiB, exit {sum(totals.values())} KiB")
        for name, size in totals.most_common():
            if size:
                print(f"{size:8} KiB  {name}")


if __name__ == "__main__":
    main(sys.argv[1:])
