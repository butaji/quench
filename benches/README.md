# What the benchmarks consist of

The inventory behind the goals: each benchmark is taken apart into its algorithms, each algorithm is written by hand in C, and what separates our
machine code from it is noted with its state. A round of work starts from a line here and ends with a fact or rule in [qc](../qc) and new numbers.

- [lua](lua): one page for each of the 14 programs of AWFY. [js](js): one for each of the eight programs of V8 v7.
- [primitives.tsv](primitives.tsv): all algorithms, what one step of each is, and which programs share it. Each stands there once.
- [primitives](primitives): their hand-written C beside the same in Lua or JavaScript. Those with the folder `bench` are in
  [bench/primitives](../bench/primitives), where [kernels.py](../bench/kernels.py) counts their instructions on a Mac.
- [ftlc.md](ftlc.md): what another compiler does about the same differences, and what came of trying it.
- [numbers](numbers): ns per step for C, our three modes and the rival, a file for each system.

```sh
benches/round.py --code board-search    # after an edit in qc: builds what it touched, instructions per step of C and all modes, their hot machine code
benches/run.py pile-move ball-step      # some, or all without a name
benches/run.py --language lua --write   # into benches/numbers, about a minute
python3 bench/awfy/board.py >target/board.txt; benches/fill.py linux-x86_64 target/board.txt   # into the pages
```

`round.py` answers in seconds and counts exactly, so several trees can do it at once; `--keep` notes the counts as `before`. Times need the machine alone.
`fill.py` writes only between the two marks of a page, the rest is by hand. The binaries are `target/quench` and `target/quench-js`, or those in
`--quench DIR`. The number of a primitive is what a step costs once the program is warm: start and compiling don't count.

## Rules

- C is the best we know how to write, not a translation: if a better method is found, it goes in, even if it moves the goal away.
- No primitive is ever named in `qc`, and nothing is tuned to one. They only show where to look; the programs decide.
- An algorithm of a program that has no primitive yet says so in the page.
- A difference stays in its page when it is closed or when a try was dropped, so that nobody tries it twice.
