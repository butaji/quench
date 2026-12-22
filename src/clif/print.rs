//! The printer: a machine form (Cranelift IR written as Blocks) to machine code. QC decides
//! everything (regions, liveness, versions, the frame, folds: qc/kernel/clif.qc); this maps each form
//! to one Cranelift builder call and nothing else.
//!
//! ```text
//! (unit FUNC...)
//! FUNC  (func NAME SIG BLOCK...)                 the first block is the entry: its params are the function's
//! SIG   (CC (TYPE...) (TYPE...))                 CC: preserve-none | tail | system; TYPE: i8 i16 i32 i64 f32 f64
//! BLOCK (block LABEL (PARAM...) [cold] INST...)  PARAM: NAME (an i64) or (NAME TYPE)
//! INST  (= NAME OP ARG...)                       one result
//!       (= (NAME...) OP ARG...)                  several (calls, sadd_overflow)
//!       (OP ARG...)                              none (stores, terminators, var, def, count)
//! ```
//! An ARG is a value's name, an integer, a TYPE, condition code, FLAGS or a target `(LABEL ARG...)`.
//! FLAGS is a list of `trusted notrap aligned readonly can_move` and `(region N)`, Cranelift's alias
//! region of user id N. The ops (CLIF names): iconst TYPE N, f64const F (a float, or its bits as an integer); iadd isub imul
//! udiv sdiv urem srem band bor bxor ishl ushr sshr; clz ineg bnot; fadd fsub fmul fdiv; fneg sqrt
//! floor; icmp CC a b; fcmp CC a b; sadd_overflow ssub_overflow; select; bitcast ireduce uextend
//! sextend fcvt_from_sint fcvt_to_sint_sat TYPE a; load TYPE FLAGS addr OFF, uload8 uload16 uload32
//! sload8 sload16 sload32 FLAGS addr OFF; store istore8 istore16 istore32 FLAGS v addr OFF;
//! get_stack_pointer; func_addr NAME; call SIG NAME ARG...; call_indirect SIG f ARG...; return_call
//! SIG NAME ARG...; return_call_indirect SIG f ARG...; return ARG...; jump T; brif c T T; br_table
//! i T T...(the default first); trap N; var NAME TYPE, def NAME v, use NAME (cranelift-frontend's
//! SSA); count CLASS v (the census: `v` counts for CLASS if live code reads it).
//! A NAME that is no function of the unit is a host shim, called at its absolute address.

use crate::block::{Atom, Blocks, Ref};
use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use std::collections::{HashMap, HashSet};
use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{self, AbiParam, AliasRegionData, InstBuilder, MemFlagsData, Signature, TrapCode, Type, Value, types};
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};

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

/// A unit's functions by name, and the census: per class, the counted values live code reads.
pub struct Printed {
    pub funcs: Vec<(String, FuncId)>,
    pub census: HashMap<String, usize>,
}

/// Prints every `func` of `unit` (a form of `b`) into `module`, compiled.
pub fn print(b: &Blocks, unit: Ref, module: &mut Unit) -> R<Printed> {
    let funcs = kids(b, unit, "unit")?;
    let mut ids = Vec::with_capacity(funcs.len());
    for &f in funcs {
        let items = kids(b, f, "func")?;
        let [name, sig, ..] = items else { return Err(format!("func: {}", text(b, f))) };
        let name = sym(b, *name)?;
        ids.push((name.to_string(), module.declare(name, &signature(b, *sig, module)?)));
    }
    let (mut ctx, mut fctx) = (Context::new(), FunctionBuilderContext::new());
    let mut census = HashMap::new();
    for (&f, &(_, id)) in funcs.iter().zip(&ids) {
        let items = kids(b, f, "func")?;
        ctx.func.signature = signature(b, items[1], module)?;
        let builder = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let mut p = Fn { b, builder, module, vals: HashMap::new(), blocks: HashMap::new(), vars: HashMap::new(), sigs: HashMap::new(), refs: HashMap::new(), counted: Vec::new() };
        p.body(&items[2..]).map_err(|e| format!("{}: {e}", text(b, items[0])))?;
        let Fn { mut builder, counted, .. } = p;
        builder.seal_all_blocks();
        builder.finalize(module.target_config());
        let live = live_values(&ctx.func);
        for (class, v) in counted {
            if live.contains(&ctx.func.dfg.resolve_aliases(v)) {
                *census.entry(class).or_insert(0) += 1;
            }
        }
        module.define(id, &mut ctx)?;
        ctx.clear();
    }
    Ok(Printed { funcs: ids, census })
}

/// The values live code reads: what an effect (a branch, call, store, trap) needs, transitively.
fn live_values(func: &ir::Function) -> HashSet<Value> {
    let dfg = &func.dfg;
    let effect = |i| {
        let op = dfg.insts[i].opcode();
        op.is_branch() || op.is_terminator() || op.is_call() || op.is_return() || op.can_store() || op.can_trap() || op.other_side_effects() || dfg.inst_results(i).is_empty()
    };
    let mut live = HashSet::new();
    let mut work: Vec<_> = func.layout.blocks().flat_map(|bl| func.layout.block_insts(bl)).filter(|&i| effect(i)).collect();
    while let Some(i) = work.pop() {
        for v in dfg.inst_values(i) {
            let v = dfg.resolve_aliases(v);
            if live.insert(v) && let ir::ValueDef::Result(d, _) = dfg.value_def(v) {
                work.push(d);
            }
        }
    }
    live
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
        "i8" => types::I8,
        "i16" => types::I16,
        "i32" => types::I32,
        "i64" => types::I64,
        "f32" => types::F32,
        "f64" => types::F64,
        t => return Err(format!("no type {t}")),
    })
}

fn signature(b: &Blocks, r: Ref, module: &Unit) -> R<Signature> {
    let [cc, params, rets] = b.list(r).ok_or("a signature is (CC PARAMS RETS)")? else { return Err(format!("signature: {}", text(b, r))) };
    let mut sig = module.make_signature();
    sig.call_conv = match sym(b, *cc)? {
        "preserve-none" => CallConv::PreserveNone,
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
        "sgt" => IntCC::SignedGreaterThan,
        "sge" => IntCC::SignedGreaterThanOrEqual,
        "ult" => IntCC::UnsignedLessThan,
        "ule" => IntCC::UnsignedLessThanOrEqual,
        "ugt" => IntCC::UnsignedGreaterThan,
        "uge" => IntCC::UnsignedGreaterThanOrEqual,
        c => return Err(format!("no int condition {c}")),
    })
}

fn floatcc(c: &str) -> R<FloatCC> {
    Ok(match c {
        "eq" => FloatCC::Equal,
        "ne" => FloatCC::NotEqual,
        "lt" => FloatCC::LessThan,
        "le" => FloatCC::LessThanOrEqual,
        "gt" => FloatCC::GreaterThan,
        "ge" => FloatCC::GreaterThanOrEqual,
        "uno" => FloatCC::Unordered,
        "ord" => FloatCC::Ordered,
        c => return Err(format!("no float condition {c}")),
    })
}

/// One function being printed: the names of its values, blocks, variables and callees.
struct Fn<'a, 'f> {
    b: &'a Blocks,
    builder: FunctionBuilder<'f>,
    module: &'a mut Unit,
    vals: HashMap<&'a str, Value>,
    blocks: HashMap<&'a str, ir::Block>,
    vars: HashMap<&'a str, Variable>,
    sigs: HashMap<Ref, ir::SigRef>,
    refs: HashMap<&'a str, ir::FuncRef>,
    counted: Vec<(String, Value)>,
}

impl<'a> Fn<'a, '_> {
    fn body(&mut self, blocks: &'a [Ref]) -> R<()> {
        let b = self.b;
        // Every label first: a branch may name a block printed later.
        for &bl in blocks {
            let items = kids(b, bl, "block")?;
            let label = sym(b, *items.first().ok_or("block without a label")?)?;
            let block = self.builder.create_block();
            if items.get(2).and_then(|&c| b.sym(c)) == Some("cold") {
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
            let skip = if items.get(2).and_then(|&c| b.sym(c)) == Some("cold") { 3 } else { 2 };
            for &inst in &items[skip..] {
                self.inst(inst).map_err(|e| format!("{e}\n  in {}", text(b, inst)))?;
            }
        }
        Ok(())
    }

    /// FLAGS: `trusted notrap aligned readonly can_move` and `(region N)`, the alias region of user
    /// id N (accesses in different regions never alias: alias analysis forwards and removes loads).
    fn flags(&mut self, r: Ref) -> R<MemFlagsData> {
        let b = self.b;
        let mut f = MemFlagsData::new();
        for &w in b.list(r).ok_or_else(|| format!("flags: {}", text(b, r)))? {
            if let Some(&[h, n]) = b.list(w) && b.sym(h) == Some("region") {
                let user_id = u32::try_from(int(b, n)?).map_err(|e| format!("region: {e}"))?;
                let region = self.builder.func.dfg.alias_regions.insert(AliasRegionData { user_id, description: "".into() });
                f = f.with_alias_region(Some(region));
                continue;
            }
            f = match sym(b, w)? {
                "trusted" => f.with_notrap().with_aligned(),
                "notrap" => f.with_notrap(),
                "aligned" => f.with_aligned(),
                "readonly" => f.with_readonly(),
                "can_move" => f.with_can_move(),
                x => return Err(format!("no memory flag {x}")),
            };
        }
        Ok(f)
    }

    /// The value an operand names; an int operand is that i64 constant.
    fn val(&mut self, r: Ref) -> R<Value> {
        if let Ref::Int(i) = r { return Ok(self.builder.ins().iconst(types::I64, i)) }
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
        let (dsts, op, args): (&[Ref], &str, &[Ref]) = match items {
            [eq, dst, op, args @ ..] if b.sym(*eq) == Some("=") => (b.list(*dst).unwrap_or(std::slice::from_ref(dst)), sym(b, *op)?, args),
            [op, args @ ..] => (&[], sym(b, *op)?, args),
            [] => return Err("an empty instruction".into()),
        };
        let results = self.op(op, args)?;
        if results.len() < dsts.len() {
            return Err(format!("{op} gives {} results, {} named", results.len(), dsts.len()));
        }
        for (&d, v) in dsts.iter().zip(results) {
            self.vals.insert(sym(b, d)?, v);
        }
        Ok(())
    }

    /// The results of `op` on `args`.
    fn op(&mut self, op: &str, a: &'a [Ref]) -> R<Vec<Value>> {
        let b = self.b;
        let arg = |i: usize| a.get(i).copied().ok_or_else(|| format!("{op}: missing argument {i}"));
        let v = |s: &mut Self, i: usize| s.val(arg(i)?);
        let one = |x: Value| Ok(vec![x]);
                match op {
            "iconst" => {
                let (t, n) = (ty(b, arg(0)?)?, int(b, arg(1)?)?);
                one(self.builder.ins().iconst(t, n))
            }
            "f64const" => {
                let f = match b.atom(arg(0)?) {
                    Atom::Float(f) => f,
                    _ => f64::from_bits(int(b, arg(0)?)? as u64),
                };
                one(self.builder.ins().f64const(f))
            }
            "iadd" | "isub" | "imul" | "udiv" | "sdiv" | "urem" | "srem" | "band" | "bor" | "bxor" | "ishl" | "ushr" | "sshr" | "fadd" | "fsub" | "fmul" | "fdiv" => {
                let (x, y) = (v(self, 0)?, v(self, 1)?);
                let i = self.builder.ins();
                one(match op {
                    "iadd" => i.iadd(x, y),
                    "isub" => i.isub(x, y),
                    "imul" => i.imul(x, y),
                    "udiv" => i.udiv(x, y),
                    "sdiv" => i.sdiv(x, y),
                    "urem" => i.urem(x, y),
                    "srem" => i.srem(x, y),
                    "band" => i.band(x, y),
                    "bor" => i.bor(x, y),
                    "bxor" => i.bxor(x, y),
                    "ishl" => i.ishl(x, y),
                    "ushr" => i.ushr(x, y),
                    "sshr" => i.sshr(x, y),
                    "fadd" => i.fadd(x, y),
                    "fsub" => i.fsub(x, y),
                    "fmul" => i.fmul(x, y),
                    _ => i.fdiv(x, y),
                })
            }
            "clz" | "ineg" | "bnot" | "fneg" | "sqrt" | "floor" => {
                let x = v(self, 0)?;
                let i = self.builder.ins();
                one(match op {
                    "clz" => i.clz(x),
                    "ineg" => i.ineg(x),
                    "bnot" => i.bnot(x),
                    "fneg" => i.fneg(x),
                    "sqrt" => i.sqrt(x),
                    _ => i.floor(x),
                })
            }
            "icmp" => {
                let (cc, x, y) = (intcc(sym(b, arg(0)?)?)?, v(self, 1)?, v(self, 2)?);
                one(self.builder.ins().icmp(cc, x, y))
            }
            "fcmp" => {
                let (cc, x, y) = (floatcc(sym(b, arg(0)?)?)?, v(self, 1)?, v(self, 2)?);
                one(self.builder.ins().fcmp(cc, x, y))
            }
            "sadd_overflow" | "ssub_overflow" => {
                let (x, y) = (v(self, 0)?, v(self, 1)?);
                let (s, o) = if op == "sadd_overflow" { self.builder.ins().sadd_overflow(x, y) } else { self.builder.ins().ssub_overflow(x, y) };
                Ok(vec![s, o])
            }
            "select" => {
                let (c, x, y) = (v(self, 0)?, v(self, 1)?, v(self, 2)?);
                one(self.builder.ins().select(c, x, y))
            }
            "bitcast" | "ireduce" | "uextend" | "sextend" | "fcvt_from_sint" | "fcvt_to_sint_sat" => {
                let (t, x) = (ty(b, arg(0)?)?, v(self, 1)?);
                let i = self.builder.ins();
                one(match op {
                    "bitcast" => i.bitcast(t, MemFlagsData::new(), x),
                    "ireduce" => i.ireduce(t, x),
                    "uextend" => i.uextend(t, x),
                    "sextend" => i.sextend(t, x),
                    "fcvt_from_sint" => i.fcvt_from_sint(t, x),
                    _ => i.fcvt_to_sint_sat(t, x),
                })
            }
            "load" => {
                let (t, f, at, off) = (ty(b, arg(0)?)?, self.flags(arg(1)?)?, v(self, 2)?, offset(b, arg(3)?)?);
                one(self.builder.ins().load(t, f, at, off))
            }
            "uload8" | "uload16" | "uload32" | "sload8" | "sload16" | "sload32" => {
                let (f, at, off) = (self.flags(arg(0)?)?, v(self, 1)?, offset(b, arg(2)?)?);
                let i = self.builder.ins();
                one(match op {
                    "uload8" => i.uload8(types::I64, f, at, off),
                    "uload16" => i.uload16(types::I64, f, at, off),
                    "uload32" => i.uload32(f, at, off),
                    "sload8" => i.sload8(types::I64, f, at, off),
                    "sload16" => i.sload16(types::I64, f, at, off),
                    _ => i.sload32(f, at, off),
                })
            }
            "store" | "istore8" | "istore16" | "istore32" => {
                let (f, x, at, off) = (self.flags(arg(0)?)?, v(self, 1)?, v(self, 2)?, offset(b, arg(3)?)?);
                let i = self.builder.ins();
                match op {
                    "store" => i.store(f, x, at, off),
                    "istore8" => i.istore8(f, x, at, off),
                    "istore16" => i.istore16(f, x, at, off),
                    _ => i.istore32(f, x, at, off),
                };
                Ok(vec![])
            }
            "get_stack_pointer" => one(self.builder.ins().get_stack_pointer(types::I64)),
            "func_addr" => {
                let f = self.func(arg(0)?, arg(1)?)?;
                one(self.builder.ins().func_addr(types::I64, f))
            }
            "call" | "return_call" => {
                let f = self.func(arg(0)?, arg(1)?)?;
                let xs = self.vals(&a[2..])?;
                if op == "return_call" {
                    self.builder.ins().return_call(f, &xs);
                    return Ok(vec![]);
                }
                let call = self.builder.ins().call(f, &xs);
                Ok(self.builder.inst_results(call).to_vec())
            }
            "call_indirect" | "return_call_indirect" => {
                let (s, f) = (self.sig(arg(0)?)?, v(self, 1)?);
                let xs = self.vals(&a[2..])?;
                if op == "return_call_indirect" {
                    self.builder.ins().return_call_indirect(s, f, &xs);
                    return Ok(vec![]);
                }
                let call = self.builder.ins().call_indirect(s, f, &xs);
                Ok(self.builder.inst_results(call).to_vec())
            }
            "return" => {
                let xs = self.vals(a)?;
                self.builder.ins().return_(&xs);
                Ok(vec![])
            }
            "jump" => {
                let (to, xs) = self.target(arg(0)?)?;
                self.builder.ins().jump(to, &xs);
                Ok(vec![])
            }
            "brif" => {
                let c = v(self, 0)?;
                let ((t, ta), (e, ea)) = (self.target(arg(1)?)?, self.target(arg(2)?)?);
                self.builder.ins().brif(c, t, &ta, e, &ea);
                Ok(vec![])
            }
            "br_table" => {
                let i = v(self, 0)?;
                let mut calls = Vec::with_capacity(a.len() - 1);
                for &t in &a[1..] {
                    let (to, xs) = self.target(t)?;
                    calls.push(self.builder.func.dfg.block_call(to, &xs));
                }
                let default = calls.first().copied().ok_or("br_table without a default")?;
                let jt = self.builder.create_jump_table(ir::JumpTableData::new(default, &calls[1..]));
                self.builder.ins().br_table(i, jt);
                Ok(vec![])
            }
            "trap" => {
                let code = u8::try_from(int(b, arg(0)?)?).ok().and_then(TrapCode::user).ok_or("trap: a user code 1..=255")?;
                self.builder.ins().trap(code);
                Ok(vec![])
            }
            "var" => {
                let (name, t) = (sym(b, arg(0)?)?, ty(b, arg(1)?)?);
                let var = self.builder.declare_var(t);
                self.vars.insert(name, var);
                Ok(vec![])
            }
            "def" => {
                let (name, x) = (sym(b, arg(0)?)?, v(self, 1)?);
                let var = *self.vars.get(name).ok_or_else(|| format!("no variable {name}"))?;
                self.builder.def_var(var, x);
                Ok(vec![])
            }
            "use" => {
                let name = sym(b, arg(0)?)?;
                let var = *self.vars.get(name).ok_or_else(|| format!("no variable {name}"))?;
                one(self.builder.use_var(var))
            }
            "count" => {
                let (class, x) = (sym(b, arg(0)?)?.to_string(), v(self, 1)?);
                self.counted.push((class, x));
                Ok(vec![])
            }
            _ => Err(format!("no machine op {op}")),
        }
    }
}

fn offset(b: &Blocks, r: Ref) -> R<i32> {
    i32::try_from(int(b, r)?).map_err(|e| format!("offset: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let linked = module.link(&mut crate::clif::code::global()).unwrap();
        let addr = linked.addr(printed.funcs[0].1);
        // SAFETY: the linked code is `fib` of the system convention, sealed executable.
        let fib: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(addr) };
        assert_eq!(fib(20), 6765);
    }
}
