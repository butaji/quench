#!/usr/bin/env python3
"""How far a finished program is from its limit, told by its own run alone: what of it was needless, and which missing fact made it so.

benches/limit.py [PROGRAM.lua ...]      without one: all that benches/improve.py made. Takes target/qx and target/quench

Each instruction is followed twice. Forward: which value it makes (the same operation on the same values makes the same one), which registers hold that already,
and whether anything from outside (the system, the arguments) has come into it. Backward from what the system gets: who needs it. So each one is
- dead           nobody asks for the register that it makes: it belongs behind the question that leads to who does,
- held           a register has its value already,
- asked again    this very question was answered before,
- turned         an answer that is worked on once more, or asked about, where its own question could have been put so that it is what is wanted,
- decided        a question that always goes the same way, and nothing from outside reaches it: some fact decides it; with all that is done only for it.
  These five are PROVABLE on the way that the run took. What it only was seen to do, where perhaps another run needs it, is OBSERVED:
- unread         a store that nobody read again; the collector might have,
- one way        a question that always went the same way, with all that is done only for it,
- loaded again   a word that was loaded before and hasn't changed since,
- moved          from one register to another, or a plain jump.
A branch counts as going two ways if it does in any of the runs. Of a fact that was in memory it says who ended it, as often as mix says so (benches/lacks.py).
MEMORY: what would have to be held at once, code and words that somebody still reads, against the pages that were touched. START: a run of
no rounds. Needs Linux on x86-64, Valgrind (Lackey), and capstone for Python.
"""
import bisect
import itertools
import re
import struct
import subprocess
import sys
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

import capstone
from capstone import x86

from lacks import lacks

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "bench"))
from callgrind import run_valgrind

PROVABLE, OBSERVED = ("dead", "held", "asked again", "turned", "decided"), ("unread", "one way", "loaded again", "moved")
NEEDED, SEEN, PROVEN = 3, 2, 1           # how much somebody needs it
ROUNDS = (0, 20, 31)     # the start, an even and an odd number: what a program does is not the same with both
DEPTH = 6000
MOST_RUN = 3_000_000     # instructions: each takes some hundred bytes here
WHOLE = {f"{a}": f"r{b}" for b, names in {"ax": "al ah ax eax", "bx": "bl bh bx ebx", "cx": "cl ch cx ecx", "dx": "dl dh dx edx", "si": "sil si esi", "di": "dil di edi",
                                         "bp": "bpl bp ebp", "sp": "spl sp esp"}.items() for a in names.split()}


def whole(register):
    found = re.fullmatch(r"(r\d+)[dwb]|[yz]mm(\d+)", register)
    return (found[1] or "xmm" + found[2]) if found else WHOLE.get(register, register)


DECODER = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
DECODER.detail = True
BEGIN = 8               # so many instructions tell a block from the others


def begin(code, at=0):
    """How a block begins, without what depends on its place."""
    return tuple((m, re.sub(r"0x\w+", "", o) if "rip" in o or m[0] in "jc" else o) for _, _, m, o in itertools.islice(DECODER.disasm_lite(code, at), BEGIN))


def blocks(trace):
    """How each block of the system begins -> its name, and number -> name, from what `qx --blocks` says."""
    data, at, names, called = trace.read_bytes(), 0, {}, {}
    while at < len(data):
        event, number, size, _, _ = struct.unpack_from("<5Q", data, at)
        at += 40
        if event == 10:
            names[number] = data[at:at + size].decode()
        elif event == 5:
            called[begin(data[at:at + min(size, 15 * BEGIN)])] = names.get(number, str(number))
        at += size if event in (5, 10) else 0
    return called, names


class Image:
    """The instructions of a program, and which function each belongs to."""

    def __init__(self, file, called):
        self.data, self.known, self.called, self.entries = file.read_bytes(), {}, called, []
        at, n = struct.unpack_from("<Q", self.data, 32)[0], struct.unpack_from("<H", self.data, 56)[0]
        self.parts = [p[2:6] for i in range(n) if (p := struct.unpack_from("<IIQQQQ", self.data, at + 56 * i))[0] == 1]

    def enter(self, places):
        """PLACES: where calls and jumps went. Those that begin like a block of the system are it; the others that were called are the program's."""
        names = {at: self.called.get(begin(self.code(at), at)) for at in places}
        self.entries = sorted((at, name or "program") for at, name in names.items() if name or places[at])

    def function(self, at):
        k = bisect.bisect_right(self.entries, (at, "~"))
        return self.entries[k - 1][1] if k else "start"

    def code(self, at):
        off, start = next((off, start) for off, start, _, size in self.parts if start <= at < start + size)
        return self.data[off + at - start:off + at - start + 15 * BEGIN]

    def at(self, at):
        """What an instruction does: text without its registers, registers read in the order of the text, registers written, which of these only in part, and its sort."""
        if at not in self.known:
            i = next(DECODER.disasm(self.code(at)[:15], at, 1))
            name, read, text = i.reg_name, [], [i.mnemonic]
            for o in i.operands:
                if o.type == x86.X86_OP_IMM:
                    text.append(str(o.imm))
                elif o.type == x86.X86_OP_MEM:
                    parts = [whole(name(r)) for r in (o.mem.base, o.mem.index) if r and name(r) != "rip"]
                    read += parts
                    text.append(f"[{len(parts)} {o.mem.scale} {o.mem.disp + (at if name(o.mem.base) == 'rip' else 0)}]{o.size}")
                elif o.access & capstone.CS_AC_READ:
                    read.append(whole(name(o.reg)))
                    text.append(f"r{o.size}")
            reads, writes = ([whole(name(r)) for r in rs] for rs in i.regs_access())
            part = {whole(name(r)) for r in i.regs_access()[1] if name(r) in WHOLE and name(r)[0] != "e" or re.fullmatch(r"r\d+[wb]", name(r))}
            read += [r for r in dict.fromkeys(reads) if r not in read and r != "rip"]
            groups, regs = set(i.groups), [o.reg for o in i.operands if o.type == x86.X86_OP_REG]
            if i.mnemonic.lstrip("v") in ("xor", "sub", "pxor", "xorps", "xorpd") and len(regs) == len(i.operands) and regs[-1] == regs[-2]:
                read, text = [], ["0"]
            sort = ("system" if i.mnemonic == "syscall" else "call" if groups & {x86.X86_GRP_CALL, x86.X86_GRP_RET} else
                    "jump" if i.mnemonic == "jmp" else "branch" if x86.X86_GRP_JUMP in groups else
                    "move" if i.mnemonic in ("mov", "movaps", "vmovaps", "vmovq", "movq", "vmovsd") and len(regs) == 2 else "")
            writes = [w for w in dict.fromkeys(writes) if w != "rip"]
            self.known[at] = (" ".join(text), tuple(read), tuple(sorted(writes, key=lambda w: w in ("rflags", "rsp"))), frozenset(part), sort, f"{i.mnemonic} {i.op_str}")
        return self.known[at]


def traced(command, folder):
    """Each instruction that was done, with what it asked of memory: (place, [(L, S or M, address, size)]). Without the way down that makes room (HEAD in probes.py)."""
    log = folder / "trace"
    if run_valgrind(["--tool=lackey", "--trace-mem=yes", f"--log-file={log}"], list(map(str, command))).returncode:
        raise ValueError(f"Valgrind can't run {command[0].name}")
    run = []
    with open(log) as lines:
        for line in lines:
            if line[0] == "I":
                run.append((int(line[3:line.index(",")], 16), []))
                if len(run) > MOST_RUN:
                    raise ValueError(f"{command[0].name} runs longer than can be followed")
            elif line[0] == " " and line[1] in "LSM":
                at, size = line[3:].split(",")
                run[-1][1].append((line[1], int(at, 16), int(size)))
    deepest = min(a for _, asks in run for _, a, _ in asks if 1 << 35 < a < 1 << 40)
    down = {at for at, asks in run if any(1 << 35 < a < deepest + 4096 for _, a, _ in asks)}
    there = [i for i, (at, _) in enumerate(run) if at in down]
    return run[:there[0]] + run[there[-1] + 1:]


class Followed:
    """One run, each instruction with its sort of needlessness ("" if it is needed) and the question that it is done for."""

    def __init__(self, image, run, ways):
        self.image, self.run, self.ways = image, run, ways
        self.forward()
        self.backward()

    def forward(self):
        image, numbers, outside, fresh = self.image, {}, [False], lambda o: outside.append(o) or len(outside) - 1
        registers, holds, memory, loaded, answered = {}, Counter(), {}, set(), {}
        bottom = next((a for _, m in self.run for k, a, _ in m if k == "S"), 0)
        self.own, self.made, self.met, self.asked, wrote = [], {}, {}, {}, {}
        answers = set()                     # 0 or 1, as a question left it in a register
        for at, asks in self.run:
            text, read, written, part, sort, _ = image.at(at)
            own, got = "", []
            for kind, a, size in asks:
                if kind != "S":
                    word = memory.get((a, size))
                    if word is None:
                        word = memory[a, size] = fresh(a >= bottom)
                    got.append(word)
                    if (a, size) in loaded:
                        own = "loaded again"
                    loaded.add((a, size))
                    self.met[word] = (at, wrote.get((a, size)), a)
            values = [registers.get(r, 0) for r in read]
            if sort == "branch":
                key = (text.split()[0], tuple(values))
                own = "asked again" if answered.get(key, at) != at or key in answered and len(self.ways[at]) < 2 else "decided" if not any(outside[v] for v in values) else "one way"
                answered[key] = at
                if len(self.ways[at]) > 1 and own != "asked again":
                    own = ""
                self.asked.setdefault(at, values[-1])
            elif sort in ("move", "jump"):
                own = "moved"
            if sort == "move" or text.startswith("mov ") and got and text.endswith("8"):
                value = got[0] if got else values[0]
            elif sort == "system":
                value = fresh(True)
            else:
                key = (text, *values, *got)
                value = numbers.get(key)
                if value is None:
                    value = numbers[key] = fresh(any(outside[v] for v in values) or any(outside[v] for v in got))
                    self.made[value] = (at, values, got)
            if text.startswith("set"):
                answers.add(value)
            elif not sort and values and not got and answers.issuperset(values):
                own = own or ("" if text.startswith("movzx") else "turned")
                answers.add(value)
            for n, r in enumerate(written):
                new = numbers.setdefault((value, n), fresh(outside[value])) if n else value
                if n and value in self.made:
                    self.made.setdefault(new, self.made[value])
                if not n and r not in ("rflags", "rsp") and not sort and holds[new] > 0:
                    own = "held"
                if r != "rflags":
                    holds[registers.get(r, 0)] -= 1
                    holds[new] += 1
                registers[r] = new
            for kind, a, size in asks:
                if kind != "L":
                    for b in range(a - 7, a + size):
                        for s in (1, 2, 4, 8, 16, 32):
                            if b + s > a and (b, s) in memory and (b, s) != (a, size):
                                del memory[b, s]
                                loaded.discard((b, s))
                    memory[a, size] = values[-1] if text.startswith("mov ") and values and read[-1:] != () and "r8" in text and sort != "call" else value
                    loaded.discard((a, size))
                    wrote[a, size] = at
            self.own.append(own)

    def told(self, value, deep=3):
        """How a value was worked out, and the last word of memory in that."""
        at, values, got = self.made.get(value, (0, (), ()))
        if value in self.met or not at or not deep:
            return ("word" if value in self.met else "x"), self.met.get(value), at
        text, *shape = self.image.at(at)[0].split(" ")
        parts, from_, where = [], None, 0
        for v in [*values, *got]:
            part, memory, made = self.told(v, deep - 1)
            parts.append(part)
            from_, where = from_ or memory, where or made
        numbers = [w for w in shape if w.lstrip("-").isdigit()]
        return f"{text}({', '.join(parts + numbers)})" if parts else "known", from_, where or at

    def place(self, at, a):
        """What sort of memory an instruction asked for, and which word of an object it is."""
        bases, shift = re.search(r"\[(\d) \d+ (-?\d+)\]", self.image.at(at)[0] + "[1 1 0]").groups()
        return ("stack", None) if a < 1 << 40 else ("stack of values", None) if a >> 30 == 0x140c0000000 >> 30 else (f"object, word at {shift}", shift) if int(bases) else ("room", None)

    def lacks(self, at):
        """The question at AT, and where the fact was lost that decides it."""
        text, from_, where = self.told(self.asked[at])
        here = self.image.function(at)
        if from_:
            load, store, a = from_
            lost, shift = self.place(load, a)
            lost += f", written by {self.image.function(store)}" if store else ", there from the start"
            lost += "" if self.image.function(load) == here else f", read by {self.image.function(load)}"
        else:
            lost = f"made by {self.image.at(where)[5].split()[0]}" + ("" if self.image.function(where) == here else f" in {self.image.function(where)}") if where else "the system"
        return shift if from_ else None, f"{here}: {self.image.at(at)[0].split()[0]} {text}", lost

    def backward(self):
        live, words, recent, out, most = {}, {}, 0, [], 0
        for (at, asks), own in zip(reversed(self.run), reversed(self.own)):
            _, read, written, part, sort, _ = self.image.at(at)
            need, who = 0, None
            if sort == "system":
                need, recent = NEEDED, 3000
            elif sort in ("branch", "call", "jump"):
                need = NEEDED if own in ("", "moved") else PROVEN if own in PROVABLE else SEEN
                who = at if sort == "branch" else None
            recent -= 1
            for r in written:
                if r in live and live[r][0] > need:
                    need, who = live[r]
            for kind, a, size in asks:
                if kind != "L":
                    if recent > 0:
                        need, who = NEEDED, None
                    for w in range(a >> 2, a + size + 3 >> 2):
                        if w in words:
                            if words[w][0] > need:
                                need, who = words[w]
                            if size > 3:
                                del words[w]
            for r in written:
                if r not in part:
                    live.pop(r, None)
            sort_of = own
            if need == 0:
                sort_of = "unread" if any(kind != "L" for kind, _, _ in asks) else "dead"
            elif need < NEEDED and sort != "branch":
                sort_of = own if own in ("held", "turned") else "decided" if need == PROVEN else "one way"
            out.append((sort_of, who))
            passed = (min(need, PROVEN), who) if own == "held" else (need, who)
            if need:
                for r in read:
                    if r not in live or live[r][0] < passed[0]:
                        live[r] = passed
                if sort == "system":
                    live.update({r: (NEEDED, None) for r in ("rax", "rdi", "rsi", "rdx", "r10", "r8", "r9")})
                for kind, a, size in asks:
                    if kind != "S":
                        for w in range(a >> 2, a + size + 3 >> 2):
                            if w not in words or words[w][0] < passed[0]:
                                words[w] = passed
            most = max(most, len(words))
        self.sorts, self.live = out[::-1], 4 * most


def followed(called, file, arguments, folder):
    image, runs, ways, places = Image(file, called), [traced([file, a, DEPTH], folder) for a in arguments], defaultdict(set), {}
    for run in runs:
        for (at, _), (to, _) in zip(run, run[1:]):
            ways[at].add(to)
    for at, tos in ways.items():
        if (sort := image.at(at)) and sort[5][:3] in ("cal", "jmp"):
            for to in tos:
                places[to] = places.get(to) or sort[5][0] == "c" or "0x14" not in sort[5]
    image.enter(places)
    return [Followed(image, run, ways) for run in runs]


def summed(job):
    """Counts of each sort in the last run, what each missing fact costs there, and who ended facts about which word of an object."""
    called, names, file = job
    with TemporaryDirectory() as folder:
        image, trace = Path(folder, file.stem), Path(folder, "blocks")
        subprocess.run([ROOT / "target/quench", "--blocks", trace, "aot", file, image], check=True)
        enders = Counter((why.split()[2], who) for why, who in lacks(trace, names) if who and " at " in why)
        start, *_, last = followed(called, image, ROUNDS, Path(folder))
    sorts, facts = Counter(s or "needed" for s, _ in last.sorts), Counter()
    for (at, asks), (sort, who) in zip(last.run, last.sorts):
        if sort in ("dead", "unread", "held", "turned", "loaded again") or sort not in ("", "moved") and who is None:
            where, word = last.place(at, asks[0][1]) if asks else ("registers", None)
            facts[sort, f"{last.image.function(at)}: {last.image.at(at)[5].split(' ')[0]}, {where}", "", word] += 1
        elif sort and sort != "moved":
            word, what, lost = last.lacks(who)
            facts[sort, what, lost, word] += 1
    pages = [len({a >> 12 for at, asks in one.run for a in (at, *(a for _, a, _ in asks))}) for one in (start, last)]
    return len(last.run), sorts, facts, enders, len(start.run), sum(s in PROVABLE for s, _ in start.sorts) / len(start.run), pages[0], last.live + 4 * len({at for at, _ in last.run}), 4096 * pages[1]


def main():
    files = [Path(f).resolve() for f in sys.argv[1:]] or sorted((ROOT / "target/improve/programs").glob("p*.lua"))
    with TemporaryDirectory() as folder:
        subprocess.run([ROOT / "target/qx", "--blocks", Path(folder, "blocks"), "quench/linux.qc", Path(folder, "quench")], check=True, cwd=ROOT)
        called, names = blocks(Path(folder, "blocks"))
    total, facts, ended, rest, n = Counter(), Counter(), defaultdict(Counter), [], 0
    with ProcessPoolExecutor() as pool:
        for job in [pool.submit(summed, (called, names, f)) for f in files]:
            try:
                many, sorts, lacking, enders, *more = job.result()
            except (subprocess.SubprocessError, ValueError) as why:
                print(f"left out: {why}", file=sys.stderr)
                continue
            n += 1
            rest.append(more)
            total.update({k: v / many for k, v in sorts.items()})
            facts.update({k: v / many for k, v in lacking.items()})
            for (word, who), times in enders.items():
                ended[word][who] += times
    share = lambda sorts: f"{100 * sum(total[s] for s in sorts) / n:.1f} % (" + ", ".join(f"{s} {100 * total[s] / n:.1f}" for s in sorts) + ")"
    begun, idle, pages, live, touched = (sorted(r[i] for r in rest)[n // 2] for i in range(5))
    print(f"{n} programs. WORK: provably needless {share(PROVABLE)}, observed {share(OBSERVED)}\n"
          f"START: {begun} instructions on {pages} pages, provably needless {100 * idle:.1f} %\nMEMORY: {live >> 10} KB is alive at once, on {touched >> 10} KB of touched pages")
    for (sort, what, lost, word), cost in facts.most_common(40):
        who = ", ".join(w for w, _ in ended[word].most_common(2)) if word else ""
        print(f"{100 * cost / n:5.2f} % {sort:12} {what}" + (f"    <- {lost}" if lost else "") + (f"; facts of it ended by {who}" if who else ""))


if __name__ == "__main__":
    main()
