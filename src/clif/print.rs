use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use crate::kernel::Value as Datum;
use crate::kernel::write;
use cranelift_codegen::ir::{ExternalName, SourceLoc, UserExternalName};
use cranelift_codegen::isa::CallConv;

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

/// UNIT is (unit FUNC...), each FUNC its text or the path of a file holding it. A text is a head (NAME NAME...) and a
/// Cranelift function whose u0:K (callees), u1:K (symbols) and @K (ops) are the K-th name of the head; system_v is the
/// platform's own convention. Only a function whose text has no kept body is read.
pub fn print(unit: &Datum, module: &mut Unit) -> R<Vec<(String, FuncId)>> {
    let text = |f: &Datum| match f { Datum::Sym(t) if t.starts_with('(') => Ok(t.to_string()), Datum::Sym(p) => std::fs::read_to_string(&**p).map_err(|e| format!("{p}: {e}")), f => Err(format!("a function: {}", write(f))) };
    let texts = kids(unit, "unit")?.into_iter().map(text).collect::<R<Vec<String>>>()?;
    let mut ids = Vec::with_capacity(texts.len());
    let mut heads = Vec::with_capacity(texts.len());
    for t in &texts {
        let head = crate::kernel::read(t[..t.find('\n').unwrap_or(t.len())].as_bytes())?.pop().ok_or("a function without a head")?;
        let items = list(&head).unwrap_or_default();
        let [name, ..] = items[..] else { return Err(format!("a head: {}", write(&head))) };
        ids.push((sym(name)?.to_string(), module.declare(sym(name)?)));
        heads.push(items[1..].iter().map(|&n| sym(n).map(str::to_string)).collect::<R<Vec<String>>>()?);
    }
    let mut built = Vec::new();
    for ((t, &(_, id)), names) in texts.iter().zip(&ids).zip(&heads) {
        let Some(file) = module.kept(id, std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), t))? else { continue };
        let mut func = cranelift_reader::parse_functions(&t[t.find('\n').unwrap_or(0)..]).map_err(|e| format!("{e}\n{t}"))?.pop().ok_or("an empty function")?;
        let own = module.make_signature().call_conv;
        if func.signature.call_conv == CallConv::SystemV { func.signature.call_conv = own }
        for s in func.dfg.signatures.values_mut() { if s.call_conv == CallConv::SystemV { s.call_conv = own } }
        for fr in func.dfg.ext_funcs.keys().collect::<Vec<_>>() {
            let ExternalName::User(r) = func.dfg.ext_funcs[fr].name else { continue };
            let callee = module.callee(&names[func.params.user_named_funcs()[r].index as usize]);
            func.dfg.ext_funcs[fr].colocated = module.colocated(callee);
            func.params.reset_user_func_name(r, UserExternalName::new(0, callee));
        }
        for (r, n) in func.params.user_named_funcs().clone() {
            if n.namespace == 1 { func.params.reset_user_func_name(r, UserExternalName::new(1, module.op_id(&names[n.index as usize]))) }
        }
        for b in func.layout.blocks().collect::<Vec<_>>() {
            for i in func.layout.block_insts(b).collect::<Vec<_>>() {
                let at = func.srcloc(i);
                if !at.is_default() { func.set_srcloc(i, SourceLoc::new(module.op_id(&names[at.bits() as usize]))) }
            }
        }
        built.push((id, func, file));
    }
    module.define_all(built)?;
    Ok(ids)
}

fn sym(v: &Datum) -> R<&str> {
    match v { Datum::Sym(s) => Ok(s), _ => Err(format!("not a name: {}", write(v))) }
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
        Some((&h, args)) if sym(h).ok() == Some(head) => Ok(args.to_vec()),
        _ => Err(format!("expected ({head} ...), got {}", write(v))),
    }
}
