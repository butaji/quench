
use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use crate::kernel::Value as Datum;
use crate::kernel::write;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{self, AbiParam, ExternalName, GlobalValueData, InstBuilder, MemFlagsData, Signature, TrapCode, Type, UserExternalName, Value, immediates::Imm64, types};
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use std::collections::HashMap;

pub fn isa() -> R<cranelift_codegen::isa::OwnedTargetIsa> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        ("preserve_frame_pointers", "true"),
        ("enable_alias_analysis", "true"),
        ("enable_verifier", "false"),
    ] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(cranelift_codegen::settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// UNIT is (unit FUNC...), each FUNC a (func NAME SIG BLOCK...), its text, or the path of a file holding its text. Only a function whose text has no kept body is read and built.
pub fn print(unit: &Datum, module: &mut Unit) -> R<Vec<(String, FuncId)>> {
    let text = |f: &Datum| match f { Datum::Sym(t) if t.starts_with('(') => Ok(t.to_string()), Datum::Sym(p) => std::fs::read_to_string(&**p).map_err(|e| format!("{p}: {e}")), f => Ok(write(f)) };
    let texts = kids(unit, "unit")?.into_iter().map(text).collect::<R<Vec<String>>>()?;
    let mut ids = Vec::with_capacity(texts.len());
    for t in &texts {
        let head = crate::kernel::read(format!("{})", &t[..t.find(" (block").unwrap_or(t.len() - 1)]).as_bytes())?;
        let [name, sig] = head.first().map(|h| kids(h, "func")).transpose()?.unwrap_or_default()[..] else { return Err(format!("func: {t}")) };
        let name = sym(name)?;
        ids.push((name.to_string(), module.declare(name, &signature(sig, module)?)));
    }
    let mut fctx = FunctionBuilderContext::new();
    let mut built = Vec::new();
    for (t, &(_, id)) in texts.iter().zip(&ids) {
        let Some(file) = module.kept(id, std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), t))? else { continue };
        let f = crate::kernel::read(t.as_bytes())?.pop().ok_or("an empty function")?;
        let items = kids(&f, "func")?;
        let mut func = ir::Function::with_name_signature(ir::UserFuncName::default(), signature(items[1], module)?);
        let builder = FunctionBuilder::new(&mut func, &mut fctx);
        let mut p = Fn { builder, module, vals: HashMap::new(), blocks: HashMap::new() };
        p.body(&items[2..]).map_err(|e| format!("{}: {e}", write(items[0])))?;
        let Fn { mut builder, module, .. } = p;
        builder.seal_all_blocks();
        builder.finalize(module.target_config());
        built.push((id, func, file));
    }
    module.define_all(built)?;
    Ok(ids)
}

fn sname(v: &Datum) -> Option<&str> {
    match v {
        Datum::Sym(s) if s.as_ref() != "#t" && s.as_ref() != "#f" => Some(s.as_ref()),
        _ => None,
    }
}

fn sym(v: &Datum) -> R<&str> {
    sname(v).ok_or_else(|| format!("not a name: {}", write(v)))
}

fn list(v: &Datum) -> Option<Vec<&Datum>> {
    let Datum::Pair(_) = v else { return None };
    let (mut out, mut rest) = (Vec::new(), v);
    while let Datum::Pair(p) = rest {
        out.push(&p.0);
        rest = &p.1;
    }
    Some(out)
}

fn kids<'a>(v: &'a Datum, head: &str) -> R<Vec<&'a Datum>> {
    let items = list(v).unwrap_or_default();
    match items.split_first() {
        Some((&h, args)) if sname(h) == Some(head) => Ok(args.to_vec()),
        _ => Err(format!("expected ({head} ...), got {}", write(v))),
    }
}

fn int(v: &Datum) -> R<i64> {
    match v {
        Datum::Int(i) => Ok(*i),
        Datum::Sym(s) if s.as_ref() == "#t" => Ok(1),
        Datum::Sym(s) if s.as_ref() == "#f" => Ok(0),
        _ => Err(format!("not an integer: {}", write(v))),
    }
}

fn ty(v: &Datum) -> R<Type> {
    Ok(match sym(v)? {
        "i64" => types::I64,
        "f64" => types::F64,
        t => return Err(format!("no type {t}")),
    })
}

fn signature(v: &Datum, module: &Unit) -> R<Signature> {
    let items = list(v).ok_or("a signature is (CC PARAMS RETS)")?;
    let [cc, params, rets] = items.as_slice() else { return Err(format!("signature: {}", write(v))) };
    let mut sig = module.make_signature();
    sig.call_conv = match sym(cc)? {
        "tail" => CallConv::Tail,
        "system" => sig.call_conv,
        "keep" => CallConv::PreserveAll,
        c => return Err(format!("no calling convention {c}")),
    };
    let abi = |l: &Datum| list(l).unwrap_or_default().iter().map(|&t| ty(t).map(AbiParam::new)).collect::<R<Vec<_>>>();
    sig.params = abi(params)?;
    sig.returns = abi(rets)?;
    Ok(sig)
}

fn arg<'a>(op: &str, a: &[&'a Datum], i: usize) -> R<&'a Datum> {
    a.get(i).copied().ok_or_else(|| format!("{op}: missing argument {i}"))
}

fn flags(v: &Datum) -> R<MemFlagsData> {
    let mut f = MemFlagsData::new();
    for &w in list(v).ok_or_else(|| format!("flags: {}", write(v)))?.iter() {
        f = match sym(w)? {
            "trusted" => f.with_notrap().with_aligned(),
            "readonly" => f.with_readonly(),
            x => return Err(format!("no memory flag {x}")),
        };
    }
    Ok(f)
}

fn offset(v: &Datum) -> R<i32> {
    i32::try_from(int(v)?).map_err(|e| format!("offset: {e}"))
}

type Binary = fn(&mut FunctionBuilder<'_>, Value, Value) -> Value;
type Convert = fn(&mut FunctionBuilder<'_>, Type, Value) -> Value;

macro_rules! binary {
    ($($name:ident)*) => {
        fn binary(op: &str) -> Option<Binary> {
            Some(match op {
                $(stringify!($name) => |b, x, y| b.ins().$name(x, y),)*
                _ => return None,
            })
        }
    };
}

binary! {
    iadd isub imul sdiv srem band bor bxor ishl ushr sshr
    fadd fsub fmul fdiv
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

struct Fn<'a, 'f> {
    builder: FunctionBuilder<'f>,
    module: &'a mut Unit,
    vals: HashMap<&'a str, Value>,
    blocks: HashMap<&'a str, ir::Block>,
}

fn is_cold(items: &[&Datum]) -> bool {
    items.get(2).and_then(|&c| sname(c)) == Some("cold")
}

impl<'a> Fn<'a, '_> {
    fn body(&mut self, blocks: &[&'a Datum]) -> R<()> {
        for &bl in blocks {
            let items = kids(bl, "block")?;
            let label = sym(*items.first().ok_or("block without a label")?)?;
            let block = self.builder.create_block();
            if is_cold(&items) {
                self.builder.set_cold_block(block);
            }
            self.blocks.insert(label, block);
        }
        for (i, &bl) in blocks.iter().enumerate() {
            let items = kids(bl, "block")?;
            let block = self.blocks[sym(items[0])?];
            let params = list(*items.get(1).ok_or("block without params")?).unwrap_or_default();
            if i == 0 {
                self.builder.append_block_params_for_function_params(block);
            }
            for (j, &p) in params.iter().enumerate() {
                let (var, t) = match list(p).as_deref() {
                    Some(&[n, t]) => (sym(n)?, ty(t)?),
                    _ => (sym(p)?, types::I64),
                };
                let v = if i == 0 { self.builder.block_params(block)[j] } else { self.builder.append_block_param(block, t) };
                self.vals.insert(var, v);
            }
            self.builder.switch_to_block(block);
            let skip = if is_cold(&items) { 3 } else { 2 };
            for &inst in &items[skip..] {
                self.inst(inst).map_err(|e| format!("{e}\n  in {}", write(inst)))?;
            }
        }
        Ok(())
    }

    fn val(&mut self, r: &'a Datum) -> R<Value> {
        if let Datum::Int(i) = r {
            return Ok(self.builder.ins().iconst(types::I64, *i));
        }
        if let Some(items) = list(r).filter(|l| sname(l[0]) == Some("%sym")) {
            let [_, name, off] = items.as_slice() else { return Err(format!("a symbol is (%sym NAME OFFSET): {}", write(r))) };
            let r = self.builder.func.declare_imported_user_function(UserExternalName::new(1, self.module.op_id(sym(name)?)));
            let gv = self.builder.func.create_global_value(GlobalValueData::Symbol { name: ExternalName::user(r), offset: Imm64::new(int(off)?), colocated: false, tls: false });
            return Ok(self.builder.ins().symbol_value(types::I64, gv));
        }
        let name = sym(r)?;
        self.vals.get(name).copied().ok_or_else(|| format!("no value {name}"))
    }

    fn vals(&mut self, rs: &[&'a Datum]) -> R<Vec<Value>> {
        rs.iter().map(|&r| self.val(r)).collect()
    }

    fn sig(&mut self, r: &'a Datum) -> R<ir::SigRef> {
        Ok(self.builder.import_signature(signature(r, self.module)?))
    }

    fn func(&mut self, sig: &'a Datum, name: &'a Datum) -> R<ir::FuncRef> {
        let id = self.module.callee(sym(name)?, &signature(sig, self.module)?);
        Ok(self.module.func_ref(id, self.builder.func))
    }

    fn target(&mut self, r: &'a Datum) -> R<(ir::Block, Vec<ir::BlockArg>)> {
        let items = list(r).ok_or_else(|| format!("target: {}", write(r)))?;
        let label = sym(items[0])?;
        let block = *self.blocks.get(label).ok_or_else(|| format!("no block {label}"))?;
        Ok((block, self.vals(&items[1..])?.into_iter().map(ir::BlockArg::Value).collect()))
    }

    fn inst(&mut self, inst: &'a Datum) -> R<()> {
        let items = list(inst).ok_or("an instruction is a list")?;
        let (dst, op, args) = match items.as_slice() {
            [eq, dst, op, args @ ..] if sname(eq) == Some("=") => (Some(sym(dst)?), sym(op)?, args),
            [op, args @ ..] => (None, sym(op)?, args),
            [] => return Err("an empty instruction".into()),
        };
        let results = self.op(op, args)?;
        if let Some(d) = dst {
            let &v = results.first().ok_or_else(|| format!("{op} gives no result"))?;
            self.vals.insert(d, v);
        }
        Ok(())
    }

    fn op(&mut self, op: &str, a: &[&'a Datum]) -> R<Vec<Value>> {
        if let Some(f) = binary(op) {
            let (x, y) = (self.val(arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?);
            return Ok(vec![f(&mut self.builder, x, y)]);
        }
        if let Some(f) = convert(op) {
            let (t, x) = (ty(arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?);
            return Ok(vec![f(&mut self.builder, t, x)]);
        }
        match op {
            "call" | "call_indirect" => self.call(op, a),
            "store" | "istore8" => self.store(op, a).map(|()| vec![]),
            "return" | "return_call_indirect" | "jump" | "brif" | "trap" => self.exit(op, a).map(|()| vec![]),
            "at" => { let id = self.module.op_id(sym(arg(op, a, 0)?)?); self.builder.set_srcloc(ir::SourceLoc::new(id)); Ok(vec![]) }
            _ => self.value(op, a).map(|v| vec![v]),
        }
    }

    fn value(&mut self, op: &str, a: &[&'a Datum]) -> R<Value> {
        let n = |i| arg(op, a, i);
        Ok(match op {
            "iconst" => self.builder.ins().iconst(ty(n(0)?)?, int(n(1)?)?),
            "f64const" => {
                let f = match n(0)? {
                    Datum::Float(f) => *f,
                    x => f64::from_bits(int(x)? as u64),
                };
                self.builder.ins().f64const(f)
            }
            "ineg" => self.val(n(0)?).map(|x| self.builder.ins().ineg(x))?,
            "icmp" => {
                let cc = match sym(n(0)?)? {
                    "eq" => IntCC::Equal,
                    "ne" => IntCC::NotEqual,
                    "slt" => IntCC::SignedLessThan,
                    "sle" => IntCC::SignedLessThanOrEqual,
                    "sge" => IntCC::SignedGreaterThanOrEqual,
                    "ult" => IntCC::UnsignedLessThan,
                    "ule" => IntCC::UnsignedLessThanOrEqual,
                    c => return Err(format!("no int condition {c}")),
                };
                let (x, y) = (self.val(n(1)?)?, self.val(n(2)?)?);
                self.builder.ins().icmp(cc, x, y)
            }
            "fcmp" => {
                let cc = match sym(n(0)?)? {
                    "eq" => FloatCC::Equal,
                    "lt" => FloatCC::LessThan,
                    c => return Err(format!("no float condition {c}")),
                };
                let (x, y) = (self.val(n(1)?)?, self.val(n(2)?)?);
                self.builder.ins().fcmp(cc, x, y)
            }
            "load" => {
                let (t, f, at, off) = (ty(n(0)?)?, flags(n(1)?)?, self.val(n(2)?)?, offset(n(3)?)?);
                self.builder.ins().load(t, f, at, off)
            }
            "uload8" | "uload32" => {
                let (f, at, off) = (flags(n(0)?)?, self.val(n(1)?)?, offset(n(2)?)?);
                if op == "uload8" { self.builder.ins().uload8(types::I64, f, at, off) } else { self.builder.ins().uload32(f, at, off) }
            }
            "func_addr" => self.func(n(0)?, n(1)?).map(|f| self.builder.ins().func_addr(types::I64, f))?,
            _ => return Err(format!("no machine op {op}")),
        })
    }

    fn call(&mut self, op: &str, a: &[&'a Datum]) -> R<Vec<Value>> {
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

    fn store(&mut self, op: &str, a: &[&'a Datum]) -> R<()> {
        let (f, x, at, off) = (flags(arg(op, a, 0)?)?, self.val(arg(op, a, 1)?)?, self.val(arg(op, a, 2)?)?, offset(arg(op, a, 3)?)?);
        let i = self.builder.ins();
        if op == "store" {
            i.store(f, x, at, off);
        } else {
            i.istore8(f, x, at, off);
        }
        Ok(())
    }

    fn exit(&mut self, op: &str, a: &[&'a Datum]) -> R<()> {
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
                let code = u8::try_from(int(arg(op, a, 0)?)?).ok().and_then(TrapCode::user).ok_or("trap: a user code 1..=255")?;
                self.builder.ins().trap(code);
            }
        }
        Ok(())
    }
}
