//! Eager native images: the publisher's lane bodies and the frozen whole-program facts it folds
//! (method atoms, globals, prototype values, heap-string constants) with their retirement.
use super::*;
use crate::ext_traits::*;

/// Records a method-cache name on the runtime's VM.
trait NameMethodAtom {
    fn name_method_atom(&mut self, atom: quench_runtime::bytecode::Atom);
}
impl<H: quench_runtime::Host> NameMethodAtom for quench_runtime::Runtime<H> {
    fn name_method_atom(&mut self, atom: quench_runtime::bytecode::Atom) {
        self.vm.name_method_atom(atom);
    }
}

/// The program source of `eager_publication_counts_its_functions_and_runs_native_only`.
const EAGER_PUBLICATION_SOURCE: &str = r#"
        function sum(n) { let s = 0; for (let i = 0; i < n; i++) { s += i * 2; } return s; }
        globalThis.answer = sum(1000);
    "#;

// Rewritten from `eager_publication_reports_lane_bodies`: lane bodies are deleted, so an eager
// publication is one AOT image (`AheadImages::compile`) that runs native-only.
#[test]
fn eager_publication_counts_its_functions_and_runs_native_only() {
    let program =
        Engine::specialize_unspecialized(EAGER_PUBLICATION_SOURCE, "eager-report.js").unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
    let counts = native.publication_counts();
    assert!(counts.functions >= 2, "program functions: {counts:?}");
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime.execute_native(&native).unwrap();
    assert_eq!(
        runtime.native_execution_rejections(),
        0,
        "counts: {counts:?}"
    );
    let global = runtime.global_root().unwrap();
    let key = runtime.string_rooted("answer");
    let answer = runtime.get_property_rooted(global, key).unwrap();
    assert_eq!(
        runtime.rooted_value(answer).unwrap().as_number(),
        Some(999_000.0)
    );
}

fn compile_frozen(source: &str) -> (ResidualProgram, quench_runtime::NativeJsProgram) {
    let program = Engine::specialize(source, "frozen.js").unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
    (program, native)
}

/// The source of the method-atom tests: a store loop on `o.a` and a method named `a`.
const METHOD_ATOM_SOURCE: &str = "var o={a:1,b:2}; var owner={a(){return 1},m(){return 2}}; \
     function write(x){for(var i=0;i<3;i++){o.a=x} return o.a} \
     globalThis.answer = write(2) + write(3) + owner.a(); \
     if (globalThis.answer !== 6) throw Error('answer ' + globalThis.answer);";

/// Runs `native` native-only in a fresh runtime that has named `atom` first when given.
fn run_naming(
    native: &quench_runtime::NativeJsProgram,
    atom: Option<quench_runtime::bytecode::Atom>,
) {
    let mut runtime = Runtime::new(TestHost::default());
    if let Some(atom) = atom {
        runtime.name_method_atom(atom);
    }
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime.execute_native(native).unwrap();
    assert_eq!(
        runtime.native_execution_rejections(),
        0,
        "the image runs every function"
    );
}

// Rewritten from the frozen-method-atom tests: an eager image folds no frozen facts any more
// (`FrozenAssumptions` is never built), so a method-cache name changes nothing it runs.
#[test]
fn an_eager_image_runs_its_stores_whether_or_not_a_cache_names_their_atom() {
    let (program, native) = compile_frozen(METHOD_ATOM_SOURCE);
    let a = program.atoms.iter().position(|name| name == "a").unwrap()
        as quench_runtime::bytecode::Atom;
    assert!(
        native.frozen_atoms().is_empty(),
        "held atoms: {:?}",
        native.frozen_atoms()
    );
    run_naming(&native, None);
    run_naming(&native, Some(a));
    assert!(
        !native.frozen_invalidated(),
        "an image without frozen facts has nothing to retire"
    );
}

// Rewritten from the frozen-global, prototype-value, retirement and heap-constant tests: the
// image folds none of these facts now, so each program's guest answer must hold in every VM
// that attaches it (the programs throw on a wrong answer).
#[test]
fn an_eager_image_reads_changed_globals_redefined_prototypes_and_string_constants() {
    for source in [
        r#"
        var SCALE = 3;
        function scale(x) { let s = 0; for (let i = 0; i < 4; i++) { s = (s + x * SCALE) | 0; } return s; }
        globalThis.answer = scale(2);
        globalThis.SCALE = 5;
        globalThis.answer2 = scale(2);
        if (globalThis.answer !== 24 || globalThis.answer2 !== 40) throw Error(globalThis.answer + "," + globalThis.answer2);
    "#,
        r#"
        function C() { this.x = 1; }
        C.prototype.k = 5;
        var c = new C();
        function read(n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + c.k) | 0; } return s; }
        globalThis.answer = read(3);
        Object.defineProperty(C.prototype, "k", { value: 7, configurable: true });
        globalThis.answer2 = read(3);
        if (globalThis.answer !== 15 || globalThis.answer2 !== 21) throw Error(globalThis.answer + "," + globalThis.answer2);
    "#,
        r#"
        function read(n) { let s = 0; for (let i = 0; i < n; i++) { let k = "abc"; if (k.length === 3) s++; } return s; }
        globalThis.answer = read(4);
        if (globalThis.answer !== 4) throw Error("answer " + globalThis.answer);
    "#,
    ] {
        let (_program, native) = compile_frozen(source);
        assert_eq!(native.materialized_constants(), 0, "no frozen constants");
        run_naming(&native, None);
        run_naming(&native, None);
    }
}

#[test]
fn functions_past_the_set_width_keep_a_windowed_map() {
    let locals = quench_runtime::liveness::ROOT_MAP_REGISTERS as usize + 1;
    let parameters = (0..locals)
        .map(|index| format!("p{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let last = locals - 1;
    let source = format!("function wide({parameters}) {{ return p0 + p{last}; }}\nwide(1);\n");
    let program = Engine::specialize(&source, "wide-frame.js").unwrap();
    let wide = (0..program.function_count())
        .find(|index| {
            program.function_get(*index).is_some_and(|function| {
                function.registers > quench_runtime::liveness::ROOT_MAP_REGISTERS
            })
        })
        .expect("the wide body");
    let masks = program
        .register_root_masks(wide as u32)
        .expect("a body past the set width keeps a map");
    assert!(
        masks.is_windowed(),
        "the mask holds one set per register window"
    );
    assert_eq!(
        masks.live_at(0, last),
        Some(true),
        "the second window holds the parameter the body reads"
    );
    let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
    assert_eq!(
        native.publication_counts().wide_frame_functions,
        0,
        "a windowed body has a precise map: {:?}",
        native.publication_counts()
    );
}

#[test]
fn a_function_past_the_old_width_still_has_a_stack_map() {
    // Between the old 256-register width and the current 512, the root map must exist.
    let parameters = (0..300)
        .map(|index| format!("p{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!("function wide({parameters}) {{ return p0; }}\nwide(1);\n");
    let program = Engine::specialize(&source, "wide-frame-half.js").unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
    assert_eq!(
        native.publication_counts().wide_frame_functions,
        0,
        "{:?}",
        native.publication_counts()
    );
}

#[test]
fn functions_past_4096_registers_keep_precise_maps() {
    let parameters = (0..4097)
        .map(|index| format!("p{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!("function wide({parameters}) {{ return p0; }}\nwide(1);\n");
    let program = Engine::specialize(&source, "wide-frame-budget.js").unwrap();
    let wide = (0..program.function_count())
        .find(|index| {
            program
                .function_get(*index)
                .is_some_and(|function| function.registers > 4096)
        })
        .expect("the wide body");
    let masks = program
        .register_root_masks(wide as u32)
        .expect("a body past 4096 keeps a map");
    assert!(
        masks.is_windowed() && masks.live_at(0, 4096).is_some(),
        "nine precise windows"
    );
}

fn run_native_answer(source: &str) {
    let (_program, native) = compile_frozen(source);
    let mut runtime = Runtime::new(TestHost::default());
    runtime.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    runtime.execute_native(&native).unwrap();
    assert_eq!(runtime.native_execution_rejections(), 0);
}

#[test]
fn a_lane_body_leave_continues_in_the_per_pc_fallback() {
    // `String(i)` is no lane instruction: the body leaves there, the fallback runs it and
    // every later record, and the answer is the interpreter's.
    run_native_answer(
        r#"
        function mix(n) { let s = 0; for (let i = 0; i < n; i++) { s += String(i).length + i; } return s; }
        const answer = mix(12);
        if (answer !== 66 + 14) throw Error("answer " + answer);
    "#,
    );
}

#[test]
fn an_ahead_body_reads_the_activations_receiver() {
    run_native_answer(
        r#"
        var o = { k: 4, get() { return this.k + 1; } };
        function sloppy() { return typeof this; }
        function strict() { "use strict"; return this === undefined; }
        if (o.get() !== 5) throw Error("method receiver");
        if (sloppy.call(3) !== "object") throw Error("sloppy coercion");
        if (!strict.call(undefined)) throw Error("strict receiver");
    "#,
    );
}
