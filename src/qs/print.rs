use crate::qs::code::{FuncId, Unit};
use crate::qs::{R, compile};
use crate::kernel::{Mem, W, items, name, write};

/// UNIT is (unit (FUNC LET...)...), each FUNC its text or the path of a file holding it. A text is a head (NAME NAME...) and a
/// function in the text form of Cranelift, whose u0:K (callees), u1:K (symbols) and @K (ops) are the K-th name of the head; system_v is the
/// platform's own convention. The high 16 bits of an @ name its LET (from 1) for the map. STATE is where the machine's state lives; WIDE uses every processor.
pub fn print(unit: W, module: &mut Unit, state: i64, wide: bool) -> R<Vec<(String, FuncId, Vec<String>)>> {
    let text = |f: W| match name(f) { Some(t) if t.starts_with('(') => Ok(t.to_string()), Some(p) => std::fs::read_to_string(p).and_then(|t| std::fs::File::open(p)?.set_modified(std::time::SystemTime::now()).map(|()| t)).map_err(|e| format!("{p}: {e}")), None => Err(format!("a function: {}", write(f))) };
    let funcs = kids(unit, "unit")?.into_iter().map(items).collect::<Vec<_>>();
    let texts = funcs.iter().map(|f| f.first().map_or(Err("an empty function".to_string()), |&t| text(t))).collect::<R<Vec<String>>>()?;
    let m = Mem::new();
    let names = texts.iter().map(|t| {
        let head = crate::kernel::read(&m, t[..t.find('\n').unwrap_or(t.len())].as_bytes())?.pop().ok_or("a function without a head")?;
        syms(&items(head)).and_then(|n| if n.is_empty() { Err(format!("a head: {}", write(head))) } else { Ok(n) })
    }).collect::<R<Vec<_>>>()?;
    let unit: Vec<_> = texts.iter().map(|t| &t[t.find('\n').unwrap_or(0)..]).zip(names).collect();
    let bodies = compile(&unit, state, wide);
    bodies.into_iter().zip(&unit).zip(&funcs).map(|((body, (_, names)), f)| Ok((names[0].clone(), module.define(&names[0], body?, names[1..].to_vec()), syms(&f[1..])?))).collect()
}

fn syms(vs: &[W]) -> R<Vec<String>> { vs.iter().map(|&v| name(v).map(str::to_string).ok_or_else(|| format!("not a name: {}", write(v)))).collect() }

fn kids(v: W, head: &str) -> R<Vec<W>> {
    match items(v).split_first() {
        Some((&h, args)) if name(h) == Some(head) => Ok(args.to_vec()),
        _ => Err(format!("expected ({head} ...), got {}", write(v))),
    }
}
