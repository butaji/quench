//! The printer: a machine form (Cranelift IR written as Blocks) to machine code. QC decides
//! everything (regions, liveness, versions, the frame, folds: qc/kernel/clif.qc); this maps each form
//! to one Cranelift builder call and nothing else.
//!
//! ```text
//! (unit FUNC...)
//! FUNC  (func NAME SIG BLOCK...)                 the first block is the entry: its params are the function's
//! SIG   (CC (TYPE...) (TYPE...))                 CC: tail | system; TYPE: i64 f64
//! BLOCK (block LABEL (PARAM...) [cold] INST...)  PARAM: NAME (an i64) or (NAME TYPE)
//! INST  (= NAME OP ARG...)                       one result
//!       (OP ARG...)                              none (stores, terminators)
//! ```
//! An ARG is a value's name, an integer, a TYPE, a condition code, FLAGS (`trusted`, `readonly`) or a
//! target `(LABEL ARG...)`. A NAME that is no function of the unit is a host shim, called at its
//! absolute address.

use crate::block::{Atom, Blocks, Ref};
use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, MemFlagsData, Signature, TrapCode, Type, Value, types};
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use std::collections::HashMap;

/// The target code is printed for: the host, with the flags the printer relies on.
pub fn isa() -> R<cranelift_codegen::isa::OwnedTargetIsa> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        // Cranelift's x64 tail calls (every handler and region dispatch) need frame pointers: without
        // them it panics in emit ("the current implementation relies on them being present").
        ("preserve_frame_pointers", "true"),
        ("enable_alias_analysis", "true"),
        ("enable_verifier", "false"),
    ] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(cranelift_codegen::settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// Prints every `func` of `unit` (a form of `b`) into `module`, compiled; the functions by name.
pub fn print(b: &Blocks, unit: Ref, module: &mut Unit) -> R<Vec<(String, FuncId)>> {
    let funcs = kids(b, unit, "unit")?;
    let mut ids = Vec::with_capacity(funcs.len());
    for &f in funcs {
        let items = kids(b, f, "func")?;
        let [name, sig, ..] = items else { return Err(format!("func: {}", text(b, f))) };
        let name = sym(b, *name)?;
        ids.push((name.to_string(), module.declare(name, &signature(b, *sig, module)?)));
    }
    let (mut ctx, mut fctx) = (Context::new(), FunctionBuilderContext::new());
    for (&f, &(_, id)) in funcs.iter().zip(&ids) {
        let items = kids(b, f, "func")?;
        ctx.func.signature = signature(b, items[1], module)?;
        let builder = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let mut p = Fn { b, builder, module, vals: HashMap::new(), blocks: HashMap::new(), sigs: HashMap::new(), refs: HashMap::new() };
        p.body(&items[2..]).map_err(|e| format!("{}: {e}", text(b, items[0])))?;
        let Fn { mut builder, .. } = p;
        builder.seal_all_blocks();
        builder.finalize(module.target_config());
        module.define(id, &mut ctx)?;
        ctx.clear();
    }
    Ok(ids)
}

fn text(b: &Blocks, r: Ref) -> String {
    let mut s = String::new();
    b.write(r, &mut s);
    s
}

fn sym(b: &Blocks, r: Ref) -> R<&str> {
    b.sym(r).ok_or_else(|| format!("not a name: {}", text(b, r)))
}

/// The arguments of the form `(head ...)`.
fn kids<'a>(b: &'a Blocks, r: Ref, head: &str) -> R<&'a [Ref]> {
    match b.form(r) {
        Some((h, items)) if h == head => Ok(items),
        _ => Err(format!("expected ({head} ...), got {}", text(b, r))),
    }
}

fn int(b: &Blocks, r: Ref) -> R<i64> {
    match b.atom(r) {
        Atom::Int(i) => Ok(i),
        Atom::Bool(t) => Ok(i64::from(t)),
        _ => Err(format!("not an integer: {}", text(b, r))),
    }
}

fn ty(b: &Blocks, r: Ref) -> R<Type> {
    Ok(match sym(b, r)? {
        "i64" => types::I64,
        "f64" => types::F64,
        t => return Err(format!("no type {t}")),
    })
}

fn signature(b: &Blocks, r: Ref, module: &Unit) -> R<Signature> {
    let [cc, params, rets] = b.list(r).ok_or("a signature is (CC PARAMS RETS)")? else { return Err(format!("signature: {}", text(b, r))) };
    let mut sig = module.make_signature();
    sig.call_conv = match sym(b, *cc)? {
        "tail" => CallConv::Tail,
        "system" => sig.call_conv,
        c => return Err(format!("no calling convention {c}")),
    };
    let abi = |l: Ref| b.list(l).unwrap_or_default().iter().map(|&t| ty(b, t).map(AbiParam::new)).collect::<R<Vec<_>>>();
    sig.params = abi(*params)?;
    sig.returns = abi(*rets)?;
    Ok(sig)
}

fn intcc(c: &str) -> R<IntCC> {
    Ok(match c {
        "eq" => IntCC::Equal,
        "ne" => IntCC::NotEqual,
        "slt" => IntCC::SignedLessThan,
        "sle" => IntCC::SignedLessThanOrEqual,
        "sge" => IntCC::SignedGreaterThanOrEqual,
        "ult" => IntCC::UnsignedLessThan,
        "ule" => IntCC::UnsignedLessThanOrEqual,
        c => return Err(format!("no int condition {c}")),
    })
}

fn floatcc(c: &str) -> R<FloatCC> {
    Ok(match c {
        "eq" => FloatCC::Equal,
        "lt" => FloatCC::LessThan,
        c => return Err(format!("no float condition {c}")),
    })
}

/// The `i`th argument of the instruction `op`.
fn arg(op: &str, a: &[Ref], i: usize) -> R<Ref> {
    a.get(i).copied().ok_or_else(|| format!("{op}: missing argument {i}"))
}

/// FLAGS: `trusted` (not trapping, aligned) and `readonly`.
fn flags(b: &Blocks, r: Ref) -> R<MemFlagsData> {
    let mut f = MemFlagsData::new();
    for &w in b.list(r).ok_or_else(|| format!("flags: {}", text(b, r)))? {
        f = match sym(b, w)? {
            "trusted" => f.with_notrap().with_aligned(),
            "readonly" => f.with_readonly(),
            x => return Err(format!("no memory flag {x}")),
        };
    }
    Ok(f)
}

fn offset(b: &Blocks, r: Ref) -> R<i32> {
    i32::try_from(int(b, r)?).map_err(|e| format!("offset: {e}"))
}

/// A two-operand builder call, by the form's op name.
type Binary = fn(&mut FunctionBuilder<'_>, Value, Value) -> Value;
/// A type-taking one-operand builder call.
type Convert = fn(&mut FunctionBuilder<'_>, Type, Value) -> Value;

fn binary(op: &str) -> Option<Binary> {
    Some(match op {
        "iadd" => |b, x, y| b.ins().iadd(x, y),
        "isub" => |b, x, y| b.ins().isub(x, y),
        "imul" => |b, x, y| b.ins().imul(x, y),
        "sdiv" => |b, x, y| b.ins().sdiv(x, y),
        "srem" => |b, x, y| b.ins().srem(x, y),
        "band" => |b, x, y| b.ins().band(x, y),
        "bor" => |b, x, y| b.ins().bor(x, y),
        "bxor" => |b, x, y| b.ins().bxor(x, y),
        "ishl" => |b, x, y| b.ins().ishl(x, y),
        "ushr" => |b, x, y| b.ins().ushr(x, y),
        "sshr" => |b, x, y| b.ins().sshr(x, y),
        "fadd" => |b, x, y| b.ins().fadd(x, y),
        "fsub" => |b, x, y| b.ins().fsub(x, y),
        "fmul" => |b, x, y| b.ins().fmul(x, y),
        "fdiv" => |b, x, y| b.ins().fdiv(x, y),
        _ => return None,
    })
}

fn convert(op: &str) -> Option<Convert> {
    Some(match op {
        "bitcast" => |b, t, x| b.ins().bitcast(t, MemFlagsData::new(), x),
        "uextend" => |b, t, x| b.ins().uextend(t, x),
        "fcvt_from_sint" => |b, t, x| b.ins().fcvt_from_sint(t, x),
        "fcvt_to_sint_sat" => |b, t, x| b.ins().fcvt_to_sint_sat(t, x),
        _ => return None,
    })
}

/// One function being printed: the names of its values, blocks and callees.
struct Fn<'a, 'f> {
    b: &'a Blocks,
    builder: FunctionBuilder<'f>,
    module: &'a mut Unit,
    vals: HashMap<&'a str, Value>,
    blocks: HashMap<&'a str, ir::Block>,
    sigs: HashMap<Ref, ir::SigRef>,
    refs: HashMap<&'a str, ir::FuncRef>,
}

fn is_cold(b: &Blocks, items: &[Ref]) -> bool {
    items.get(2).and_then(|&c| b.sym(c)) == Some("cold")
}

impl<'a> Fn<'a, '_> {
    fn body(&mut self, blocks: &'a [Ref]) -> R<()> {
        let b = self.b;
        // Every label first: a branch may name a block printed later.
        for &bl in blocks {
            let items = kids(b, bl, "block")?;
            let label = sym(b, *items.first().ok_or("block without a label")?)?;
            let block = self.builder.create_block();
            if is_cold(b, items) {
                self.builder.set_cold_block(block);
            }
            self.blocks.insert(label, block);
        }
        for (i, &bl) in blocks.iter().enumerate() {
            let items = kids(b, bl, "block")?;
            let block = self.blocks[sym(b, items[0])?];
            let params = b.list(*items.get(1).ok_or("block without params")?).unwrap_or_default();
            if i == 0 {
                self.builder.append_block_params_for_function_params(block);
            }
            for (j, &p) in params.iter().enumerate() {
                let (name, t) = match b.list(p) {
                    Some(&[n, t]) => (sym(b, n)?, ty(b, t)?),
                    _ => (sym(b, p)?, types::I64),
                };
                let v = if i == 0 { self.builder.block_params(block)[j] } else { self.builder.append_block_param(block, t) };
                self.vals.insert(name, v);
            }
            self.builder.switch_to_block(block);
            let skip = if is_cold(b, items) { 3 } else { 2 };
            for &inst in &items[skip..] {
                self.inst(inst).map_err(|e| format!("{e}\n  in {}", text(b, inst)))?;
            }
        }
        Ok(())
    }

    /// The value an operand names; an int operand is that i64 constant.
    fn val(&mut self, r: Ref) -> R<Value> {
        if let Ref::Int(i) = r {
            return Ok(self.builder.ins().iconst(types::I64, i));
        }
        let name = sym(self.b, r)?;
        self.vals.get(name).copied().ok_or_else(|| format!("no value {name}"))
    }

    fn vals(&mut self, rs: &[Ref]) -> R<Vec<Value>> {
        rs.iter().map(|&r| self.val(r)).collect()
    }

    fn sig(&mut self, r: Ref) -> R<ir::SigRef> {
        if let Some(&s) = self.sigs.get(&r) {
            return Ok(s);
        }
        let s = self.builder.import_signature(signature(self.b, r, self.module)?);
        self.sigs.insert(r, s);
        Ok(s)
    }

    /// The callee `name`: a function of the unit (a relative call), else the host's shim.
    fn func(&mut self, sig: Ref, name: Ref) -> R<ir::FuncRef> {
        let name = sym(self.b, name)?;
        if let Some(&f) = self.refs.get(name) {
            return Ok(f);
        }
        let id = match self.module.id(name) {
            Some(id) => id,
            None => self.module.declare_shim(name, &signature(self.b, sig, self.module)?)?,
        };
        let f = self.module.func_ref(id, self.builder.func);
        self.refs.insert(name, f);
        Ok(f)
    }

    /// A branch target `(LABEL ARG...)`.
    fn target(&mut self, r: Ref) -> R<(ir::Block, Vec<ir::BlockArg>)> {
        let items = self.b.list(r).ok_or_else(|| format!("target: {}", text(self.b, r)))?;
        let label = sym(self.b, items[0])?;
        let block = *self.blocks.get(label).ok_or_else(|| format!("no block {label}"))?;
        Ok((block, self.vals(&items[1..])?.into_iter().map(ir::BlockArg::Value).collect()))
    }

    fn inst(&mut self, inst: Ref) -> R<()> {
        let b = self.b;
        let items = b.list(inst).ok_or("an instruction is a list")?;
        let (dst, op, args) = match items {
            [eq, dst, op, args @ ..] if b.sym(*eq) == Some("=") => (Some(sym(b, *dst)?), sym(b, *op)?, args),
            [op, args @ ..] => (None, sym(b, *op)?, args),
            [] => return Err("an empty instruction".into()),
        };
        let results = self.op(op, args)?;
        match (dst, results.first()) {
            (Some(d), Some(&v)) => {
                self.vals.insert(d, v);
            }
            (Some(_), None) => return Err(format!("{op} gives no result")),
            (None, _) => {}
        }
        Ok(())
    }

    /// The results of the instruction `op` on `a`.
    fn op(&mut self, op: &str, a: &[Ref]) -> R<Vec<Value>> {
        let b = self.b;
        if let Some(f) = binary(op) {
            let (x, y) = (self.val(arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?);
            return Ok(vec![f(&mut self.builder, x, y)]);
        }
        if let Some(f) = convert(op) {
            let (t, x) = (ty(b, arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?);
            return Ok(vec![f(&mut self.builder, t, x)]);
        }
        match op {
            "call" | "call_indirect" => self.call(op, a),
            "store" | "istore8" => self.store(op, a).map(|()| vec![]),
            "return" | "return_call_indirect" | "jump" | "brif" | "trap" => self.exit(op, a).map(|()| vec![]),
            _ => self.value(op, a).map(|v| vec![v]),
        }
    }

    /// The value of a form that makes one: constants, comparisons, loads, a function's address.
    fn value(&mut self, op: &str, a: &[Ref]) -> R<Value> {
        let b = self.b;
        let n = |i| arg(op, a, i);
        Ok(match op {
            "iconst" => self.builder.ins().iconst(ty(b, n(0)?)?, int(b, n(1)?)?),
            "f64const" => {
                let f = match b.atom(n(0)?) {
                    Atom::Float(f) => f,
                    _ => f64::from_bits(int(b, n(0)?)? as u64),
                };
                self.builder.ins().f64const(f)
            }
            "ineg" => self.val(n(0)?).map(|x| self.builder.ins().ineg(x))?,
            "icmp" => {
                let (cc, x, y) = (intcc(sym(b, n(0)?)?)?, self.val(n(1)?)?, self.val(n(2)?)?);
                self.builder.ins().icmp(cc, x, y)
            }
            "fcmp" => {
                let (cc, x, y) = (floatcc(sym(b, n(0)?)?)?, self.val(n(1)?)?, self.val(n(2)?)?);
                self.builder.ins().fcmp(cc, x, y)
            }
            "load" => {
                let (t, f, at, off) = (ty(b, n(0)?)?, flags(b, n(1)?)?, self.val(n(2)?)?, offset(b, n(3)?)?);
                self.builder.ins().load(t, f, at, off)
            }
            "uload8" => {
                let (f, at, off) = (flags(b, n(0)?)?, self.val(n(1)?)?, offset(b, n(2)?)?);
                self.builder.ins().uload8(types::I64, f, at, off)
            }
            "func_addr" => self.func(n(0)?, n(1)?).map(|f| self.builder.ins().func_addr(types::I64, f))?,
            _ => return Err(format!("no machine op {op}")),
        })
    }

    /// A call of a function or of a signature: its results.
    fn call(&mut self, op: &str, a: &[Ref]) -> R<Vec<Value>> {
        let call = if op == "call" {
            let f = self.func(arg(op, a, 0)?, arg(op, a, 1)?)?;
            let xs = self.vals(&a[2..])?;
            self.builder.ins().call(f, &xs)
        } else {
            let (s, f) = (self.sig(arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?);
            let xs = self.vals(&a[2..])?;
            self.builder.ins().call_indirect(s, f, &xs)
        };
        Ok(self.builder.inst_results(call).to_vec())
    }

    /// `store FLAGS v addr OFF`, `istore8 FLAGS v addr OFF`.
    fn store(&mut self, op: &str, a: &[Ref]) -> R<()> {
        let b = self.b;
        let (f, x, at, off) = (flags(b, arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?, self.val(arg(op, a, 2)?)?, offset(b, arg(op, a, 3)?)?);
        let i = self.builder.ins();
        if op == "store" {
            i.store(f, x, at, off);
        } else {
            i.istore8(f, x, at, off);
        }
        Ok(())
    }

    /// The forms that end a block, and `trap N` (a user trap code 1..=255).
    fn exit(&mut self, op: &str, a: &[Ref]) -> R<()> {
        let b = self.b;
        match op {
            "return" => {
                let xs = self.vals(a)?;
                self.builder.ins().return_(&xs);
            }
            "return_call_indirect" => {
                let (s, f) = (self.sig(arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?);
                let xs = self.vals(&a[2..])?;
                self.builder.ins().return_call_indirect(s, f, &xs);
            }
            "jump" => {
                let (to, xs) = self.target(arg(op, a, 0)?)?;
                self.builder.ins().jump(to, &xs);
            }
            "brif" => {
                let c = self.val(arg(op, a, 0)?)?;
                let ((t, ta), (e, ea)) = (self.target(arg(op, a, 1)?)?, self.target(arg(op, a, 2)?)?);
                self.builder.ins().brif(c, t, &ta, e, &ea);
            }
            _ => {
                let code = u8::try_from(int(b, arg(op, a, 0)?)?).ok().and_then(TrapCode::user).ok_or("trap: a user code 1..=255")?;
                self.builder.ins().trap(code);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clif::code::Arena;

    /// fib in the machine form, called through the system convention.
    const FIB: &str = "(unit (func fib (system (i64) (i64))
      (block entry (n)
        (= two iconst i64 2)
        (= small icmp slt n two)
        (brif small (done n) (more)))
      (block more ()
        (= one iconst i64 1)
        (= a isub n one)
        (= b isub a one)
        (= fa call (system (i64) (i64)) fib a)
        (= fb call (system (i64) (i64)) fib b)
        (= s iadd fa fb)
        (jump (done s)))
      (block done ((r i64)) (return r))))";

    #[test]
    fn prints_and_runs_fib() {
        let mut b = Blocks::default();
        let unit = b.of_value(&crate::kernel::read(FIB.as_bytes()).unwrap()[0]);
        let mut module = Unit::new(isa().unwrap(), []);
        let printed = print(&b, unit, &mut module).unwrap();
        let mut arena = Arena::fixed(0x4000_0000_0000, 1 << 20, 0).unwrap();
        let linked = module.link(&mut arena).unwrap();
        let addr = linked.addr(printed[0].1);
        // SAFETY: the linked code is `fib` of the system convention, in the arena that outlives the call.
        let fib: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(addr) };
        assert_eq!(fib(20), 6765);
    }
}
