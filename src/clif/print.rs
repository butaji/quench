use crate::clif::R;
use crate::clif::code::{self, FuncId, Unit};
use crate::kernel::{Mem, W, items, name, write};
use cranelift_codegen::ir::{ExternalName, Function, GlobalValueData, InstructionData, Opcode, SourceLoc, UserExternalName};
use cranelift_codegen::isa::CallConv;

pub fn isa() -> R<cranelift_codegen::isa::OwnedTargetIsa> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        ("preserve_frame_pointers", "true"),
        ("enable_alias_analysis", "true"),
        ("enable_pinned_reg", "true"),
        ("enable_verifier", "false"),
    ] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(cranelift_codegen::settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// UNIT is (unit (FUNC LET...)...), each FUNC its text or the path of a file holding it. A text is a head (NAME NAME...) and a
/// Cranelift function whose u0:K (callees), u1:K (symbols) and @K (ops) are the K-th name of the head; system_v is the
/// platform's own convention. A srcloc's high 16 bits, when not 0, name its LET (from 1) for the map. Only a function whose text has no kept body is read.
pub fn print(unit: W, module: &mut Unit, data: &std::collections::HashMap<String, usize>) -> R<Vec<(String, FuncId, Vec<String>)>> {
    let text = |f: W| match name(f) { Some(t) if t.starts_with('(') => Ok(t.to_string()), Some(p) => std::fs::read_to_string(p).and_then(|t| std::fs::File::open(p)?.set_modified(std::time::SystemTime::now()).map(|()| t)).map_err(|e| format!("{p}: {e}")), None => Err(format!("a function: {}", write(f))) };
    let funcs = kids(unit, "unit")?.into_iter().map(items).collect::<Vec<_>>();
    let texts = funcs.iter().map(|f| f.first().map_or(Err("an empty function".to_string()), |&t| text(t))).collect::<R<Vec<String>>>()?;
    let m = Mem::new();
    let mut ids = Vec::with_capacity(texts.len());
    let mut heads = Vec::with_capacity(texts.len());
    for t in &texts {
        let head = crate::kernel::read(&m, t[..t.find('\n').unwrap_or(t.len())].as_bytes())?.pop().ok_or("a function without a head")?;
        let items = items(head);
        let [name, ..] = items[..] else { return Err(format!("a head: {}", write(head))) };
        ids.push((sym(name)?.to_string(), module.declare(sym(name)?)));
        heads.push(items[1..].iter().map(|&n| sym(n).map(str::to_string)).collect::<R<Vec<String>>>()?);
    }
    let todo: Vec<_> = texts.iter().zip(&ids).zip(&heads).filter_map(|((t, &(_, id)), names)| Some((module.kept(id, t)?, t, names))).collect();
    let read = code::spread(todo, |f| f.1.len(), |(built, t, names)| {
        let func = cranelift_reader::parse_functions(&t[t.find('\n').unwrap_or(0)..]).map_err(|e| format!("{e}\n{t}"))?.pop().ok_or("an empty function")?;
        Ok((built, func, names))
    })?;
    let mut fresh = Vec::new();
    for (mut built, mut func, names) in read {
        let own = module.make_signature().call_conv;
        if func.signature.call_conv == CallConv::SystemV { func.signature.call_conv = own }
        for s in func.dfg.signatures.values_mut() { if s.call_conv == CallConv::SystemV { s.call_conv = own } }
        for (r, n) in func.params.user_named_funcs().clone() {
            let name = &names[n.index as usize];
            func.params.reset_user_func_name(r, UserExternalName::new(n.namespace, if n.namespace == 0 { module.declare(name) } else { module.op_id(name) }));
        }
        for f in func.dfg.ext_funcs.values_mut() { f.colocated = true }
        if !module.keeps() { known(&mut func, |n| data.get(module.op_name(n)).copied()) }
        if !module.mapped { func.srclocs.clear() } else { for b in func.layout.blocks().collect::<Vec<_>>() {
            for i in func.layout.block_insts(b).collect::<Vec<_>>() {
                let at = func.srcloc(i);
                if !at.is_default() { func.set_srcloc(i, SourceLoc::new(module.op_id(&names[(at.bits() & 0xffff) as usize]) | at.bits() >> 16 << 16)) }
            }
        } }
        built.func = func;
        fresh.push(built);
    }
    module.define_all(fresh)?;
    ids.into_iter().zip(&funcs).map(|((n, id), f)| Ok((n, id, f[1..].iter().map(|&x| sym(x).map(str::to_string)).collect::<R<_>>()?))).collect()
}

/// Writes a symbol's known address as a constant: Cranelift makes that again at each use, but holds a symbol's in a register through a loop.
fn known(func: &mut Function, at: impl Fn(u32) -> Option<usize>) {
    for i in func.layout.blocks().flat_map(|b| func.layout.block_insts(b)).collect::<Vec<_>>() {
        let InstructionData::UnaryGlobalValue { global_value, .. } = func.dfg.insts[i] else { continue };
        let GlobalValueData::Symbol { name: ExternalName::User(r), offset, .. } = &func.global_values[global_value] else { continue };
        let Some(a) = func.params.user_named_funcs().get(*r).and_then(|n| at(n.index)) else { continue };
        func.dfg.insts[i] = InstructionData::UnaryImm { opcode: Opcode::Iconst, imm: (a as i64 + offset.bits()).into() };
    }
}

fn sym(v: W) -> R<&'static str> { name(v).ok_or_else(|| format!("not a name: {}", write(v))) }

fn kids(v: W, head: &str) -> R<Vec<W>> {
    match items(v).split_first() {
        Some((&h, args)) if name(h) == Some(head) => Ok(args.to_vec()),
        _ => Err(format!("expected ({head} ...), got {}", write(v))),
    }
}
