//! VM regressions: intl collator roots.

use super::*;
use quench_runtime_intl::intl_collator::IntlCollatorVm;
use quench_runtime_intl::intl_number::IntlNumberVm;
use quench_runtime_intl::intl_plural_rules::IntlPluralRulesVm;
use quench_runtime_intl::intl_relative::IntlRelativeVm;

/// The script whose boxed collator options throw or convert at `phase` (abruptly if `abrupt`).
fn collator_boxed_source(phase: &str, abrupt: bool) -> String {
    format!(
        r#"
                void Intl.Collator; // The lazy Intl namespace makes the realm's Collator on first read.
                var trace=[];function traceLog(){{return trace.join(',');}}
                function hit(name){{trace.push(name);if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                function localeValue(){{return {{toString(){{hit('locale');return 'en';}}}};}}
                function usageValue(){{return {{toString(){{hit('usage-string');return 'sort';}}}};}}
                Object.defineProperty(Number.prototype,'length',{{configurable:true,get(){{hit('length');return 1;}}}});
                Object.defineProperty(Number.prototype,'0',{{configurable:true,get(){{hit('index');return localeValue();}}}});
                for(var key of ['usage','localeMatcher','collation','numeric','caseFirst','sensitivity','ignorePunctuation']){{
                    ((name)=>Object.defineProperty(Number.prototype,name,{{configurable:true,get(){{hit(name);if(name==='usage')return usageValue();return undefined;}}}}))(key);
                }}
                "#
    )
}

#[test]
fn collator_construction_roots_boxed_locale_and_option_views() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for phase in [
            "usage-string",
            "usage",
            "length",
            "index",
            "locale",
            "localeMatcher",
            "collation",
            "numeric",
            "caseFirst",
            "sensitivity",
            "ignorePunctuation",
        ] {
            for abrupt in [false, true] {
                let source = collator_boxed_source(phase, abrupt);
                let program = compile(&source, "collator-boxed-roots.js").unwrap();
                check_collator_construction(&program, phase, abrupt);
            }
        }
    }
}

/// Constructs a collator from a boxed locale and boxed options at `phase`, and checks its roots
/// and the result.
fn check_collator_construction(
    program: &quench_runtime::ResidualProgram,
    phase: &str,
    abrupt: bool,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let constructor = *vm
        .realm
        .intrinsics
        .intl_collator_constructors
        .get(&vm.core.realm.globals)
        .unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let locales = if matches!(phase, "length" | "index" | "locale") {
        Value::number(42.0)
    } else {
        vm.core.heap.alloc_string("en".into())
    };
    let result = vm.intl_collator_construct(program, &[locales, Value::number(7.0)], constructor);
    assert_eq!(result.is_ok(), !abrupt, "{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    match result {
        Ok(collator) => assert_constructed_collator(&mut vm, program, collator, phase),
        Err(error) => {
            let kind = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), kind)
                .unwrap();
            assert_eq!(vm.to_string(program, value).unwrap(), phase);
        }
    }
    vm.collect_now(program);
}

/// Compares a constructed collator and traces the option reads its construction made.
fn assert_constructed_collator(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    collator: Value,
    phase: &str,
) {
    let owner = vm.core.heap.root(collator);
    vm.collect_now(program);
    let left = vm.core.heap.alloc_string("a".into());
    let right = vm.core.heap.alloc_string("b".into());
    let result = vm
        .intl_collator_native(
            program,
            Native::IntlCollatorCompare,
            collator,
            &[left, right],
        )
        .unwrap();
    assert_eq!(result.as_number(), Some(-1.0), "{phase}");
    let atom = vm.intern_atom("traceLog");
    let logger = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let trace = vm
        .call_value(program, logger, Value::UNDEFINED, &[])
        .unwrap();
    let prefix = if matches!(phase, "length" | "index" | "locale") {
        "length,index,locale,"
    } else {
        ""
    };
    assert_eq!(
        vm.to_string(program, trace).unwrap(),
        format!(
            "{prefix}usage,usage-string,localeMatcher,collation,numeric,caseFirst,sensitivity,ignorePunctuation"
        ),
        "{phase}"
    );
    vm.core.heap.release_root(owner);
}

/// The script that traces one coerced Intl option view: its matcher, its selected value, and an abrupt phase.
fn coerced_view_source(phase: &str, abrupt: bool, key: &str, expected: &str, kind: &str) -> String {
    format!(
        r#"
                    var trace=[];
                    function hit(name){{trace.push(name);if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function matcher(){{return {{toString(){{hit('convert');return 'lookup';}}}};}}
                    Object.defineProperty(Number.prototype,'localeMatcher',{{get(){{hit('matcher');return matcher();}},configurable:true}});
                    Object.defineProperty(Number.prototype,'{key}',{{get(){{hit('selected');return '{expected}';}},configurable:true}});
                    function inspect(value){{return Intl.{kind}.prototype.resolvedOptions.call(value)['{key}'];}}
                    function traceLog(){{return trace.join(',');}}
                    "#
    )
}

#[test]
fn intl_coerced_option_views_survive_fresh_conversion_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, key, expected) in [
            ("NumberFormat", "style", "percent"),
            ("PluralRules", "type", "ordinal"),
            ("RelativeTimeFormat", "numeric", "auto"),
        ] {
            for phase in ["convert", "matcher", "selected"] {
                for abrupt in [false, true] {
                    let source = coerced_view_source(phase, abrupt, key, expected, kind);
                    let program = compile(&source, "intl-coerced-view.js").unwrap();
                    check_coerced_view(&program, kind, phase, abrupt, expected);
                }
            }
        }
    }
}

/// Constructs an Intl option view of `kind` from a fresh locale, and checks the roots, the
/// locale's lifetime and the result.
fn check_coerced_view(
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    phase: &str,
    abrupt: bool,
    expected: &str,
) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(program).unwrap();
    let constructor = intl_constructor(&mut vm, program, kind);
    let locale = vm.core.heap.alloc_string("en".into());
    let weak = vm.core.heap.weak_handle(locale).unwrap();
    let locale_owner = vm.core.heap.root(locale);
    let roots = vm.core.heap.root_count_for_test();
    let calls = vm.call_stack.active_call_roots.len();
    let result = construct_coerced_view(&mut vm, program, kind, constructor, locale);
    assert_eq!(result.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert_eq!(vm.call_stack.active_call_roots.len(), calls);
    assert_eq!(
        vm.core.heap.weak_value(weak),
        Some(locale),
        "{kind}/{phase}"
    );
    match result {
        Ok(instance) => {
            assert_constructed_view(&mut vm, program, instance, kind, phase, expected);
        }
        Err(error) => {
            let atom = vm.intern_atom("kind");
            let value = vm
                .own_property(error.thrown_value().unwrap(), atom)
                .unwrap();
            assert_eq!(vm.to_string(program, value).unwrap(), phase);
        }
    }
    vm.core.heap.release_root(locale_owner);
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(weak).is_none());
}

/// The `Intl` constructor `kind` of `program`'s realm, materializing the lazy `Intl` namespace.
fn intl_constructor(vm: &mut Vm, program: &quench_runtime::ResidualProgram, kind: &str) -> Value {
    let intl = vm.intern_atom("Intl");
    vm.materialize_lazy_data_property(
        program,
        vm.core.realm.globals,
        super::super::property_key::PropertyKey::string(intl),
    )
    .unwrap();
    let intl = vm.own_property(vm.core.realm.globals, intl).unwrap();
    let name = vm.intern_atom(kind);
    vm.own_property(intl, name).unwrap()
}

/// Constructs the Intl object of `kind` over `locale` with the options `[locale, 7]`.
fn construct_coerced_view(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    constructor: Value,
    locale: Value,
) -> Result<Value, JsError> {
    let args = [locale, Value::number(7.0)];
    match kind {
        "NumberFormat" => vm.intl_number_format_construct(program, &args, constructor),
        "PluralRules" => vm.intl_plural_rules_construct(program, &args, constructor),
        "RelativeTimeFormat" => vm.intl_relative_time_format_construct(program, &args, constructor),
        _ => unreachable!(),
    }
}

/// Reads the resolved option of a constructed view, and checks its trace.
fn assert_constructed_view(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    instance: Value,
    kind: &str,
    phase: &str,
    expected: &str,
) {
    let owner = vm.core.heap.root(instance);
    vm.collect_now(program);
    let atom = vm.intern_atom("inspect");
    let inspect = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let output = vm
        .call_value(program, inspect, Value::UNDEFINED, &[instance])
        .unwrap();
    assert_eq!(
        vm.to_string(program, output).unwrap(),
        expected,
        "{kind}/{phase}"
    );
    assert_coerced_trace_log(vm, program, kind, phase);
    vm.core.heap.release_root(owner);
}

fn assert_coerced_trace_log(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    phase: &str,
) {
    let atom = vm.intern_atom("traceLog");
    let logger = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let trace = vm
        .call_value(program, logger, Value::UNDEFINED, &[])
        .unwrap();
    assert_eq!(
        vm.to_string(program, trace).unwrap(),
        "matcher,convert,selected",
        "{kind}/{phase}"
    );
}
