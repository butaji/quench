# Quench, the minimal version

Lua, defined in QC (QuenchCode), and made fast by one partial evaluator, `mix`. This branch starts from nothing and grows until the 14 Lua
programs of [AWFY](https://github.com/smarr/are-we-fast-yet) run in all three modes. The full version is on `v2-experimental`.

- `quench app.lua` interprets, and compiles hot functions
- `quench --no-jit app.lua` only interprets
- `quench aot app.lua out` writes one binary
- `qx` builds `quench` from QC

The design is in [AGENTS.md](AGENTS.md), the one form of every program in [qc/core/rows.qc](qc/core/rows.qc).
`bench/awfy/bundle` writes the AWFY programs to `target/awfy`. MIT, see [LICENSE-MIT](LICENSE-MIT).
