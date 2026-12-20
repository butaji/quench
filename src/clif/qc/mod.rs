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
use lower::{Callee, Lower, defines, signature};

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
    for (k, v) in [("opt_level", "speed"), ("enable_alias_analysis", "true"), ("enable_verifier", "false")] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// The compiled functions of a source: each `define`'s name and its address in the global arena.
pub struct Compiled {
    pub addrs: FastMap<String, usize>,
    /// The linked block (kept: the code lives as long as the arena says).
    pub linked: Linked,
}

/// Compiles every `define` of `src` (integer words, see `lower`) into the global code arena.
pub fn compile(src: &[u8]) -> R<Compiled> {
    let (store, forms) = expand(src)?;
    let defs = defines(&store, &forms)?;
    let mut unit = Unit::new(make_isa()?, []);
    let mut funcs: FastMap<String, Callee> = FastMap::default();
    let mut ids: Vec<(FuncId, usize)> = Vec::new();
    for d in &defs {
        let sig = signature(&unit, d.params.len());
        let id = unit.declare(d.name, &sig);
        funcs.insert(d.name.to_string(), Callee { id, arity: d.params.len() });
        ids.push((id, d.params.len()));
    }
    let mut fctx = FunctionBuilderContext::new();
    for d in &defs {
        let callee = funcs[d.name];
        let mut ctx = Context::new();
        ctx.func.signature = signature(&unit, d.params.len());
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            let args = b.block_params(entry).to_vec();
            let mut lw = Lower::new(&mut b, &store, &unit, &funcs);
            lw.params(d, &args);
            let v = lw.body(d.body).map_err(|e| format!("{}: {e}", d.name))?;
            lw.finish(v);
            b.seal_all_blocks();
            let target = unit.target_config();
            b.finalize(target);
        }
        unit.define(callee.id, &mut ctx).map_err(|e| format!("{}: {e}", d.name))?;
    }
    let mut arena = code::global();
    let linked = unit.link(&mut arena)?;
    let addrs = defs.iter().map(|d| (d.name.to_string(), linked.addr(funcs[d.name].id))).collect();
    drop(arena);
    Ok(Compiled { addrs, linked })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address of `name` as a one-word function.
    fn f1(c: &Compiled, name: &str) -> extern "C" fn(i64) -> i64 {
        // SAFETY: the address is a compiled function of one i64 word, sealed executable.
        unsafe { std::mem::transmute::<usize, extern "C" fn(i64) -> i64>(c.addrs[name]) }
    }

    fn f2(c: &Compiled, name: &str) -> extern "C" fn(i64, i64) -> i64 {
        // SAFETY: as `f1`, for two words.
        unsafe { std::mem::transmute::<usize, extern "C" fn(i64, i64) -> i64>(c.addrs[name]) }
    }

    const SRC: &[u8] = b"
(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))
(define (sum n) (let ((s 0) (i 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s))
(define (root n) (do (let ((r -1)) (while (< 0 1) (return 7)) r)))
(define (pick a b) (let ((m (if (< a b) a b))) (* m 2)))
";

    #[test]
    fn lowers_recursion_loops_and_returns() {
        let c = compile(SRC).expect("compile");
        assert_eq!(f1(&c, "fib")(20), 6765);
        assert_eq!(f1(&c, "sum")(100), 4950);
        assert_eq!(f1(&c, "root")(0), 7);
        assert_eq!(f2(&c, "pick")(3, 9), 6);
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
        let fib: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(c.addrs["fib"]) };
        let sum: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(c.addrs["sum"]) };
        let t = std::time::Instant::now();
        let f = fib(std::hint::black_box(30));
        let tf = t.elapsed();
        let t = std::time::Instant::now();
        let s = sum(std::hint::black_box(100_000_000));
        let ts = t.elapsed();
        println!("clif fib(30)={f} {tf:?}; sum(1e8)={s} {ts:?}");
    }
}
