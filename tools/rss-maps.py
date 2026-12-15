#!/usr/bin/env python3
"""Linux diagnostic: rss-maps.py PROGRAM [ARGS...]. Guest output goes to stderr.

VmHWM is the peak. Mapping totals are a separate snapshot just before exit.
Use the normal board for scores. This launcher also reads smaps while stopped.
"""
import collections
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


def main(argv):
    if not argv or not (binary := shutil.which(argv[0])):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as work:
        launcher = pathlib.Path(work, "maps")
        peak = pathlib.Path(work, "peak")
        subprocess.run(["cc", "-O2", "-DRSS_MAPS", "-x", "c", "-", "-o", launcher],
                       text=True, input=LAUNCHER_C, check=True)
        result = subprocess.run([launcher, peak, *argv], stdout=subprocess.PIPE, check=True)
        totals = breakdown(os.fsdecode(result.stdout).splitlines(), os.path.realpath(binary))
        high = int(peak.read_text())
        if not totals or high < 0:
            sys.exit("Could not read VmHWM and smaps at exit")
        print(f"Peak {high} KiB, exit {sum(totals.values())} KiB")
        for name, size in totals.most_common():
            if size:
                print(f"{size:8} KiB  {name}")


if __name__ == "__main__":
    main(sys.argv[1:])
