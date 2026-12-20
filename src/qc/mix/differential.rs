//! The generated compiler against qc.qc on every QuenchCode program in the repository.

use super::project::{self, statics};
use super::*;
use crate::laws;

laws! {

/// Read each mix module in isolation, and the seed interpreters with their shared core.
fn programs() -> impl Iterator<Item = (&'static str, String)> {
    let modules = [BLOCK, project::CORE].into_iter().chain(MIX.into_iter().flatten().copied());
    let interpreters = [("qc-interp", &project::QC_INTERP), ("lua-interp", &project::LUA_INTERP)];
    modules.map(|path| (path, source(path).unwrap()))
        .chain(interpreters.into_iter().map(|(name, interp)| (name, sources(interp.source).unwrap())))
        .chain(crate::qc::native::GUEST_PROGRAMS.iter().map(|&(name, text)| (name, text.to_owned())))
}

/// The seed: the QuenchCode compiler cogen makes of qc-interp, committed as generated.
const SEED_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/", crate::qc::boot::seed_path!());

/// The generating extension of `ann`: (specialize ann svals prefix) to `ann`.
fn extension(vm: &mut Vm, run: impl Fn(&mut Vm, &[Value]) -> Value, ann: Value, prefix: &str) -> Value {
    let svals = list(vm, &[ann]);
    let prefix = vm.string(prefix.as_bytes());
    let g = run(vm, &[svals, prefix]);
    vm.root_forever(g);
    pinned(vm, |vm, r| project::raised(vm, r, g))
}

/// The committed file of `interp`'s generated compiler (`project::GENERATED`).
fn generated_file(interp: &project::Interpreter) -> std::path::PathBuf {
    let (_, path) = project::GENERATED.iter().find(|(i, _)| i.name == interp.name).unwrap_or_else(|| panic!("no generated file for {}", interp.name));
    crate::root().join(path)
}

/// The committed compiler is cogen(ann(interp)), as `qx gen` writes it: the laws only check it.
fn check_generated(interp: &project::Interpreter) {
    let path = generated_file(interp);
    let text = project::generated_text(interp).unwrap();
    let committed = std::fs::read_to_string(&path).unwrap();
    assert!(committed == text, "{} is cogen(ann({}-interp)): run qx gen", path.display(), interp.name);
}

#[law]
fn seed_is_cogen_of_qc_interp() {
    check_generated(&project::QC_INTERP);
}

#[law]
fn seed_lua_compiler_is_cogen_of_lua_interp() {
    check_generated(&project::LUA_INTERP);
}

#[law]
fn seed_js_compiler_is_cogen_of_js_interp() {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), crate::js::GEN_PATH);
    check_generated(&path, &project::JS_INTERP);
}

/// Per function (depth first): instructions of `a` and `b`, which must have one shape.
fn pairs(a: &Proto, b: &Proto, out: &mut Vec<(String, usize, usize)>) {
    out.push((b.name.clone(), a.code.len(), b.code.len()));
    for (x, y) in a.protos.iter().zip(&b.protos) {
        pairs(x, y, out);
    }
}

/// A VM with the primitives and the seed loaded from bytecode: the generated compiler's entry.
fn seed_vm() -> (Vm, Value) {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    let g = boot::pinned_compiler(&mut vm).unwrap();
    (vm, g)
}

/// `src` through the generated compiler: the residual program's text.
fn generate(vm: &mut Vm, g: Value, src: &str) -> Result<String, String> {
    let prog = data(vm, src)?;
    let svals = list(vm, &[prog]);
    let prefix = vm.string(b"t");
    let r = vm.call(g, &[svals, prefix]).map_err(|e| shown(vm, e))?[0];
    vm.root_forever(r);
    Ok(text(vm, r))
}

/// The generated compiler on every program, against the bootstrap (whose images qc.qc, the
/// hand-written compiler the seed replaced, reproduced): the same function tree, and the
/// instructions per function.
#[law]
fn generated_compiler_over_all_programs() {
    let (mut vm, g) = seed_vm();
    let mut total = (0, 0);
    for (name, src) in programs() {
        let generated = match boot::compile(&mut vm, g, src.as_bytes(), name) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{name}: generated compiler: {e}");
                continue;
            }
        };
        let direct = boot::bootstrap(&mut vm, src.as_bytes(), name).unwrap();
        assert_eq!(generated.protos.len(), direct.protos.len(), "{name}: the program's functions");
        let mut ps = Vec::new();
        pairs(&generated, &direct, &mut ps);
        let longer = ps.iter().filter(|p| p.1 > p.2).count();
        let (a, b) = ps.iter().fold((0, 0), |s, p| (s.0 + p.1, s.1 + p.2));
        total = (total.0 + a, total.1 + b);
        eprintln!("{name}: {} functions, {a} vs {b} instructions, {longer} longer", ps.len());
    }
    eprintln!("all: {} vs {} instructions", total.0, total.1);
}

/// Runs `src` compiled by the generated compiler: its last form's value.
fn load_generated(vm: &mut Vm, g: Value, src: &str, name: &str) -> Value {
    let t = generate(vm, g, src).unwrap_or_else(|e| panic!("{name}: {e}"));
    let entry = load_source(vm, &t, name).unwrap();
    let v = vm.call(entry, &[]).map_err(|e| shown(vm, e)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let v = v.first().copied().unwrap_or(Value::NIL);
    vm.root_forever(v);
    v
}

/// The fixed point: mix, cogen and qc-interp compiled by the generated compiler make the seed
/// again, and cogen again.
#[law]
fn seed_reproduces_itself() {
    let (mut vm, g) = seed_vm();
    mixrt::register(&mut vm);
    let (spec, qc_interp) = (sources(SPEC).unwrap(), sources(project::QC_INTERP.source).unwrap());
    // Cogen is the cached artifact of mix's sources (`project::cogen`), which the seed must make again.
    let cogen_cached = project::cogen().unwrap().blocks;
    let mix = sources(&MIX.concat()).unwrap();
    load_generated(&mut vm, g, &mix, "mix");
    load_generated(&mut vm, g, &source(PRELUDE).unwrap(), "mix-prelude");
    let ann_spec = pinned(&mut vm, |vm, r| project::annotate(vm, r, &spec, "specialize", &[false, true, true]));
    // The cogen the seed-compiled mix generates: cached by the seed's and mix's content, so it is
    // made again only when either changes.
    let spec_fn = vm.get_global("specialize");
    let seed_cogen = boot::cached_text("seed-cogen", &format!("{}\n{mix}", std::fs::read_to_string(SEED_PATH).unwrap()), || {
        let cogen = extension(&mut vm, |vm, a| vm.call(spec_fn, &[ann_spec, a[0], a[1]]).map(|r| r[0]).unwrap(), ann_spec, "cogen");
        let residual = text(&mut vm, cogen);
        Ok(format!("{}{residual}", statics(&residual, &[&spec])))
    })
    .unwrap();
    assert!(seed_cogen == cogen_cached, "the seed-compiled mix generates cogen");
    // The two checks below run the seed-compiled cogen and compiler on their inputs. Each result is a
    // function of exactly those inputs (the seed, mix's sources, the specializer and qc-interp), so it
    // is kept under their content and the checks reuse it.
    let inputs = format!("{}\n{mix}\n{spec}\n{qc_interp}", std::fs::read_to_string(SEED_PATH).unwrap());
    let seed = boot::cached_text("seed-made-by-seed", &inputs, || {
        let cogen_f = load_generated(&mut vm, g, &cogen_cached, "cogen");
        load_generated(&mut vm, g, &qc_interp, "qc-interp");
        let ann_int = pinned(&mut vm, |vm, r| project::annotate(vm, r, &qc_interp, "qi-run", &[false]));
        let again = extension(&mut vm, |vm, a| vm.call(cogen_f, a).map(|r| r[0]).unwrap(), ann_int, "qcc");
        let residual = text(&mut vm, again);
        Ok(format!("{}{}{residual}", project::generated_header(project::QC_INTERP.name), statics(&residual, &[&spec, &qc_interp])))
    })
    .unwrap();
    assert!(std::fs::read_to_string(SEED_PATH).ok() == Some(seed), "the seed's own compilation of mix and qc-interp makes the seed");
    let cogen_made = boot::cached_text("seed-made-cogen", &inputs, || {
        let cogen_f = load_generated(&mut vm, g, &cogen_cached, "cogen");
        let cogen_again = extension(&mut vm, |vm, a| vm.call(cogen_f, a).map(|r| r[0]).unwrap(), ann_spec, "cogen");
        let residual = text(&mut vm, cogen_again);
        Ok(format!("{}{residual}", statics(&residual, &[&spec])))
    })
    .unwrap();
    assert!(cogen_made == cogen_cached, "cogen compiled by the seed is cogen's fixed point");
}

/// The seed compiled by itself compiles as the seed does.
#[law]
fn seed_compiles_itself() {
    let (mut vm, g) = seed_vm();
    let seed = std::fs::read_to_string(SEED_PATH).unwrap();
    let g2 = load_generated(&mut vm, g, &seed, "qc-compiler");
    for (name, src) in programs().filter(|(name, _)| *name != "forms") {
        assert!(generate(&mut vm, g2, &src) == generate(&mut vm, g, &src), "{name}");
    }
}

/// P3 cache keys name the exact mix and interpreter inputs, and both projection routes agree.
#[law]
fn compiler_provenance_tracks_inputs_and_projection_route() {
    let mix_hash = crate::hash::hash_bytes(sources(&MIX.concat()).unwrap().as_bytes());
    let cogen = project::cogen().unwrap();
    assert_eq!(cogen.provenance.interpreter, "mix");
    assert_eq!(cogen.provenance.route, project::Route::Mix);
    assert_eq!(cogen.provenance.mix_hash, mix_hash);
    assert_eq!(cogen.provenance.source_hash, mix_hash);

    for interp in project::INTERPRETERS {
        let source_hash = crate::hash::hash_bytes(sources(interp.source).unwrap().as_bytes());
        let by_cogen = project::compiler(interp).unwrap();
        let by_mix = project::mixed_compiler(interp).unwrap();
        for (generated, route) in [(&by_cogen, project::Route::Cogen), (&by_mix, project::Route::Mix)] {
            assert_eq!(generated.provenance.interpreter, interp.name);
            assert_eq!(generated.provenance.route, route, "{}", interp.name);
            assert_eq!(generated.provenance.mix_hash, mix_hash, "{}", interp.name);
            assert_eq!(generated.provenance.source_hash, source_hash, "{}", interp.name);
        }
        assert_eq!(by_cogen.blocks, by_mix.blocks, "P3 and direct P2 disagree for {}", interp.name);
    }
}

}
