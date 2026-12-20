//! The projections as an entry point: cogen = mix(mix, mix) (the third projection) and each
//! language's compiler = cogen(interpreter) (the second), as residual Blocks carrying their
//! provenance. `qx build` prints them into the image; a result is memoized by its inputs' hashes.

use crate::hash::FastMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::*;
use super::analysis::{analysis, install};
use crate::block::Blocks;
use crate::hash::hash_bytes;
use crate::qc::reader::read_all;
use crate::vm::Roots;

/// A language's definition: its interpreter over the shared core, the entry that runs a program
/// (the host's run: it may set up the realm), and the function mix specializes (the program alone,
/// with any realm already installed by the host: `program`).
pub struct Interpreter {
    pub name: &'static str,
    /// Its sources, read from disk when used.
    pub source: &'static [&'static str],
    pub entry: &'static str,
    pub program: &'static str,
}

pub(super) const CORE: &str = "qc/interp-core.qc";
pub const INTERPRETERS: [&Interpreter; 3] = [&QC_INTERP, &LUA_INTERP, &JS_INTERP];

pub const QC_INTERP: Interpreter = Interpreter {
    name: "qc",
    source: &[CORE, "qc/qc-interp.qc"],
    entry: "qi-run",
    program: "qi-run",
};

pub const LUA_INTERP: Interpreter = Interpreter {
    name: "lua",
    source: &[CORE, "qc/lua-interp.qc"],
    entry: "li-run",
    program: "li-run",
};

pub const JS_INTERP: Interpreter = Interpreter {
    name: "js",
    source: &[CORE, "qc/js-decl-walk.qc", "qc/js-interp.qc"],
    entry: "ji-run",
    program: "ji-run-program",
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
static MEMO: OnceLock<Mutex<FastMap<Provenance, Slot>>> = OnceLock::new();

fn memoized(p: Provenance, make: impl FnOnce() -> Result<String, String>) -> Result<Generated, String> {
    let slot = MEMO.get_or_init(Mutex::default).lock().expect("the memo").entry(p.clone()).or_default().clone();
    slot.get_or_init(|| make().map(|blocks| Generated { blocks, provenance: p })).clone()
}

/// The third projection: mix specialized to its own two-level program.
pub fn cogen() -> Result<Generated, String> {
    let snapshot = MixSnapshot::read()?;
    cogen_from(&snapshot)
}

fn cogen_from(snapshot: &MixSnapshot) -> Result<Generated, String> {
    let mix = snapshot.hash();
    let p = Provenance { interpreter: "mix", route: Route::Mix, mix_hash: mix, source_hash: mix };
    memoized(p, || {
        boot::cached_text("cogen", snapshot.text(), || {
            let (mut vm, _) = vm_with_mix_snapshot(snapshot)?;
            vm.rooted(|vm, r| {
                let ann = annotate(vm, r, snapshot.spec(), SPEC_ENTRY, &SPEC_DIVISION)?;
                let g = generating_extension_from_spec(vm, r, snapshot.spec(), ann, COGEN)?;
                let g = raised(vm, r, g)?;
                let residual = text(vm, g);
                Ok(format!("{}{residual}", statics(&residual, &[snapshot.spec()])))
            })
        })
    })
}

/// The second projection, by the third: cogen applied to the interpreter's two-level program.
pub fn compiler(interp: &Interpreter) -> Result<Generated, String> {
    build_compiler(interp, Route::Cogen)
}

/// The second projection by mix itself; both routes share the same input snapshot and finish.
pub fn mixed_compiler(interp: &Interpreter) -> Result<Generated, String> {
    build_compiler(interp, Route::Mix)
}

fn build_compiler(interp: &Interpreter, route: Route) -> Result<Generated, String> {
    let snapshot = MixSnapshot::read()?;
    let src = sources(interp.source)?;
    let p = Provenance { interpreter: interp.name, route, mix_hash: snapshot.hash(), source_hash: hash_bytes(src.as_bytes()) };
    memoized(p, || {
        let key = format!("{}{src}", snapshot.text());
        boot::cached_text(&format!("gen-{}-{route:?}", interp.name), &key, || {
            let cogen = if route == Route::Cogen { Some(cogen_from(&snapshot)?) } else { None };
            let (mut vm, _) = vm_with_mix_snapshot(&snapshot)?;
            vm.rooted(|vm, r| {
                load_source(vm, &src, interp.name)?;
                let f = cogen.as_ref().map(|g| load_blocks(vm, r, &g.blocks, COGEN)).transpose()?;
                let ann = annotate(vm, r, &src, interp.program, &INTERP_DIVISION)?;
                let prefix = format!("{}c", interp.name);
                let c = match f {
                    Some(f) => generate(vm, r, f, ann, &prefix)?,
                    None => generating_extension_from_spec(vm, r, snapshot.spec(), ann, &prefix)?,
                };
                let c = raised(vm, r, c)?;
                let residual = text(vm, c);
                Ok(format!("{}{residual}", statics(&residual, &[snapshot.spec(), &src])))
            })
        })
    })
}

pub fn bools(vm: &mut Vm, flags: &[bool]) -> Value {
    let v: Vec<Value> = flags.iter().map(|&d| if d { Value::TRUE } else { Value::FALSE }).collect();
    list(vm, &v)
}

/// Applies mix to `src`'s `entry`, with `division` (#t dynamic) and `svals`, using residual prefix.
/// The returned value is not rooted; the caller chooses its lifetime.
pub(crate) fn specialize(vm: &mut Vm, src: &str, entry: &str, division: &[bool], svals: &[Value], prefix: &str) -> Result<Value, String> {
    let prog = data(vm, src)?;
    let entry = vm.string(entry.as_bytes());
    let division = bools(vm, division);
    let svals = list(vm, svals);
    let prefix = vm.string(prefix.as_bytes());
    call(vm, "mix", &[prog, entry, division, svals, prefix])
}

/// Applies mix using raw static Values.
///
/// # Safety
/// Every heap pointer in `svals` must be live and owned by `vm`, and must remain reachable from a
/// root for as long as this call may collect.
///
/// ```compile_fail
/// use ql::{Vm, qc::mix::project};
/// let mut vm = Vm::new();
/// let _ = project::specialize(&mut vm, "", "", &[], &[], "");
/// ```
pub unsafe fn specialize_unchecked(vm: &mut Vm, src: &str, entry: &str, division: &[bool], svals: &[Value], prefix: &str) -> Result<Value, String> {
    specialize(vm, src, entry, division, svals, prefix)
}

// The helpers below root each value they make in the caller's scope `r`: a value they return is
// live for as long as that scope is, and a caller that holds one across a call opens the scope.

/// The two-level program of `src` for `entry` and `division` (#t dynamic), rooted in `r`.
pub fn annotate(vm: &mut Vm, r: &mut Roots, src: &str, entry: &str, division: &[bool]) -> Result<Value, String> {
    let prog = data(vm, src)?;
    let entry = vm.string(entry.as_bytes());
    let division = bools(vm, division);
    let ann = call(vm, "bta", &[prog, entry, division])?;
    Ok(r.push(vm, ann))
}

fn generating_extension_from_spec(vm: &mut Vm, r: &mut Roots, spec_src: &str, ann: Value, prefix: &str) -> Result<Value, String> {
    let g = specialize(vm, spec_src, SPEC_ENTRY, &SPEC_DIVISION, &[ann], prefix)?;
    Ok(r.push(vm, g))
}

/// Builds a generating extension from a raw annotation Value.
///
/// # Safety
/// `ann` must be a live Value owned by `vm`; `r` must be an active root scope opened by `vm`.
pub unsafe fn generating_extension_unchecked(vm: &mut Vm, r: &mut Roots, ann: Value, prefix: &str) -> Result<Value, String> {
    generating_extension_from_spec(vm, r, &sources(SPEC)?, ann, prefix)
}

/// P1 uses the same interpreter entry and division as the generated compiler.
/// The caller must root the result if it survives another call into the VM. The annotation is the
/// interpreter's binding-time analysis, computed once (`analysis`) and installed into this VM.
pub(super) fn first(vm: &mut Vm, interp: &Interpreter, input: Value) -> Result<Value, String> {
    vm.with_roots(&[input], |vm| {
        let state = analysis(vm, interp.name, &sources(interp.source)?, interp.program, &INTERP_DIVISION)?;
        let ann = installed(vm, &state)?;
        let svals = list(vm, &[input]);
        let prefix = vm.string(interp.name.as_bytes());
        call(vm, "specialize", &[ann, svals, prefix])
    })
}

/// One current annotation per VM. Keep the old root live until installation
/// succeeds, then reuse its pinned slot when the interpreter changes.
fn installed(vm: &mut Vm, state: &Arc<String>) -> Result<Value, String> {
    if let Some((then, slot)) = &vm.host.installed && Arc::ptr_eq(then, state) {
        return Ok(*vm.pinned_slot(*slot));
    }
    let ann = vm.rooted(|vm, r| install(vm, r, state))?;
    let slot = if let Some((_, slot)) = vm.host.installed {
        *vm.pinned_slot(slot) = ann;
        slot
    } else {
        vm.pin(&[ann])
    };
    vm.host.installed = Some((state.clone(), slot));
    Ok(ann)
}

#[test]
fn annotation_replacement_reuses_one_root_and_survives_install_errors() {
    let mut vm = Vm::new();
    let first = Arc::new(String::from("r0\nr0 i1 i7\n"));
    let second = Arc::new(String::from("r0\nr0 i1 i9\n"));
    let original = installed(&mut vm, &first).unwrap();
    let slot = vm.host.installed.as_ref().unwrap().1;
    assert_eq!(installed(&mut vm, &first).unwrap(), original);
    assert!(installed(&mut vm, &Arc::new(String::from("bad"))).is_err());
    assert_eq!(installed(&mut vm, &first).unwrap(), original);
    for (state, expected) in [(&second, 9), (&first, 7)] {
        let ann = installed(&mut vm, state).unwrap();
        assert_eq!(vm.host.installed.as_ref().unwrap().1, slot);
        assert_eq!(*vm.pinned_slot(slot), ann);
        assert_eq!(vm.get(ann, Value::int(1)), Value::int(expected));
    }
}

/// The text of a residual `residual` once raised (`raised`), made once per text of the residual and
/// of mix's sources: raising is a pure function of both, so its text is kept beside the executable.
pub(crate) fn raised_text(vm: &mut Vm, residual: Value) -> Result<String, String> {
    let key = format!("{}\n{}", MixSnapshot::read()?.text(), text(vm, residual));
    boot::cached_text("raised", &key, || {
        vm.rooted(|vm, r| {
            let raised = raised(vm, r, residual)?;
            Ok(text(vm, raised))
        })
    })
}

/// A generating extension (or cogen) run on one static value: its residual program, rooted in `r`.
pub(crate) fn generate(vm: &mut Vm, r: &mut Roots, f: Value, sval: Value, prefix: &str) -> Result<Value, String> {
    // SAFETY: internal callers pass a compiler and static Value from this VM and its active scope.
    unsafe { generate_unchecked(vm, r, f, sval, prefix) }
}

/// Runs a raw generating extension on a raw static Value.
///
/// # Safety
/// `f` and `sval` must be live Values owned by `vm`; `r` must be an active root scope opened by
/// `vm`.
pub unsafe fn generate_unchecked(vm: &mut Vm, r: &mut Roots, f: Value, sval: Value, prefix: &str) -> Result<Value, String> {
    let svals = list(vm, &[sval]);
    let prefix = vm.string(prefix.as_bytes());
    let residual = boot::generate(vm, f, &[svals, prefix])?;
    Ok(r.push(vm, residual))
}

/// A generated compiler (or cogen) with its tuples raised (qc/mix-arity.qc), rooted in `r`: the
/// form the projections hand out.
pub(crate) fn raised(vm: &mut Vm, r: &mut Roots, residual: Value) -> Result<Value, String> {
    // SAFETY: internal callers pass a residual from this VM and its active root scope.
    unsafe { raised_unchecked(vm, r, residual) }
}

/// Raises a raw residual program Value into tuple form.
///
/// # Safety
/// `residual` must be a live Value owned by `vm`; `r` must be an active root scope opened by `vm`.
pub unsafe fn raised_unchecked(vm: &mut Vm, r: &mut Roots, residual: Value) -> Result<Value, String> {
    let raised = call(vm, "arity-raise", &[residual])?;
    Ok(r.push(vm, raised))
}

/// Residual Blocks compiled by the QuenchCode emitter and run: their entry function, rooted in `r`.
pub fn load_blocks(vm: &mut Vm, r: &mut Roots, blocks: &str, name: &str) -> Result<Value, String> {
    let proto = boot::cached(vm, &format!("blocks-{name}"), blocks, |vm| boot::bootstrap(vm, blocks.as_bytes(), name))?;
    let f = boot::run(vm, proto)?[0];
    Ok(r.push(vm, f))
}

/// The name a top-level definition defines.
fn defined(b: &Blocks, form: Ref) -> Option<Ref> {
    let ("define", [target, ..]) = b.form(form)? else { return None };
    let name = b.list(*target).and_then(|t| t.first().copied()).unwrap_or(*target);
    b.sym(name).map(|_| name)
}

/// The symbols `r` reads (outside quoted data), as symbol ids.
fn symbols(b: &Blocks, r: Ref, out: &mut Vec<u32>) {
    match (b.sym(r), b.list(r)) {
        (Some(_), _) => out.push(r.payload()),
        (_, Some(items)) if b.quoted(r).is_none() => items.iter().for_each(|&x| symbols(b, x, out)),
        _ => {}
    }
}

/// The static environment of a residual program: the subject's definitions of the globals it
/// reads but does not define, with what they read in turn, as text in source order. Linear: each
/// symbol is resolved once, through its definers indexed by symbol id.
pub fn statics(residual: &str, sources: &[&str]) -> String {
    let mut b = Blocks::default();
    let lists: Vec<Ref> = sources.iter().map(|s| read_all(&mut b, s.as_bytes()).unwrap()).collect();
    let own_list = read_all(&mut b, residual.as_bytes()).unwrap();
    let forms: Vec<Ref> = lists.iter().flat_map(|&l| b.list(l).unwrap().to_vec()).collect();
    let own = b.list(own_list).unwrap();
    let n = b.syms.len();
    // Resolved: defined by the residual itself, or already looked up.
    let mut resolved = vec![false; n];
    own.iter().filter_map(|&f| defined(&b, f)).for_each(|s| resolved[s.payload() as usize] = true);
    let mut definers: Vec<Vec<usize>> = vec![Vec::new(); n];
    forms.iter().enumerate().filter_map(|(i, &f)| Some((defined(&b, f)?, i))).for_each(|(s, i)| definers[s.payload() as usize].push(i));
    let mut wanted = Vec::new();
    own.iter().for_each(|&f| symbols(&b, f, &mut wanted));
    let mut taken = vec![false; forms.len()];
    while let Some(name) = wanted.pop() {
        if std::mem::replace(&mut resolved[name as usize], true) {
            continue;
        }
        for &i in &definers[name as usize] {
            taken[i] = true;
            symbols(&b, forms[i], &mut wanted);
        }
    }
    let mut out = String::new();
    for (&f, _) in forms.iter().zip(&taken).filter(|(_, t)| **t) {
        b.write(f, 0, &mut out);
        out.push('\n');
    }
    out
}
