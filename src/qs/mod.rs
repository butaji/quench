pub mod code;
pub mod image;
pub mod print;
#[cfg(target_arch = "x86_64")]
pub mod ir;
#[cfg(target_arch = "x86_64")]
pub mod x64;
#[cfg(not(target_arch = "x86_64"))]
mod cranelift;

/// A unit of functions, each its text and the names it speaks of, its own first, as machine code. STATE is where the machine's state lives; WIDE uses every processor.
#[cfg(target_arch = "x86_64")]
pub fn compile(unit: &[(&str, Vec<String>)], state: i64, wide: bool) -> Vec<R<Code>> {
    let mut fs = Vec::with_capacity(unit.len());
    for f in each(unit.iter().collect(), wide, |u| ir::Func::simplify(u.0, state).map_err(|e| format!("{e}\n{}", u.0))) { match f { Ok(f) => fs.push(f), Err(e) => return vec![Err(e)] } }
    let own: std::collections::HashMap<&str, usize> = unit.iter().enumerate().filter_map(|(k, u)| Some((u.1.first()?.as_str(), k))).collect();
    ir::Func::spare(&mut fs, |k, name| own.get(unit[k].1.get(name as usize + 1)?.as_str()).copied());
    each(fs, wide, |f| x64::compile(f, state))
}
#[cfg(not(target_arch = "x86_64"))]
pub fn compile(unit: &[(&str, Vec<String>)], state: i64, wide: bool) -> Vec<R<Code>> { each(unit.iter().collect(), wide, |u| cranelift::compile(u.0, state)) }

/// GO over XS in order, on every processor when WIDE.
fn each<T: Send, U: Send>(xs: Vec<T>, wide: bool, go: impl Fn(T) -> U + Sync) -> Vec<U> {
    let ways = if wide { std::thread::available_parallelism().map_or(1, |n| n.get()) } else { 1 };
    if ways == 1 { return xs.into_iter().map(go).collect() }
    let mut parts: Vec<Vec<T>> = (0..ways).map(|_| Vec::new()).collect();
    for (k, x) in xs.into_iter().enumerate() { parts[k % ways].push(x) }
    let mut done: Vec<_> = std::thread::scope(|s| { let runs: Vec<_> = parts.into_iter().map(|p| s.spawn(|| p.into_iter().map(&go).collect::<Vec<U>>())).collect(); runs.into_iter().map(|r| r.join().expect("qs: a compile thread panicked").into_iter()).collect() });
    let mut out = Vec::new();
    for k in 0.. { match done[k % ways].next() { Some(x) => out.push(x), None => break } }
    out
}

pub type R<T> = Result<T, String>;

/// The code of one function: relocations as place, whether it is an 8-byte address, name and addend; and the form that made each run of code, from 1.
pub struct Code { pub bytes: Vec<u8>, pub relocs: Vec<(u32, bool, u32, i64)>, pub runs: Vec<(u32, u32)> }
