pub mod code;
pub mod image;
#[cfg(feature = "compiler")]
pub mod print;
#[cfg(feature = "compiler")]
pub mod ir;
#[cfg(all(feature = "compiler", target_arch = "x86_64"))]
pub mod x64;
#[cfg(all(feature = "compiler", not(target_arch = "x86_64")))]
mod cranelift;

#[cfg(feature = "compiler")]
/// A unit of functions, each its forms and the names it speaks of, its own first, as machine code. STATE is where the machine's state lives; WIDE uses every processor.
pub fn compile(unit: Vec<(ir::Func, Vec<String>)>, state: i64, wide: bool) -> R<Vec<Code>> {
    let (fs, names): (Vec<_>, Vec<_>) = unit.into_iter().unzip();
    printed(fs, &names, state, wide)
}

#[cfg(all(feature = "compiler", not(target_arch = "x86_64")))]
fn printed(fs: Vec<ir::Func>, _: &[Vec<String>], state: i64, wide: bool) -> R<Vec<Code>> { each(fs, wide, |f| cranelift::compile(&f, state)).into_iter().collect() }

#[cfg(all(feature = "compiler", target_arch = "x86_64"))]
fn printed(fs: Vec<ir::Func>, names: &[Vec<String>], state: i64, wide: bool) -> R<Vec<Code>> {
    let mut fs = each(fs, wide, |f| f.simplify(state)).into_iter().collect::<R<Vec<_>>>()?;
    let own: std::collections::HashMap<&str, usize> = names.iter().enumerate().filter_map(|(k, n)| Some((n.first()?.as_str(), k))).collect();
    ir::Func::spare(&mut fs, |k, name| own.get(names[k].get(name as usize + 1)?.as_str()).copied());
    each(fs, wide, |f| x64::compile(f, state)).into_iter().collect()
}

#[cfg(feature = "compiler")]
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
