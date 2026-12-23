use crate::qs::code::{FuncId, Unit};
use crate::qs::ir::read;
use crate::qs::{R, compile};
use crate::kernel::{Mem, W, items, name, write};

/// UNIT is (unit (FUNC LET...)...), each FUNC its text or the path of a file holding it. A text is a line with the names it speaks of, its own first, and the
/// function's code (qs-text.qc), in which a name is its place in that line; the high 16 bits of the place of a form are its LET (from 1), for the map. STATE is where the machine's state lives; WIDE uses every processor.
pub fn print(unit: W, module: &mut Unit, state: i64, wide: bool) -> R<Vec<(String, FuncId, Vec<String>)>> {
    let text = |f: W| match name(f) { Some(t) if t.starts_with('(') => Ok(t.to_string()), Some(p) => std::fs::read_to_string(p).and_then(|t| std::fs::File::open(p)?.set_modified(std::time::SystemTime::now()).map(|()| t)).map_err(|e| format!("{p}: {e}")), None => Err(format!("a function: {}", write(f))) };
    let funcs = kids(unit, "unit")?.into_iter().map(items).collect::<Vec<_>>();
    let m = Mem::new();
    let unit = funcs.iter().map(|f| {
        let t = text(*f.first().ok_or("an empty function")?)?;
        let (head, code) = t.split_once('\n').ok_or("a function without a head")?;
        Ok((read(code.as_bytes())?, syms(&items(crate::kernel::read(&m, head.as_bytes())?.pop().ok_or("a head")?))?))
    }).collect::<R<Vec<_>>>()?;
    let names: Vec<Vec<String>> = unit.iter().map(|u| u.1.clone()).collect();
    compile(unit, state, wide)?.into_iter().zip(names).zip(&funcs).map(|((body, names), f)| {
        let (own, others) = names.split_first().ok_or("a function without a name")?;
        Ok((own.clone(), module.define(own, body, others.to_vec()), syms(&f[1..])?))
    }).collect()
}

fn syms(vs: &[W]) -> R<Vec<String>> { vs.iter().map(|&v| name(v).map(str::to_string).ok_or_else(|| format!("not a name: {}", write(v)))).collect() }

fn kids(v: W, head: &str) -> R<Vec<W>> {
    match items(v).split_first() {
        Some((&h, args)) if name(h) == Some(head) => Ok(args.to_vec()),
        _ => Err(format!("expected ({head} ...), got {}", write(v))),
    }
}
