//! VM regressions: diagnostics.

use super::super::object_descriptors::PropertyDescriptorRecord;
use super::*;
use quench_runtime::{Diagnostic, ResidualProgram};

type ModuleCompileFn = fn(&str, &str) -> Result<ResidualProgram, Vec<Diagnostic>>;

fn install_uninitialized_module_environment(vm: &mut Vm, program: &ResidualProgram) {
    let environment = vm
        .heap
        .alloc_environment(
            Value::NULL,
            super::super::ROOT_FUNCTION_ID,
            vec![Value::DELETED; program.function(0).local_atoms.len()]
                .into_boxed_slice()
                .into(),
            quench_runtime::heap::EnvironmentScopeRef::new(
                quench_runtime::heap::EnvironmentScope {
                    program: Some(super::super::program_store::ProgramId::MAIN.raw()),
                    root_eval_scope: false,
                    binding_site_pc: None,
                    dynamic_bindings: vec![].into(),
                    with_objects: Box::default(),
                },
            ),
        )
        .0;
    vm.program_state
        .programs
        .set_module_environment(super::super::program_store::ProgramId::MAIN, environment);
}

fn bind_namespace_export(
    vm: &mut Vm,
    namespace: Value,
    atom: quench_runtime::bytecode::Atom,
    slot: usize,
) {
    let object = vm.object_data_mut(namespace).unwrap();
    object.set_proto(Value::NULL);
    object.set_module_namespace();
    object.set_module_bindings(vec![(
        atom,
        super::super::program_store::ProgramId::MAIN,
        u16::try_from(slot).unwrap(),
    )]);
    object.set_extensible(false);
}

/// A module namespace whose single export `answer` is still uninitialized, with its atom.
fn uninitialized_export_namespace(
    vm: &mut Vm,
    program: &ResidualProgram,
) -> (Value, quench_runtime::bytecode::Atom) {
    let namespace = vm.object();
    // A namespace takes its own dictionary shape, as `Vm::module_namespace` gives it.
    vm.mark_object_dictionary(namespace, super::super::DictionaryTrigger::ModuleNamespace);
    let atom = vm.intern_atom("answer");
    vm.set_property(namespace, atom, Value::UNDEFINED).unwrap();
    let slot = program
        .function(0)
        .local_atoms
        .iter()
        .position(|candidate| *candidate == atom)
        .unwrap();
    install_uninitialized_module_environment(vm, program);
    namespace_answer_attributes(vm, namespace, atom);
    bind_namespace_export(vm, namespace, atom, slot);
    (namespace, atom)
}

fn namespace_operation(
    vm: &mut Vm,
    program: &ResidualProgram,
    operation: &str,
    namespace: Value,
    atom: quench_runtime::bytecode::Atom,
    key: Value,
) -> Result<Value, JsError> {
    match operation {
        "get" => vm.get_property(program, namespace, atom),
        "descriptor" => vm.object_get_own_property_descriptor(program, &[namespace, key]),
        "define" => vm
            .define_own_property_record(
                program,
                namespace,
                key,
                PropertyDescriptorRecord::data(Value::number(42.0)),
            )
            .map(Vm::integrity_bool),
        "seal" | "freeze" => vm.object_set_integrity(program, &[namespace], operation == "freeze"),
        "is-sealed" | "is-frozen" => {
            vm.object_is_integrity_level(program, &[namespace], operation == "is-frozen")
        }
        _ => unreachable!(),
    }
}

fn check_uninitialized_namespace_operation(compile: ModuleCompileFn, operation: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = compile("export let answer;", "uninitialized-module-export.mjs").unwrap();
    vm.initialize(&program).unwrap();
    let (namespace, atom) = uninitialized_export_namespace(&mut vm, &program);
    let key = vm.core.heap.alloc_string("answer".into());
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let outcome = namespace_operation(&mut vm, &program, operation, namespace, atom, key);
    let error = outcome.unwrap_err();
    assert!(
        vm.format_error(&program, &error)
            .starts_with("ReferenceError:"),
        "{operation}"
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
}

#[test]
fn module_namespace_operations_share_uninitialized_export_errors() {
    for compile in [
        Engine::specialize_module as ModuleCompileFn,
        Engine::specialize_module_unspecialized,
    ] {
        for operation in [
            "get",
            "descriptor",
            "define",
            "seal",
            "freeze",
            "is-sealed",
            "is-frozen",
        ] {
            check_uninitialized_namespace_operation(compile, operation);
        }
    }
}

fn namespace_answer_attributes(
    vm: &mut Vm,
    namespace: Value,
    atom: quench_runtime::bytecode::Atom,
) {
    let attributes = super::super::PropertyAttributes {
        configurable: false,
        ..super::super::DEFAULT_PROPERTY_ATTRIBUTES
    };
    vm.set_property_attributes(
        namespace,
        super::super::property_key::PropertyKey::string(atom),
        attributes,
    );
}

#[test]
fn rejected_property_assignments_preserve_diagnostics_and_proxy_effects() {
    let source = r#"
const out=[],events=[],marker={};function store(target,key){'use strict';target[key]=1}function field(target){'use strict';target.x=1}function check(tag,fn){try{fn();out.push([tag,'ok'])}catch(e){out.push([tag,e.name,e.message,e===marker])}}
for(const [name,target] of [['undefined',undefined],['null',null],['boolean',false],['number',1],['string','abc'],['symbol',Symbol('s')],['bigint',1n],['frozen',Object.freeze({x:0})],['sealed',Object.preventExtensions({})],['getter',Object.defineProperty({},'x',{get(){events.push('unexpected-get')}})]])for(const fn of [field,t=>store(t,'x')])check(name,()=>fn(target));
const handler={get set(){events.push('trap-get');return function(t,k,v){events.push('trap-call');delete handler.set;return false}}};check('proxy',()=>store(new Proxy({},handler),'x'));
check('proxy-readonly',()=>store(new Proxy(Object.freeze({x:0}),{}),'x'));check('proxy-extend',()=>store(new Proxy(Object.preventExtensions({}),{}),'x'));check('nested',()=>field(new Proxy(new Proxy({}, {set(){events.push('inner');return false}}),{})));
check('setter-original',()=>field({set x(v){throw marker}}));const hostile={get toString(){events.push('unexpected-string');throw marker},get [Symbol.toStringTag](){events.push('unexpected-tag');throw marker}};Object.defineProperty(hostile,'x',{value:0,writable:false});check('hostile',()=>field(hostile));for(const key of ['0','length','5'])check(['string',key],()=>store('abc',key));Object.defineProperty(Boolean.prototype,'x',{configurable:true,get(){events.push('unexpected-boolean-get')}});check('primitive-getter',()=>field(false));delete Boolean.prototype.x;out.push(['reflect',Reflect.set(new Proxy({}, {set(){return false}}),'x',1)]);out.push(events);print(JSON.stringify(out));

"#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "assignment-diagnostics.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "assignment-diagnostics.js").unwrap(),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [
                r#"[["undefined","TypeError","Cannot set properties of undefined (setting 'x')",false],["undefined","TypeError","Cannot set properties of undefined (setting 'x')",false],["null","TypeError","Cannot set properties of null (setting 'x')",false],["null","TypeError","Cannot set properties of null (setting 'x')",false],["boolean","TypeError","Cannot create property 'x' on boolean 'false'",false],["boolean","TypeError","Cannot create property 'x' on boolean 'false'",false],["number","TypeError","Cannot create property 'x' on number '1'",false],["number","TypeError","Cannot create property 'x' on number '1'",false],["string","TypeError","Cannot create property 'x' on string 'abc'",false],["string","TypeError","Cannot create property 'x' on string 'abc'",false],["symbol","TypeError","Cannot create property 'x' on symbol 'Symbol(s)'",false],["symbol","TypeError","Cannot create property 'x' on symbol 'Symbol(s)'",false],["bigint","TypeError","Cannot create property 'x' on bigint '1'",false],["bigint","TypeError","Cannot create property 'x' on bigint '1'",false],["frozen","TypeError","Cannot assign to read only property 'x' of object '#<Object>'",false],["frozen","TypeError","Cannot assign to read only property 'x' of object '#<Object>'",false],["sealed","TypeError","Cannot add property x, object is not extensible",false],["sealed","TypeError","Cannot add property x, object is not extensible",false],["getter","TypeError","Cannot set property x of #<Object> which has only a getter",false],["getter","TypeError","Cannot set property x of #<Object> which has only a getter",false],["proxy","TypeError","'set' on proxy: trap returned falsish for property 'x'",false],["proxy-readonly","TypeError","Cannot assign to read only property 'x' of object '#<Object>'",false],["proxy-extend","TypeError","Cannot define property x, object is not extensible",false],["nested","TypeError","'set' on proxy: trap returned falsish for property 'x'",false],["setter-original",null,null,true],["hostile","TypeError","Cannot assign to read only property 'x' of object '[object Object]'",false],[["string","0"],"TypeError","Cannot assign to read only property '0' of string 'abc'",false],[["string","length"],"TypeError","Cannot assign to read only property 'length' of string 'abc'",false],[["string","5"],"TypeError","Cannot create property '5' on string 'abc'",false],["primitive-getter","TypeError","Cannot set property x of [object Boolean] which has only a getter",false],["reflect",false],["trap-get","trap-call","inner"]]"#
            ]
        );
    }
}
