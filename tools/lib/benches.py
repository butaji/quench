#!/usr/bin/env python3
"""The V8 v7 benchmark names, one home for the tools and shell gates.

    benches.py v8-v7    prints the names, one per line
"""
import sys

V8_V7 = ["richards", "deltablue", "crypto", "raytrace", "earley-boyer", "regexp", "splay", "navier-stokes"]


def main(argv):
    if argv != ["v8-v7"]:
        sys.exit("usage: benches.py v8-v7")
    print("\n".join(V8_V7))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
