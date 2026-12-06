use super::*;
use crate::ext_traits::*;
use crate::native_program::NativeJsProgramOps1 as _;
use quench_runtime::test_host::TestHost;

#[test]
fn native_only_field_probes_use_semantic_specialization_permission() {
    let native = compile_native_field_program();
    let program = native.residual();
    let mut vm = run_native_field_vm(&native);
    assert!(vm.specialized_operations_enabled(program));
    assert!(
        !vm.admits_in_lane(quench_runtime::vm::ProgramId::MAIN, program),
        "native semantics do not admit interpreter lane dispatch"
    );
    let site = |name: &str| value_read_site(program, name);
    let mut global = |name| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.realm.globals, atom).unwrap()
    };
    let own = global("own");
    let function = global("Static");
    let inherited = global("inherited");
    let accessor = global("accessor");
    let own_site = site("readOwn");
    let cell_site = site("readCell");
    let inherited_site = site("readInherited");
    assert_data_probes_hit(
        &mut vm,
        program,
        [own, function, inherited],
        [own_site, cell_site, inherited_site],
    );
    assert_eq!(
        vm.cell_own_field_hit(program, accessor, own_site),
        None,
        "a data probe must leave accessor semantics untouched"
    );
    assert_accessor_read_runs_getter(&mut vm, program, accessor, own_site);
    assert_disabled_probes_are_ineligible(&mut vm, program, own, own_site);
}

/// Runs the native-only field program and returns the VM that holds its globals.
fn run_native_field_vm(native: &quench_runtime::NativeJsProgram) -> Vm {
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(quench_runtime::ExecutionMode::NativeOnly);
    vm.execute_native_program(native, true).unwrap();
    vm
}

/// Each data probe answers from the site's shape: own, cell-own, and holder-resident fields hit
/// with their stored integers.
fn assert_data_probes_hit(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    [own, function, inherited]: [Value; 3],
    [own_site, cell_site, inherited_site]: [u16; 3],
) {
    assert_eq!(
        vm.primary_own_field_hit(program, own, own_site),
        Some(Value::integer(7))
    );
    assert_eq!(
        vm.cell_own_field_hit(program, function, cell_site),
        Some(Value::integer(8))
    );
    assert_eq!(
        vm.primary_holder_field_hit(program, inherited, inherited_site),
        Some(Value::integer(9))
    );
    assert_eq!(
        vm.primary_record_holder_field_hit(program, inherited, inherited_site),
        Some(Value::integer(9))
    );
    assert!(
        matches!(vm.cached_field_hit(program, function, cell_site), FieldCacheProbe::Hit(value)
            if value == Value::integer(8))
    );
}

/// A data probe leaves the accessor alone, and a cached read still runs its getter once.
fn assert_accessor_read_runs_getter(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    accessor: Value,
    own_site: u16,
) {
    let value = vm.intern_atom("value");
    assert_eq!(
        vm.get_field_cached(program, accessor, value, own_site)
            .unwrap(),
        Value::integer(11)
    );
    let calls = vm.intern_atom("getterCalls");
    assert_eq!(
        vm.own_property(vm.realm.globals, calls),
        Some(Value::integer(1))
    );
}

/// Once specialization is disabled, the cached probe reports `Ineligible` for the same site.
fn assert_disabled_probes_are_ineligible(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    own: Value,
    own_site: u16,
) {
    vm.specialized = false;
    assert!(!vm.specialized_operations_enabled(program));
    assert!(matches!(
        vm.cached_field_hit(program, own, own_site),
        FieldCacheProbe::Ineligible
    ));
}

fn compile_native_field_program() -> quench_runtime::NativeJsProgram {
    let program = quench_runtime::Engine::specialize(r#"
            var own={value:7};
            function Static(){}
            Static.value=8;
            var inherited=Object.create({value:9});
            var getterCalls=0;
            var accessor={get value(){getterCalls++;return 11;}};
            function readOwn(object){return object.value;}
            function readCell(object){return object.value;}
            function readInherited(object){return object.value;}
            for(let i=0;i<4;i++){
                if(readOwn(own)!==7||readCell(Static)!==8||readInherited(inherited)!==9)throw 'data';
            }
        "#, "native-field-permission.js").unwrap();
    quench_runtime::NativeJsProgram::compile_eager(program).unwrap()
}

/// The cache site of the `value` field read in function `name` of `program`.
fn value_read_site(program: &quench_runtime::ResidualProgram, name: &str) -> u16 {
    let function = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap();
    program
        .function(function)
        .instructions()
        .filter(|instruction| {
            instruction.op().immediate_role()
                == quench_runtime::bytecode::ImmediateRole::FieldLookup
        })
        .find_map(|instruction| match instruction.field_lookup() {
            Some(quench_runtime::bytecode::FieldLookup::Atom {
                atom, cache_site, ..
            }) if &program.atoms[atom as usize] == "value" => Some(cache_site),
            _ => None,
        })
        .unwrap()
}
