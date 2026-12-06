//! VM regressions: intl collator roots.

use super::*;
use quench_runtime_intl::intl_collator::IntlCollatorVm;
use quench_runtime_intl::intl_number::IntlNumberVm;
use quench_runtime_intl::intl_plural_rules::IntlPluralRulesVm;
use quench_runtime_intl::intl_relative::IntlRelativeVm;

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
                let source = format!(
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
                );
                let program = compile(&source, "collator-boxed-roots.js").unwrap();
                let mut vm = Vm::new(TestHost::default().with_test262());
                vm.execute(&program).unwrap();
                let constructor = *vm
                    .realm
                    .intrinsics
                    .intl_collator_constructors
                    .get(&vm.realm.globals)
                    .unwrap();
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let locales = if matches!(phase, "length" | "index" | "locale") {
                    Value::number(42.0)
                } else {
                    vm.heap.alloc_string("en".into())
                };
                let result = vm.intl_collator_construct(
                    &program,
                    &[locales, Value::number(7.0)],
                    constructor,
                );
                assert_eq!(result.is_ok(), !abrupt, "{phase}/{abrupt}");
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                match result {
                    Ok(collator) => {
                        let owner = vm.heap.root(collator);
                        vm.collect_now(&program);
                        let left = vm.heap.alloc_string("a".into());
                        let right = vm.heap.alloc_string("b".into());
                        let result = vm
                            .intl_collator_native(
                                &program,
                                Native::IntlCollatorCompare,
                                collator,
                                &[left, right],
                            )
                            .unwrap();
                        assert_eq!(result.as_number(), Some(-1.0), "{phase}");
                        let atom = vm.intern_atom("traceLog");
                        let logger = vm.own_property(vm.realm.globals, atom).unwrap();
                        let trace = vm
                            .call_value(&program, logger, Value::UNDEFINED, &[])
                            .unwrap();
                        let prefix = if matches!(phase, "length" | "index" | "locale") {
                            "length,index,locale,"
                        } else {
                            ""
                        };
                        assert_eq!(
                            vm.to_string(&program, trace).unwrap(),
                            format!(
                                "{prefix}usage,usage-string,localeMatcher,collation,numeric,caseFirst,sensitivity,ignorePunctuation"
                            ),
                            "{phase}"
                        );
                        vm.heap.release_root(owner);
                    }
                    Err(error) => {
                        let kind = vm.intern_atom("kind");
                        let value = vm
                            .own_property(error.thrown_value().unwrap(), kind)
                            .unwrap();
                        assert_eq!(vm.to_string(&program, value).unwrap(), phase);
                    }
                }
                vm.collect_now(&program);
            }
        }
    }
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
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    vm.execute(&program).unwrap();
                    let intl = vm.intern_atom("Intl");
                    vm.materialize_lazy_data_property(
                        &program,
                        vm.realm.globals,
                        super::super::property_key::PropertyKey::string(intl),
                    )
                    .unwrap();
                    let intl = vm.own_property(vm.realm.globals, intl).unwrap();
                    let name = vm.intern_atom(kind);
                    let constructor = vm.own_property(intl, name).unwrap();
                    let locale = vm.heap.alloc_string("en".into());
                    let weak = vm.heap.weak_handle(locale).unwrap();
                    let locale_owner = vm.heap.root(locale);
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = match kind {
                        "NumberFormat" => vm.intl_number_format_construct(
                            &program,
                            &[locale, Value::number(7.0)],
                            constructor,
                        ),
                        "PluralRules" => vm.intl_plural_rules_construct(
                            &program,
                            &[locale, Value::number(7.0)],
                            constructor,
                        ),
                        "RelativeTimeFormat" => vm.intl_relative_time_format_construct(
                            &program,
                            &[locale, Value::number(7.0)],
                            constructor,
                        ),
                        _ => unreachable!(),
                    };
                    assert_eq!(result.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    assert_eq!(vm.heap.weak_value(weak), Some(locale), "{kind}/{phase}");
                    match result {
                        Ok(instance) => {
                            let owner = vm.heap.root(instance);
                            vm.collect_now(&program);
                            let atom = vm.intern_atom("inspect");
                            let inspect = vm.own_property(vm.realm.globals, atom).unwrap();
                            let output = vm
                                .call_value(&program, inspect, Value::UNDEFINED, &[instance])
                                .unwrap();
                            assert_eq!(
                                vm.to_string(&program, output).unwrap(),
                                expected,
                                "{kind}/{phase}"
                            );
                            assert_coerced_trace_log(&mut vm, &program, kind, phase);
                            vm.heap.release_root(owner);
                        }
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), phase);
                        }
                    }
                    vm.heap.release_root(locale_owner);
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(weak).is_none());
                }
            }
        }
    }
}

fn assert_coerced_trace_log(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    kind: &str,
    phase: &str,
) {
    let atom = vm.intern_atom("traceLog");
    let logger = vm.own_property(vm.realm.globals, atom).unwrap();
    let trace = vm
        .call_value(&program, logger, Value::UNDEFINED, &[])
        .unwrap();
    assert_eq!(
        vm.to_string(&program, trace).unwrap(),
        "matcher,convert,selected",
        "{kind}/{phase}"
    );
}
