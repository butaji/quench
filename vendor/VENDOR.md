# Vendored cranelift-codegen 0.137.5

`vendor/cranelift-codegen` is the crates.io source of `cranelift-codegen` 0.137.5 (the version the
`clif` feature locks), with one patch: the `CallConv::PreserveNone` calling convention, on x86-64 and
aarch64. The root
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
- `src/isa/aarch64/abi.rs` (LLVM's `CC_AArch64_Preserve_None`, checked with
  `rustc --target aarch64-unknown-linux-musl --emit asm -O` on a `rust-preserve-none` function):
  - integer arguments in x20, x21, x22, x23, x24, x25, x26, x27, x28, x0, x1, ..., x7, x9, ..., x15
    (`PRESERVE_NONE_ARG_XREGS`; probe: `f(a,b,c)` reads x20, x21, x22; a 17-argument function reads
    x0..x7 for its 10th..17th; 24 register arguments, the rest on the stack);
  - the return area pointer (LLVM's sret) is x20, the first argument register; StructReturn
    parameters and multi-register (i128) parameters are not implemented for this convention;
  - integer results in x0..x7 (`two(a)` returns in x0, x1), floating-point arguments and results as
    AAPCS64 (v0..v7);
  - every register is clobbered by a call to a `PreserveNone` callee (`ALL_CLOBBERS`); a function saves
    no callee-saved register (x19..x28, v8..v15 are caller-saved; the probes write x19 and read d0
    across a call without saving them), so the frame keeps only FP/LR;
  - a `return_call` pops nothing (no stack arguments: `tail_args_size` as for `Tail`); pointer
    authentication uses the `Tail` keys.
  - x19 is not an argument register, so an indirect callee address can always be allocated there.
  - the pinned register is not allowed with this convention (x21 is an argument register).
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

Floating-point arguments and results on x86-64 use the `Tail` lists. Other backends have no register
lists for the variant (`machinst/abi.rs` asserts it is only used on x86-64 and aarch64), so Quench's
`clif` feature needs one of those two architectures.

## Updating

When bumping `cranelift-codegen`, copy the new 0.137.x (or later) source over this directory and
re-apply the three edits above (`diff -ru` of the old copy against this directory shows them).
