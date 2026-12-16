#!/usr/bin/env python3
"""Linux diagnostic: rss-maps.py [--copy-sweep] PROGRAM [ARGS...]. Guest output goes to stderr.

VmHWM is the peak. Mapping totals are a separate snapshot just before exit.
Use the normal board for scores. This launcher also reads smaps while stopped.
--copy-sweep runs the original and three byte-identical copies in temporary
directories. Write granularity can affect resident file pages on Linux.
Use only with relocatable executables that can safely run four times.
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


def breakdown(lines, binary):
    totals = collections.Counter()
    for line in lines:
        if re.match(r"^[0-9a-f]+-", line):
            fields = line.split(None, 5)
            path = fields[5] if len(fields) == 6 else ""
            if not path or path.startswith("["):
                group = path or "anonymous"
            elif path == binary:
                group = "executable " + fields[1]
            else:
                group = path
        elif line.startswith("Rss:"):
            totals[group] += int(line.split()[1])
    return totals


def measure(launcher, peak, binary, argv):
    result = subprocess.run([launcher, peak, *argv], stdout=subprocess.PIPE, check=True)
    totals = breakdown(os.fsdecode(result.stdout).splitlines(), os.path.realpath(binary))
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


def main(argv):
    sweep = argv[:1] == ["--copy-sweep"]
    if sweep:
        argv = argv[1:]
    if not argv or not (binary := shutil.which(argv[0])):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as work:
        launcher = pathlib.Path(work, "maps")
        peak = pathlib.Path(work, "peak")
        subprocess.run(["cc", "-O2", "-DRSS_MAPS", "-x", "c", "-", "-o", launcher],
                       text=True, input=LAUNCHER_C, check=True)
        if sweep:
            return copy_sweep(launcher, peak, pathlib.Path(binary), argv[1:])
        high, totals = measure(launcher, peak, binary, argv)
        print(f"Peak {high} KiB, exit {sum(totals.values())} KiB")
        for name, size in totals.most_common():
            if size:
                print(f"{size:8} KiB  {name}")


if __name__ == "__main__":
    main(sys.argv[1:])
