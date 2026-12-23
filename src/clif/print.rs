use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use crate::kernel::{Mem, W, items, name, write};
use cranelift_codegen::ir::Function;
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
pub fn print(unit: W, module: &mut Unit) -> R<Vec<(String, FuncId, Vec<String>)>> {
    let text = |f: W| match name(f) { Some(t) if t.starts_with('(') => Ok(t.to_string()), Some(p) => std::fs::read_to_string(p).and_then(|t| std::fs::File::open(p)?.set_modified(std::time::SystemTime::now()).map(|()| t)).map_err(|e| format!("{p}: {e}")), None => Err(format!("a function: {}", write(f))) };
    let funcs = kids(unit, "unit")?.into_iter().map(items).collect::<Vec<_>>();
    let texts = funcs.iter().map(|f| f.first().map_or(Err("an empty function".to_string()), |&t| text(t))).collect::<R<Vec<String>>>()?;
    let m = Mem::new();
    let (mut ids, mut fresh) = (Vec::with_capacity(texts.len()), Vec::new());
    for t in texts {
        let head = crate::kernel::read(&m, t[..t.find('\n').unwrap_or(t.len())].as_bytes())?.pop().ok_or("a function without a head")?;
        let items = items(head);
        let [name, ..] = items[..] else { return Err(format!("a head: {}", write(head))) };
        let id = module.declare(sym(name)?);
        ids.push((sym(name)?.to_string(), id));
        fresh.extend(module.kept(id, t, items[1..].iter().map(|&n| sym(n).map(str::to_string)).collect::<R<_>>()?));
    }
    module.define_all(fresh)?;
    ids.into_iter().zip(&funcs).map(|((n, id), f)| Ok((n, id, f[1..].iter().map(|&x| sym(x).map(str::to_string)).collect::<R<_>>()?))).collect()
}

/// The function a text holds behind its head. Its calls use OWN where the text says system_v, and its names stay numbers of the head.
pub fn read(text: &str, own: CallConv) -> R<Function> {
    let mut func = cranelift_reader::parse_functions(&text[text.find('\n').unwrap_or(0)..]).map_err(|e| format!("{e}\n{text}"))?.pop().ok_or("an empty function")?;
    let parts = &mut func.stencil;
    for s in std::iter::once(&mut parts.signature).chain(parts.dfg.signatures.values_mut()) { if s.call_conv == CallConv::SystemV { s.call_conv = own } }
    for f in func.dfg.ext_funcs.values_mut() { f.colocated = true }
    Ok(func)
}

fn sym(v: W) -> R<&'static str> { name(v).ok_or_else(|| format!("not a name: {}", write(v))) }

fn kids(v: W, head: &str) -> R<Vec<W>> {
    match items(v).split_first() {
        Some((&h, args)) if name(h) == Some(head) => Ok(args.to_vec()),
        _ => Err(format!("expected ({head} ...), got {}", write(v))),
    }
}
