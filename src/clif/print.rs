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

/// UNIT is (unit (FUNC LET...)...), each FUNC its text or the path of a file holding it. A text is a head (NAME NAME...) and a
/// Cranelift function whose u0:K (callees), u1:K (symbols) and @K (ops) are the K-th name of the head; system_v is the
/// platform's own convention. A srcloc's high 16 bits, when not 0, name its LET (from 1) for the map. Only a function whose text has no kept body is read.
pub fn print(unit: &Datum, module: &mut Unit) -> R<Vec<(String, FuncId, Vec<String>)>> {
    let text = |f: &Datum| match f { Datum::Sym(t) if t.starts_with('(') => Ok(t.to_string()), Datum::Sym(p) => std::fs::read_to_string(&**p).map_err(|e| format!("{p}: {e}")), f => Err(format!("a function: {}", write(f))) };
    let funcs = kids(unit, "unit")?.into_iter().map(|f| list(f).ok_or_else(|| format!("a function: {}", write(f)))).collect::<R<Vec<_>>>()?;
    let texts = funcs.iter().map(|f| f.first().map_or(Err("an empty function".to_string()), |t| text(t))).collect::<R<Vec<String>>>()?;
    let mut ids = Vec::with_capacity(texts.len());
    let mut heads = Vec::with_capacity(texts.len());
    for t in &texts {
        let head = crate::kernel::read(t[..t.find('\n').unwrap_or(t.len())].as_bytes())?.pop().ok_or("a function without a head")?;
        let items = list(&head).unwrap_or_default();
        let [name, ..] = items[..] else { return Err(format!("a head: {}", write(&head))) };
        ids.push((sym(name)?.to_string(), module.declare(sym(name)?)));
        heads.push(items[1..].iter().map(|&n| sym(n).map(str::to_string)).collect::<R<Vec<String>>>()?);
    }
    let mut fresh = Vec::new();
    for ((t, &(_, id)), names) in texts.iter().zip(&ids).zip(&heads) {
        let Some(mut built) = module.kept(id, t) else { continue };
        let mut func = cranelift_reader::parse_functions(&t[t.find('\n').unwrap_or(0)..]).map_err(|e| format!("{e}\n{t}"))?.pop().ok_or("an empty function")?;
        let own = module.make_signature().call_conv;
        if func.signature.call_conv == CallConv::SystemV { func.signature.call_conv = own }
        for s in func.dfg.signatures.values_mut() { if s.call_conv == CallConv::SystemV { s.call_conv = own } }
        for (r, n) in func.params.user_named_funcs().clone() {
            let name = &names[n.index as usize];
            func.params.reset_user_func_name(r, UserExternalName::new(n.namespace, if n.namespace == 0 { module.callee(name) } else { module.op_id(name) }));
        }
        let named = func.params.user_named_funcs().clone();
        for f in func.dfg.ext_funcs.values_mut() {
            if let ExternalName::User(r) = f.name { f.colocated = module.colocated(named[r].index) }
        }
        for b in func.layout.blocks().collect::<Vec<_>>() {
            for i in func.layout.block_insts(b).collect::<Vec<_>>() {
                let at = func.srcloc(i);
                if !at.is_default() { func.set_srcloc(i, SourceLoc::new(module.op_id(&names[(at.bits() & 0xffff) as usize]) | at.bits() >> 16 << 16)) }
            }
        }
        built.func = func;
        fresh.push(built);
    }
    module.define_all(fresh)?;
    ids.into_iter().zip(&funcs).map(|((n, id), f)| Ok((n, id, f[1..].iter().map(|&x| sym(x).map(str::to_string)).collect::<R<_>>()?))).collect()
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
