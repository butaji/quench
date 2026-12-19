# Vendored cranelift-codegen 0.137.5

`vendor/cranelift-codegen` is the crates.io source of `cranelift-codegen` 0.137.5 (the version the
`clif` feature locks), with one patch: the `CallConv::PreserveNone` calling convention. The root
`Cargo.toml` points the crates.io dependency at this directory with `[patch.crates-io]`. Nothing else
of Cranelift is vendored: the other crates (`cranelift-jit`, `cranelift-module`, `cranelift-frontend`,
`cranelift-native`) are used from the registry, unchanged.

## Why

Quench's interpreter handlers are `extern "rust-preserve-none"` (LLVM's `preserve_none`): arguments
`vm`, `pc`, `base` in r12, r13, r14, no callee-saved register. Cranelift handlers must have the same
convention, so one cell word can hold either kind and a dispatch is one tail jump. Upstream
Cranelift has no such convention (`Tail` passes arguments in rdi, rsi, rdx and keeps callee-saved
registers), which made every crossing a bridge, gate or trampoline.

## The patch (`git diff --no-index` against upstream, 3 files)

- `src/isa/call_conv.rs`: the `PreserveNone` variant (`preserve_none` in the textual IR), tail calls
  supported, no exceptions.
- `src/isa/x64/abi.rs`:
  - integer arguments in r12, r13, r14, r15, rdi, rsi, rdx, rcx, r8, r9, r11, rax (LLVM's order,
    checked in the disassembly of a `rust-preserve-none` function: `vm`=r12, `pc`=r13, `base`=r14);
  - integer results in rax, rdx, rcx, rsi, rdi, r8, r9, r10 (rax first, rdx second, as LLVM returns
    a `u8` in al and a pair in rax:rdx);
  - every register is clobbered by a call to a `PreserveNone` callee (`ALL_CLOBBERS`);
  - a `PreserveNone` function saves no callee-saved register (the frame keeps rbp);
  - stack-argument handling and `return_call` treated as for `Tail` (no stack arguments are used by
    Quench's handlers).
- `src/machinst/abi.rs`: the `preserve_none` convention is accepted where `tail` is (the `return_call`
  assertion, the supported-conventions assertion, callee-pops accounting).

Floating-point arguments and results use the `Tail` lists. Only x86-64 implements the convention; the
other backends do not know the variant's register lists, so Quench builds only on x86-64 with the
`clif` feature.

## Updating

When bumping `cranelift-codegen`, copy the new 0.137.x (or later) source over this directory and
re-apply the three edits above (`diff -ru` of the old copy against this directory shows them).
