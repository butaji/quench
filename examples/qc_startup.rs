//! Startup cost of native QuenchCode, for callgrind: `empty` (a VM), `qc` (plus the generated compiler, from bytecode), `qc FILE` (plus compiling FILE),
//! `lua` (plus the native Lua compiler), `lua FILE` (plus parsing and compiling FILE, not running it).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut vm = ql::vm::Vm::new();
    match args.first().map(String::as_str) {
        Some("qc") => {
            ql::qc::primitives::register(&mut vm);
            vm.rooted(|vm, r| {
                let qc = ql::qc::boot::compiler(vm, r).unwrap();
                if let Some(path) = args.get(1) {
                    let src = std::fs::read(path).unwrap();
                    // SAFETY: `qc` is a compiler built and rooted by this VM.
                    std::hint::black_box(unsafe { ql::qc::boot::compile_unchecked(vm, qc, &src, path) }.unwrap());
                }
            });
        }
        Some("lua") => {
            ql::lua::load::install(&mut vm).unwrap();
            if let Some(path) = args.get(1) {
                let src = std::fs::read(path).unwrap();
                std::hint::black_box(ql::lua::load::load(&mut vm, &src, path).ok().unwrap());
            }
        }
        _ => {}
    }
    // As the CLI: the process exit frees the heap.
    std::mem::forget(vm);
}
