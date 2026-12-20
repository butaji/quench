//! QuenchCode functions lowered to Cranelift IR, one function per `define`, from the forms the
//! expander leaves (the input of the Rust emitter in `src/bin/qx/dev/codegen`). WIP: the integer
//! subset of `lower`, compiled into the global code arena (`code::global`).

mod lower;

use cranelift_codegen::Context;
use cranelift_codegen::isa::OwnedTargetIsa;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::block::{Blocks, Ref};
use crate::clif::R;
use crate::clif::code::{self, FuncId, Linked, Unit};
use crate::hash::FastMap;
use crate::vm::ops::callees;
use crate::block::Atom;
use crate::value::{TAG_STR, Value};
use crate::vm::Vm;
use lower::{Callee, Kernel, Lower, Repr, Strs, defines, entry as entry_body, entry_signature, signature};

/// The source of `src` read and expanded the way `qx gen` reads a native module (no prim ops):
/// the store and the top-level forms of the expansion.
pub fn expand(src: &[u8]) -> R<(Blocks, Vec<Ref>)> {
    let mut b = Blocks::default();
    let file = crate::qc::reader::read_all(&mut b, src)?;
    let forms: Vec<Ref> = b.items(file.payload()).to_vec();
    let forms = crate::qc::expand::expand_all(&mut b, &forms, &[]);
    Ok((b, forms))
}

/// The target: the host's, optimized for speed (as the handlers' printer compiles it).
fn make_isa() -> R<OwnedTargetIsa> {
    let mut flags = settings::builder();
    for (k, v) in [("opt_level", "speed"), ("enable_alias_analysis", "true"), ("enable_verifier", "false"), ("preserve_frame_pointers", "true")] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// The compiled functions of a source: each `define`'s name and its address in the global arena.
/// For the Value repr the address is the native entry, `(vm, args, nargs) -> status`.
pub struct Compiled {
    pub addrs: FastMap<String, usize>,
    /// The linked block (kept: the code lives as long as the arena says).
    pub linked: Linked,
}

/// Compiles every `define` of `src` over integer words (see `lower`) into the global code arena.
pub fn compile(src: &[u8]) -> R<Compiled> {
    build(src, Repr::Word, None)
}

/// Compiles every `define` of `src` over the VM's Values, each with its native entry. The string
/// literals are interned in `vm`'s heap as fixed strings, which never move or die.
pub fn compile_values(src: &[u8], vm: &mut Vm) -> R<Compiled> {
    build(src, Repr::Value, Some(vm))
}

/// Interns the string literals of `forms` as fixed strings of `vm`: each one's Value word.
fn intern_strings(vm: &mut Vm, store: &Blocks, forms: &[Ref]) -> Strs {
    fn walk(vm: &mut Vm, store: &Blocks, r: Ref, out: &mut Strs) {
        match store.atom(r) {
            Atom::Str(s) if !out.contains_key(s) => {
                let bits = Value::ptr(TAG_STR, vm.heap.fixed_str(s)).0;
                out.insert(s.to_vec(), bits);
            }
            Atom::Node(_) => {
                for &item in store.list(r).unwrap_or_default() {
                    walk(vm, store, item, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Strs::default();
    for &f in forms {
        walk(vm, store, f, &mut out);
    }
    out
}

fn build(src: &[u8], repr: Repr, vm: Option<&mut Vm>) -> R<Compiled> {
    let (store, forms) = expand(src)?;
    let defs = defines(&store, &forms)?;
    let strs = vm.map_or_else(Strs::default, |vm| intern_strings(vm, &store, &forms));
    let table = callees::table();
    let mut unit = Unit::new(make_isa()?, table.iter().map(|c| (format!("ql_prim_{}", c.name), c.addr)));
    let mut kernels: FastMap<String, Kernel> = FastMap::default();
    for c in &table {
        let id = unit.declare_shim(&format!("ql_prim_{}", c.name), &c.signature())?;
        kernels.insert(c.name.to_string(), Kernel { id, nargs: c.nargs, result: c.result });
    }
    let mut funcs: FastMap<String, Callee> = FastMap::default();
    for d in &defs {
        let sig = signature(&unit, d.params.len(), repr);
        let id = unit.declare(d.name, &sig);
        funcs.insert(d.name.to_string(), Callee { id, arity: d.params.len() });
    }
    let entries: Vec<FuncId> = match repr {
        Repr::Word => Vec::new(),
        Repr::Value => defs.iter().map(|d| unit.declare(&format!("{}$entry", d.name), &entry_signature(&unit))).collect(),
    };
    let mut fctx = FunctionBuilderContext::new();
    for d in &defs {
        let callee = funcs[d.name];
        let mut ctx = Context::new();
        ctx.func.signature = signature(&unit, d.params.len(), repr);
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            let args = b.block_params(entry).to_vec();
            let mut lw = Lower::new(&mut b, &store, &unit, &funcs, &kernels, &strs, repr);
            lw.params(d, &args);
            lw.function(d.body).map_err(|e| format!("{}: {e}", d.name))?;
            lw.finish();
            b.seal_all_blocks();
            let target = unit.target_config();
            b.finalize(target);
        }
        unit.define(callee.id, &mut ctx).map_err(|e| format!("{}: {e}", d.name))?;
    }
    for (d, &id) in defs.iter().zip(&entries) {
        let mut ctx = Context::new();
        ctx.func.signature = entry_signature(&unit);
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            entry_body(&mut b, &unit, funcs[d.name]);
            b.seal_all_blocks();
            let target = unit.target_config();
            b.finalize(target);
        }
        unit.define(id, &mut ctx).map_err(|e| format!("{}$entry: {e}", d.name))?;
    }
    let mut arena = code::global();
    let linked = unit.link(&mut arena)?;
    let addrs = match repr {
        Repr::Word => defs.iter().map(|d| (d.name.to_string(), linked.addr(funcs[d.name].id))).collect(),
        Repr::Value => defs.iter().zip(&entries).map(|(d, &id)| (d.name.to_string(), linked.addr(id))).collect(),
    };
    drop(arena);
    Ok(Compiled { addrs, linked })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Vm;

    /// The address of `name` as a one-word function (a word define is `rust-preserve-none`, the
    /// convention its unit calls it in).
    fn f1(c: &Compiled, name: &str) -> extern "rust-preserve-none" fn(i64) -> i64 {
        // SAFETY: the address is a compiled function of one i64 word, sealed executable.
        unsafe { std::mem::transmute::<usize, extern "rust-preserve-none" fn(i64) -> i64>(c.addrs[name]) }
    }

    fn f2(c: &Compiled, name: &str) -> extern "rust-preserve-none" fn(i64, i64) -> i64 {
        // SAFETY: as `f1`, for two words.
        unsafe { std::mem::transmute::<usize, extern "rust-preserve-none" fn(i64, i64) -> i64>(c.addrs[name]) }
    }

    const SRC: &[u8] = b"
(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))
(define (sum n) (let ((s 0) (i 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s))
(define (root n) (do (let ((r -1)) (while (< 0 1) (return 7)) r)))
(define (pick a b) (let ((m (if (< a b) a b))) (* m 2)))
(define (count n acc) (if (= n 0) acc (count (- n 1) (+ acc 1))))
";

    #[test]
    fn lowers_recursion_loops_and_returns() {
        let c = compile(SRC).expect("compile");
        assert_eq!(f1(&c, "fib")(20), 6765);
        assert_eq!(f1(&c, "sum")(100), 4950);
        assert_eq!(f1(&c, "root")(0), 7);
        assert_eq!(f2(&c, "pick")(3, 9), 6);
        assert_eq!(f2(&c, "count")(10_000_000, 0), 10_000_000, "a tail call runs in constant stack");
    }

    /// The native entry of `name` over `args`: its status, and the value it stored at `args[0]`.
    fn entry(c: &Compiled, vm: &mut Vm, name: &str, args: &mut [u64]) -> i64 {
        entry_n(c, vm, name, args, args.len())
    }

    /// As `entry`, with `nargs` given apart from the slots (`args` has room for the value).
    fn entry_n(c: &Compiled, vm: &mut Vm, name: &str, args: &mut [u64], nargs: usize) -> i64 {
        // SAFETY: the entry of a Value-repr compile takes (vm, args, nargs) and reads `nargs` words of
        // `args`, which has at least one slot for the value.
        let f: extern "C" fn(*mut Vm, *mut u64, i64) -> i64 = unsafe { std::mem::transmute(c.addrs[name]) };
        f(vm, args.as_mut_ptr(), nargs as i64)
    }

    #[test]
    fn string_literals_are_interned_at_build() {
        use crate::value::Value;
        let mut vm = Vm::new();
        let c = compile_values(b"
(define (s) \"abc\")
(define (n) (prim rt-len vm \"hello\"))
", &mut vm).expect("compile");
        let mut slot = [0];
        assert_eq!(entry_n(&c, &mut vm, "s", &mut slot, 0), 0);
        assert_eq!(Value(slot[0]), vm.heap.str_value(b"abc"), "the literal is the interned string");
        let mut args = [0];
        assert_eq!(entry_n(&c, &mut vm, "n", &mut args, 0), 0);
        assert_eq!(Value(args[0]), Value::int(5));
    }

    #[test]
    fn kernel_calls_branch_on_their_coded_tag() {
        use crate::value::Value;
        let mut vm = Vm::new();
        let c = compile_values(b"
(define (tlen t) (prim rt-len vm t))
(define (tget t k) (prim rt-get vm t k))
(define (twice t) (+ (tlen t) (tlen t)))
", &mut vm).expect("compile");
        let t = vm.new_table(0, 0);
        let mut args = [t.0];
        assert_eq!(entry(&c, &mut vm, "tlen", &mut args), 0);
        assert_eq!(Value(args[0]), Value::int(0), "the length of an empty table");
        let mut args = [t.0];
        assert_eq!(entry(&c, &mut vm, "twice", &mut args), 0);
        assert_eq!(Value(args[0]), Value::int(0));
        let mut args = [Value::NIL.0];
        assert_eq!(entry(&c, &mut vm, "tlen", &mut args), 1, "NONE and ERR leave to the fail path");
        let mut args = [t.0, Value::int(1).0];
        assert_eq!(entry(&c, &mut vm, "tget", &mut args), 0);
        assert_eq!(Value(args[0]), Value::NIL, "an absent key is nil");
        let mut args = [t.0];
        assert_eq!(entry(&c, &mut vm, "tget", &mut args), 2, "one argument for two parameters");
    }

    #[test]
    fn break_leaves_the_innermost_loop() {
        let c = compile(b"
(define (repeat-until n) (let ((i 0)) (while #t (set! i (+ i 1)) (if (>= i n) (break))) i))
(define (nested n) (let ((s 0) (i 0)) (while (< i n) (let ((j 0)) (while #t (set! j (+ j 1)) (if (> j 2) (break)))) (set! s (+ s 1)) (set! i (+ i 1)) (if (= i 3) (break))) s))
").expect("compile");
        assert_eq!(f1(&c, "repeat-until")(5), 5);
        assert_eq!(f1(&c, "nested")(10), 3);
    }

    #[test]
    fn values_lower_tagged_operators_and_fail_outside_the_subset() {
        use crate::value::Value;
        let mut vm = Vm::new();
        let vm = &mut vm;
        let c = compile_values(b"
(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))
(define (sum n) (let ((s 0) (i 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s))
(define (sq a) (* a a))
(define (half a) (* a 0.5))
(define (lt a b) (< a b))
(define (pick a b) (if (= a b) nil (- a b)))
(define (ret) (return false))
", vm).expect("compile");
        let mut args = [Value::int(20).0];
        assert_eq!(entry(&c, vm, "fib", &mut args), 0);
        assert_eq!(Value(args[0]), Value::int(6765));
        let mut args = [Value::int(100).0];
        assert_eq!(entry(&c, vm, "sum", &mut args), 0);
        assert_eq!(Value(args[0]), Value::int(4950));
        let mut args = [Value::int(1 << 30).0];
        assert_eq!(entry(&c, vm, "sq", &mut args), 1, "a product past 48 bits fails");
        let mut args = [Value::int(7).0];
        assert_eq!(entry(&c, vm, "sq", &mut args), 0);
        assert_eq!(Value(args[0]), Value::int(49));
        let mut args = [Value::float(3.0).0];
        assert_eq!(entry(&c, vm, "half", &mut args), 0);
        assert_eq!(Value(args[0]), Value::float(1.5));
        let mut args = [Value::int(1).0];
        assert_eq!(entry(&c, vm, "half", &mut args), 1, "an int and a float is outside the subset");
        let mut args = [Value::NIL.0];
        assert_eq!(entry(&c, vm, "sq", &mut args), 1, "a nil operand fails");
        let mut args = [Value::int(2).0, Value::int(5).0];
        assert_eq!(entry(&c, vm, "lt", &mut args), 0);
        assert_eq!(Value(args[0]), Value::TRUE);
        let mut args = [Value::int(4).0, Value::int(4).0];
        assert_eq!(entry(&c, vm, "pick", &mut args), 0);
        assert_eq!(Value(args[0]), Value::NIL, "the if's nil branch");
        let mut args = [Value::int(4).0];
        assert_eq!(entry(&c, vm, "pick", &mut args), 2, "one argument for two parameters");
        let mut slot = [Value::NIL.0];
        assert_eq!(entry_n(&c, vm, "ret", &mut slot, 0), 0);
        assert_eq!(Value(slot[0]), Value::FALSE);
    }
}

#[cfg(test)]
mod bench_probe {
    use super::*;

    /// Wall time of the lowered `fib(30)` and `sum(N)`: run under callgrind for the Ir.
    #[test]
    fn bench_probe() {
        let c = compile(b"
(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))
(define (sum n) (let ((s 0) (i 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s))
").expect("compile");
        // SAFETY: compiled one-word functions, sealed executable.
        let fib: extern "rust-preserve-none" fn(i64) -> i64 = unsafe { std::mem::transmute(c.addrs["fib"]) };
        let sum: extern "rust-preserve-none" fn(i64) -> i64 = unsafe { std::mem::transmute(c.addrs["sum"]) };
        let t = std::time::Instant::now();
        let f = fib(std::hint::black_box(30));
        let tf = t.elapsed();
        let t = std::time::Instant::now();
        let s = sum(std::hint::black_box(100_000_000));
        let ts = t.elapsed();
        println!("clif fib(30)={f} {tf:?}; sum(1e8)={s} {ts:?}");
    }
}
