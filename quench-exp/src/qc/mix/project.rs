//! The projections as an entry point: cogen = mix(mix, mix) (the third projection) and each
//! language's compiler = cogen(interpreter) (the second), as residual Blocks carrying their
//! provenance. `qx build` prints them into the image; a result is memoized by its inputs' hashes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::*;
use crate::heap::str::hash_bytes;

/// A language's definition: its interpreter over the shared core, and the entry that runs a
/// program (the program static).
pub struct Interpreter {
    pub name: &'static str,
    pub source: &'static str,
    pub entry: &'static str,
}

pub const QC_INTERP: Interpreter = Interpreter {
    name: "qc",
    source: concat!(include_str!("../../../qc/interp-core.qc"), include_str!("../../../qc/qc-interp.qc")),
    entry: "qi-run",
};

pub const LUA_INTERP: Interpreter = Interpreter {
    name: "lua",
    source: concat!(include_str!("../../../qc/interp-core.qc"), include_str!("../../../qc/lua-interp.qc")),
    entry: "li-run",
};

/// An interpreter's division: its one argument, the program, static.
const INTERP_DIVISION: [bool; 1] = [false];
/// The specializer's entry and division: the program static, its static values and prefix dynamic.
const SPEC_ENTRY: &str = "specialize";
const SPEC_DIVISION: [bool; 3] = [false, true, true];
/// The prefix of cogen's residual names.
const COGEN: &str = "cogen";

/// Where residual Blocks come from: the interpreter mix was specialized to (mix itself for
/// cogen), how (`route`), and the hashes of the sources they were generated from (mix's, the
/// interpreter's).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Provenance {
    pub interpreter: &'static str,
    pub route: Route,
    pub mix_hash: u32,
    pub source_hash: u32,
}

/// Residual Blocks (QuenchCode text, one definition per line, the entry last), with their static
/// environment first, so they load alone, and their provenance.
#[derive(Clone, Debug)]
pub struct Generated {
    pub blocks: String,
    pub provenance: Provenance,
}

/// How residual Blocks were made: by cogen (the third projection's way), or by mix itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    Cogen,
    Mix,
}

/// Each result once per process: a slot per provenance, filled by the first caller while the
/// others wait for it.
type Slot = Arc<OnceLock<Result<Generated, String>>>;
static MEMO: OnceLock<Mutex<HashMap<Provenance, Slot>>> = OnceLock::new();

fn mix_hash() -> u32 {
    hash_bytes(MIX.concat().as_bytes())
}

fn memoized(p: Provenance, make: impl FnOnce() -> Result<String, String>) -> Result<Generated, String> {
    let slot = MEMO.get_or_init(Mutex::default).lock().expect("the memo").entry(p.clone()).or_default().clone();
    slot.get_or_init(|| make().map(|blocks| Generated { blocks, provenance: p })).clone()
}

/// The third projection: mix specialized to its own two-level program.
pub fn cogen() -> Result<Generated, String> {
    let p = Provenance { interpreter: "mix", route: Route::Mix, mix_hash: mix_hash(), source_hash: mix_hash() };
    memoized(p, || {
        let (mut vm, _) = vm_with_mix()?;
        let ann = annotate(&mut vm, SPEC, SPEC_ENTRY, &SPEC_DIVISION)?;
        let g = generating_extension(&mut vm, ann, COGEN)?;
        let residual = text(&mut vm, g);
        Ok(format!("{}{residual}", statics(&residual, &[SPEC])))
    })
}

/// The second projection, by the third: cogen applied to the interpreter's two-level program.
pub fn compiler(interp: &Interpreter) -> Result<Generated, String> {
    memoized(provenance(interp, Route::Cogen), || {
        let cogen = cogen()?;
        let (mut vm, _) = vm_with_mix()?;
        load_source(&mut vm, interp.source, interp.name)?;
        let f = load_blocks(&mut vm, &cogen.blocks, COGEN)?;
        let ann = annotate(&mut vm, interp.source, interp.entry, &INTERP_DIVISION)?;
        let c = generate(&mut vm, f, ann, &format!("{}c", interp.name))?;
        let residual = text(&mut vm, c);
        Ok(format!("{}{residual}", statics(&residual, &[SPEC, interp.source])))
    })
}

/// The second projection by mix itself: mix specialized to the interpreter's two-level program.
/// What `compiler` makes must equal it.
pub fn mixed_compiler(interp: &Interpreter) -> Result<Generated, String> {
    memoized(provenance(interp, Route::Mix), || {
        let (mut vm, _) = vm_with_mix()?;
        load_source(&mut vm, interp.source, interp.name)?;
        let ann = annotate(&mut vm, interp.source, interp.entry, &INTERP_DIVISION)?;
        let c = generating_extension(&mut vm, ann, &format!("{}c", interp.name))?;
        let residual = text(&mut vm, c);
        Ok(format!("{}{residual}", statics(&residual, &[SPEC, interp.source])))
    })
}

fn provenance(interp: &Interpreter, route: Route) -> Provenance {
    Provenance { interpreter: interp.name, route, mix_hash: mix_hash(), source_hash: hash_bytes(interp.source.as_bytes()) }
}

pub fn bools(vm: &mut Vm, flags: &[bool]) -> Value {
    let v: Vec<Value> = flags.iter().map(|&d| if d { Value::TRUE } else { Value::FALSE }).collect();
    list(vm, &v)
}

/// The two-level program of `src` for `entry` and `division` (#t dynamic), rooted.
pub fn annotate(vm: &mut Vm, src: &str, entry: &str, division: &[bool]) -> Result<Value, String> {
    let prog = data(vm, src)?;
    let entry = vm.string(entry.as_bytes());
    let division = bools(vm, division);
    let ann = call(vm, "bta", &[prog, entry, division])?;
    vm.registry.push(ann);
    Ok(ann)
}

/// mix specialized to the two-level program `ann` with the specializer's own division: a
/// generating extension of `ann`, rooted.
pub fn generating_extension(vm: &mut Vm, ann: Value, prefix: &str) -> Result<Value, String> {
    let spec = data(vm, SPEC)?;
    let entry = vm.string(SPEC_ENTRY.as_bytes());
    let division = bools(vm, &SPEC_DIVISION);
    let svals = list(vm, &[ann]);
    let prefix = vm.string(prefix.as_bytes());
    let g = call(vm, "mix", &[spec, entry, division, svals, prefix])?;
    vm.registry.push(g);
    Ok(g)
}

/// A generating extension (or cogen) run on one static value: its residual program, rooted.
pub fn generate(vm: &mut Vm, f: Value, sval: Value, prefix: &str) -> Result<Value, String> {
    let svals = list(vm, &[sval]);
    let prefix = vm.string(prefix.as_bytes());
    let r = vm.call(f, &[svals, prefix]).map_err(|e| shown(vm, e))?[0];
    vm.registry.push(r);
    Ok(r)
}

/// Residual Blocks compiled by the bootstrap compiler and run: their entry function, rooted.
pub fn load_blocks(vm: &mut Vm, blocks: &str, name: &str) -> Result<Value, String> {
    let program = data(vm, blocks)?;
    let proto = compile_residual(vm, program, name)?;
    let f = boot::run(vm, proto)?[0];
    vm.registry.push(f);
    Ok(f)
}

/// The name a top-level definition defines.
fn defined(form: &Tree) -> Option<&str> {
    let Tree::List(items) = form else { return None };
    match (items.first(), items.get(1)) {
        (Some(Tree::Sym(d)), Some(Tree::Sym(name))) if d == "define" => Some(name),
        (Some(Tree::Sym(d)), Some(Tree::List(target))) if d == "define" => match target.first() {
            Some(Tree::Sym(name)) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

fn symbols<'a>(t: &'a Tree, out: &mut Vec<&'a str>) {
    match t {
        Tree::Sym(s) => out.push(s),
        Tree::List(items) if !matches!(items.first(), Some(Tree::Sym(q)) if q == "quote") => {
            items.iter().for_each(|x| symbols(x, out))
        }
        _ => {}
    }
}

/// The static environment of a residual program: the subject's definitions of the globals it
/// reads but does not define, with what they read in turn, as text in source order.
pub fn statics(residual: &str, sources: &[&str]) -> String {
    let forms: Vec<Tree> = sources.iter().flat_map(|s| reader::read_all(s.as_bytes()).unwrap()).collect();
    let own: Vec<Tree> = reader::read_all(residual.as_bytes()).unwrap();
    let mut wanted = Vec::new();
    own.iter().for_each(|f| symbols(f, &mut wanted));
    let mut taken = vec![false; forms.len()];
    while let Some(name) = wanted.pop() {
        if own.iter().any(|f| defined(f) == Some(name)) {
            continue;
        }
        for (i, f) in forms.iter().enumerate() {
            if !taken[i] && defined(f) == Some(name) {
                taken[i] = true;
                symbols(f, &mut wanted);
            }
        }
    }
    let mut out = String::new();
    for (f, _) in forms.iter().zip(&taken).filter(|(_, t)| **t) {
        reader::write(f, &mut out);
        out.push('\n');
    }
    out
}
