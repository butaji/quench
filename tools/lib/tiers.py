#!/usr/bin/env python3
"""The JIT tier modes of Quench and their flags, read from the table `quench --print-modes` prints.

    QUENCH=BIN tiers.py names        mode names in tier order, space-separated: no-jit b-jit u-jit default
    QUENCH=BIN tiers.py flag MODE    the mode's command-line flag (prints an empty line for default)
"""
import functools
import hashlib
import os
from pathlib import Path
import subprocess
import sys


def modes(quench):
    """The (name, flag) rows of `quench --print-modes`, in tier order; the flag is empty for the default."""
    out = subprocess.run([quench, "--print-modes"], check=True, capture_output=True, text=True).stdout
    rows = [line.split(maxsplit=1) for line in out.splitlines() if line.strip()]
    return [(name, flag[0] if flag else "") for name, *flag in rows]


def quench_path(binary):
    path = Path(binary).absolute()
    if path.name != "quench":
        raise ValueError(f"expected the unified quench CLI, got {path}")
    return str(path)


def cli_digest(binary):
    with open(quench_path(binary), "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


@functools.lru_cache(maxsize=None)
def interpreter_flag(binary):
    return dict(modes(binary))["no-jit"]


def interpreted(binary, source, export=None):
    """One executable and one mode for source scripts and Wasm exports."""
    cli = quench_path(binary)
    command = [cli, interpreter_flag(cli)]
    if export is not None:
        command.append("--invoke=" + export)
    return [*command, str(source)]


def main(argv):
    quench = os.environ.get("QUENCH") or sys.exit("tiers.py needs QUENCH=<quench binary>")
    table = dict(modes(quench))
    if argv == ["names"]:
        print(" ".join(table))
    elif len(argv) == 2 and argv[0] == "flag" and argv[1] in table:
        print(table[argv[1]])
    else:
        sys.exit("usage: tiers.py names | tiers.py flag MODE")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
