#!/usr/bin/env python3
"""The JIT tier modes of Quench and their flags, one table for the tools and shell gates.

    tiers.py names        mode names in tier order, space-separated: no-jit b-jit u-jit default
    tiers.py flag MODE    the mode's command-line flag (prints an empty line for default)
"""
import sys

TIERS = {"no-jit": ["--no-jit"], "b-jit": ["--b-jit"], "u-jit": ["--u-jit"], "default": []}


def main(argv):
    if argv == ["names"]:
        print(" ".join(TIERS))
    elif len(argv) == 2 and argv[0] == "flag" and argv[1] in TIERS:
        print(" ".join(TIERS[argv[1]]))
    else:
        sys.exit("usage: tiers.py names | tiers.py flag MODE")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
