//! The printer for processors `x64` does not know: Cranelift.
use crate::qs::ir::{Conv, Func, NO, Op::*, V};
use crate::qs::{Code, R};
use std::fmt::Write;
use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::ir::ExternalName;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::{Context, RelocTarget, control::ControlPlane, isa::CallConv, isa::OwnedTargetIsa};

fn isa() -> R<OwnedTargetIsa> {
    let mut flags = settings::builder();
    for (k, v) in [("opt_level", "speed"), ("preserve_frame_pointers", "true"), ("enable_alias_analysis", "true"), ("enable_pinned_reg", "true"), ("enable_verifier", "false")] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// F as Cranelift writes a function: every value 64 bits but the floats of four bytes, and a call gives a number whether it is read or not.
fn text(f: &Func) -> String {
    let mut small = vec![false; f.ins.len()];
    for i in &f.ins { if i.op == Promote { small[real(f, i.a) as usize] = true } }
    let ty = |v: V| if small[v as usize] || f.ins[v as usize].op == Demote { "f32" } else if f.ins[v as usize].float() { "f64" } else { "i64" };
    let way = |c: Conv| match c { Conv::Tail => "tail", Conv::Keep => "preserve_all", Conv::Host => "system_v" };
    let gives = if f.ins.iter().any(|i| i.op == Ret && i.a == NO) { "" } else { " -> i64" };
    let args = |r: (u32, u32)| f.args(r).iter().map(|&v| format!("v{}", real(f, v))).collect::<Vec<_>>().join(", ");
    let (mut decls, mut body) = (String::new(), String::new());
    for (n, b) in f.blocks.iter().enumerate() {
        let ps: Vec<_> = b.params.iter().map(|&p| format!("v{p}: {}", ty(p))).collect();
        let ps = if ps.is_empty() { String::new() } else { format!("({})", ps.join(", ")) };
        writeln!(body, "block{n}{ps}{}:", if b.cold { " cold" } else { "" }).unwrap();
        let edge = |k: usize| format!("block{}({})", b.succ[k].to, args(b.succ[k].args));
        for &v in &b.body {
            let i = &f.ins[v as usize];
            let (x, y, z) = (real(f, i.a), real(f, i.b), real(f, i.c));
            let mut sig = |to: &str| { let ps: Vec<_> = f.args(i.args).iter().map(|&a| ty(real(f, a))).collect(); writeln!(decls, "    sig{v} = ({}){to} {}", ps.join(", "), way(i.conv)).unwrap() };
            let two = |name: &str| format!("v{v} = {name} v{x}, v{y}");
            let is = |name: &str| format!("v{v} = {name} v{x}");
            let form = match i.op {
                Same => continue,
                Const => format!("v{v} = iconst.i64 {}", i.imm),
                Sym => { writeln!(decls, "    gv{v} = symbol u1:{} {:+}", i.b, i.imm).unwrap(); format!("v{v} = symbol_value.i64 gv{v}") }
                Func => { writeln!(decls, "    sig{v} = () tail\n    fn{v} = u0:{} sig{v}", i.imm).unwrap(); format!("v{v} = func_addr.i64 fn{v}") }
                Add => two("iadd"), Sub => two("isub"), Mul => two("imul"), Div => two("sdiv"), Rem => two("srem"), And => two("band"), Or => two("bor"), Xor => two("bxor"),
                Shl => two("ishl"), Shr => two("ushr"), Sar => two("sshr"), FAdd => two("fadd"), FSub => two("fsub"), FMul => two("fmul"), FDiv => two("fdiv"),
                Neg => is("ineg"), IntF => is("fcvt_from_sint.f64"), FInt => is("fcvt_to_sint_sat.i64"), Floor => is("floor"), Sqrt => is("sqrt"), Demote => is("fdemote.f32"), Promote => is("fpromote.f64"),
                Icmp => format!("v{} = icmp {} v{x}, v{y}\n    v{v} = uextend.i64 v{}", v + BIT, CONDS[i.cc as usize], v + BIT),
                Fcmp => format!("v{} = fcmp {} v{x}, v{y}\n    v{v} = uextend.i64 v{}", v + BIT, if i.cc < 8 { FLOATS[i.cc as usize] } else { CONDS[i.cc as usize] }, v + BIT),
                ToF if small[v as usize] => format!("v{} = ireduce.i32 v{x}\n    v{v} = bitcast.f32 v{}", v + BIT, v + BIT),
                ToF => is("bitcast.f64"),
                ToI if ty(x) == "f32" => format!("v{} = bitcast.i32 v{x}\n    v{v} = uextend.i64 v{}", v + BIT, v + BIT),
                ToI => is("bitcast.i64"),
                Load => format!("v{v} = {} notrap aligned{} v{x}{:+}", match i.size { 1 => "uload8.i64", 4 => "uload32", _ => "load.i64" }, if i.fixed { " readonly" } else { "" }, i.imm),
                Store => format!("{} notrap aligned v{z}, v{x}{:+}", match i.size { 1 => "istore8", 4 => "istore32", _ => "store" }, i.imm),
                Pin => format!("v{v} = get_pinned_reg.i64"),
                SetPin => format!("set_pinned_reg v{x}"),
                Call => { sig(" -> i64"); writeln!(decls, "    fn{v} = u0:{} sig{v}", i.imm).unwrap(); format!("v{v} = call fn{v}({})", args(i.args)) }
                CallInd => { sig(" -> i64"); format!("v{v} = call_indirect sig{v}, v{x}({})", args(i.args)) }
                Tail => { sig(gives); format!("return_call_indirect sig{v}, v{x}({})", args(i.args)) }
                Ret if i.a == NO => "return".into(),
                Ret => format!("return v{x}"),
                Jump => format!("jump {}", edge(0)),
                Brif => format!("brif v{x}, {}, {}", edge(0), edge(1)),
                Trap => "trap user1".into(),
                Param | AddV | SubV | Over => unreachable!("{:?} as it is read", i.op),
            };
            if i.loc != 0 { write!(body, "@{:08x} ", i.loc).unwrap() }
            writeln!(body, "    {form}").unwrap();
        }
    }
    let ps: Vec<_> = f.blocks[0].params.iter().map(|&p| ty(p)).collect();
    format!("function u0:0({}){gives} {} {{\n{decls}\n{body}}}\n", ps.join(", "), way(f.conv))
}

/// What a form gives before it is widened has its number above all others.
const BIT: V = 1 << 24;
const CONDS: [&str; 16] = ["", "", "ult", "uge", "eq", "ne", "ule", "ugt", "", "", "uno", "ord", "slt", "sge", "sle", "sgt"];
const FLOATS: [&str; 8] = ["", "", "lt", "ge", "eq", "ne", "le", "gt"];
fn real(f: &Func, mut v: V) -> V { while v != NO && f.ins[v as usize].op == Same { v = f.ins[v as usize].a } v }

pub fn compile(f: &Func, _state: i64) -> R<Code> {
    thread_local! { static ISA: R<OwnedTargetIsa> = isa() }
    let isa = ISA.with(Clone::clone)?;
    let mut func = cranelift_reader::parse_functions(&text(f)).map_err(|e| e.to_string())?.pop().ok_or("an empty function")?;
    let own = isa.default_call_conv();
    if func.signature.call_conv == CallConv::SystemV { func.signature.call_conv = own }
    for s in func.dfg.signatures.values_mut() { if s.call_conv == CallConv::SystemV { s.call_conv = own } }
    for f in func.dfg.ext_funcs.values_mut() { f.colocated = true }
    let mut ctx = Context::for_function(func);
    ctx.compile(&*isa, &mut ControlPlane::default()).map_err(|e| format!("{:?}", e.inner))?;
    let compiled = ctx.compiled_code().ok_or("a function without compiled code")?;
    let relocs = compiled.buffer.relocs().iter().map(|r| {
        let RelocTarget::ExternalName(ExternalName::User(name)) = &r.target else { return Err(format!("relocation target {:?} is not a unit function", r.target)) };
        let name = ctx.func.params.user_named_funcs().get(*name).ok_or("a reference to an unknown function or symbol")?;
        if !matches!(r.kind, Reloc::Abs8 | Reloc::Arm64Call) { return Err(format!("unsupported relocation {:?}", r.kind)) }
        Ok((r.offset, r.kind == Reloc::Abs8, name.index, r.addend))
    }).collect::<R<_>>()?;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for s in compiled.buffer.get_srclocs_sorted() { let at = s.loc.as_abs(); if !at.is_default() && runs.last().is_none_or(|r| r.1 != at.bits()) { runs.push((s.start, at.bits())) } }
    Ok(Code { bytes: compiled.code_buffer().to_vec(), relocs, runs })
}
