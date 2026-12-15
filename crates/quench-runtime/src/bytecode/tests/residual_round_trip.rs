//! Bytecode tests: residual round trip.

use super::*;

#[test]
fn promoted_parameter_registers_survive_residual_round_trip() {
    let program = crate::Engine::specialize(
        "function read(value) { return value + 1; }",
        "promoted-registers.js",
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("quench-promoted-registers-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        decoded.function(1).local_registers,
        program.function(1).local_registers
    );
    decoded.validate().unwrap();
}

#[test]
fn eval_binding_declarations_survive_residual_round_trip() {
    let source = r#"
    function outer(parameter) {
        try { throw 1; } catch (caught) {
            return function inner() { let lexical = 2; eval('parameter + caught + lexical'); };
        }
    }
    { let blocked = 3; with ({blocked: 4}) {
        blocked; blocked = 5; typeof blocked; delete blocked;
        let nested = 6; eval('nested');
    } }
"#;
    let program = crate::Engine::specialize(source, "eval-bindings.js").unwrap();
    let path = std::env::temp_dir().join(format!("quench-eval-bindings-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let encoded = std::fs::read(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    decoded.write_binary(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), encoded);
    std::fs::remove_file(path).unwrap();
    assert_declarations_recorded(&decoded);
    assert_nested_binding_depth_is_validated(&decoded);
    assert!(EvalBindingDeclaration::from_binary_tag(u8::MAX).is_err());
}

/// The eval-declared names of `decoded` and their declarations are all recorded.
fn assert_declarations_recorded(decoded: &ResidualProgram) {
    let declarations = decoded
        .functions
        .iter()
        .flat_map(|function| {
            function
                .name_bindings
                .resolved()
                .into_iter()
                .chain(
                    function
                        .binding_sites
                        .iter()
                        .flat_map(|site| site.bindings.iter().copied()),
                )
                .map(|binding| {
                    (
                        decoded.atoms[binding.atom as usize].as_ref(),
                        binding.declaration,
                    )
                })
        })
        .collect::<Vec<_>>();
    for (name, expected) in [
        ("parameter", EvalBindingDeclaration::Variable),
        ("caught", EvalBindingDeclaration::CatchParameter),
        ("lexical", EvalBindingDeclaration::Lexical),
        ("inner", EvalBindingDeclaration::Lexical),
        ("blocked", EvalBindingDeclaration::Lexical),
    ] {
        assert!(
            declarations.contains(&(name, expected)),
            "{name}: {declarations:?}"
        );
    }
}

/// A `nested` eval binding is recorded at its `with` depth, and a binding whose depth overflows
/// fails validation.
fn assert_nested_binding_depth_is_validated(decoded: &ResidualProgram) {
    let nested = decoded
        .atoms
        .iter()
        .position(|atom| atom == "nested")
        .map(|position| Atom::from_raw(position as u32))
        .unwrap();
    assert!(
        decoded
            .functions
            .iter()
            .flat_map(|function| {
                function
                    .binding_sites
                    .iter()
                    .flat_map(|site| &site.bindings)
            })
            .any(|binding| binding.atom == nested && binding.with_depth == 1)
    );
    let mut invalid = decoded.clone();
    let binding = invalid
        .functions
        .iter_mut()
        .flat_map(|function| {
            function
                .binding_sites
                .iter_mut()
                .flat_map(|site| &mut site.bindings)
        })
        .find(|binding| binding.atom == nested)
        .unwrap();
    binding.with_depth = u16::MAX;
    assert!(invalid.validate().is_err());
}

#[test]
fn instance_initializer_plan_survives_round_trip_and_rejects_invalid_owners() {
    let program = crate::Engine::specialize(
        "class Base {} class Derived extends Base {field=1; constructor(){(()=>super())();}}",
        "instance-initializer.js",
    )
    .unwrap();
    // The invalid variants below change records in place, which needs them compiled.
    program.compile_released();
    let owner = (0..program.functions.len())
        .position(|index| program.function(index).instance_initializer().is_some())
        .unwrap();
    let initializer = program.function(owner).instance_initializer().unwrap();
    let path = std::env::temp_dir().join(format!(
        "quench-instance-initializer-{}",
        std::process::id()
    ));
    program.write_binary(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    assert_eq!(
        decoded.function(owner).instance_initializer(),
        Some(initializer)
    );
    decoded.write_binary(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    for plan in [program.functions.len() as u32, owner as u32, 0] {
        let mut invalid = program.clone();
        invalid.functions[owner].set_instance_initializer(plan);
        invalid.write_binary(&path).unwrap();
        assert!(ResidualProgram::read_binary(&path).is_err());
    }
    let mut invalid = program;
    invalid.functions[initializer as usize].parent = Some(owner as u32);
    assert!(invalid.validate().is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn closure_reads_survive_round_trip() {
    // A cached program must trace its closures' environments as its compilation does.
    let program = crate::Engine::specialize(
        "function make() { const kept = {}, other = {}; const sibling = () => other; sibling(); return () => kept; }",
        "closure-reads.js",
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!("quench-closure-reads-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let demands = |program: &ResidualProgram| -> Vec<String> {
        let reads = program
            .closure_reads
            .as_ref()
            .expect("a compiled program has closure reads");
        (0..program.functions.len() as u32)
            .flat_map(|function| (1..=2).map(move |distance| (function, distance)))
            .map(|(function, distance)| format!("{:?}", reads.demand(function, distance)))
            .collect()
    };
    assert_eq!(demands(&decoded), demands(&program));
}

#[test]
fn scoped_binding_sites_survive_residual_round_trip() {
    let source = "for (let x of [1]) { with ({}) { x++; } }";
    for generic in [false, true] {
        let program = if generic {
            crate::Engine::specialize_unspecialized(source, "binding-sites.js")
        } else {
            crate::Engine::specialize(source, "binding-sites.js")
        }
        .unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-binding-sites-{}-{generic}",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        let decoded = ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(
            program
                .functions
                .iter()
                .any(|function| !function.binding_sites.is_empty())
        );
        for (before, after) in program.functions.iter().zip(&decoded.functions) {
            assert_eq!(before.binding_sites, after.binding_sites);
        }
        crate::Runtime::new(crate::SystemHost)
            .execute(&decoded)
            .unwrap();
    }
}
