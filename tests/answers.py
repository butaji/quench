#!/usr/bin/env python3
"""Refuses a quench whose three modes don't print the same for each algorithm that the benchmarks consist of.

tests/answers.py [QUENCH]
"""
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

root = Path(__file__).resolve().parents[1]
quench = Path(sys.argv[1] if len(sys.argv) > 1 else root / "target/quench").resolve()
TIMES = {"ops"}     # it prints how long each operation took


def printed(*command):
    result = subprocess.run(list(map(str, command)), capture_output=True, text=True, timeout=20)
    return result.returncode, result.stdout


def differs(source, room):
    program = Path(room, source.name)
    subprocess.run([quench, "aot", source, program], check=True)
    for rounds in 1, 3, 40:
        answers = {"no-jit": printed(quench, "--no-jit", source, rounds), "default": printed(quench, source, rounds), "aot": printed(program, rounds)}
        if len(set(answers.values())) > 1 or answers["no-jit"][0]:
            return f"{source.name} {rounds}: {answers}"[:400]


with TemporaryDirectory() as room, ThreadPoolExecutor(4) as pool:
    sources = [file for file in sorted((root / "benches/primitives").iterdir()) if file.suffix in (".lua", ".js") and file.stem not in TIMES]
    wrong = list(filter(None, pool.map(lambda source: differs(source, room), sources)))
if wrong:
    sys.exit("\n".join(wrong))
print(f"{len(sources)} algorithms give the same answer in all 3 modes")
