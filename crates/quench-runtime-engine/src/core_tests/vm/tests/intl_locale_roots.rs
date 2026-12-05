//! VM regressions: intl locale roots.

use super::*;
use quench_runtime_intl::intl_datetime::IntlDatetimeVm;
use quench_runtime_intl::intl_display_names::IntlDisplayNamesVm;
use quench_runtime_intl::intl_duration_format::IntlDurationFormatVm;
use quench_runtime_intl::intl_namespace::locale_object::IntlNamespaceLocaleVm;

#[test]
fn intl_constructor_views_survive_prototype_and_option_callbacks() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (kind, key, expected) in [
            ("DisplayNames", "type", "language"),
            ("DurationFormat", "style", "short"),
            ("DateTimeFormat", "year", "numeric"),
        ] {
            for phase in ["prototype", "locale", "matcher", "convert", "selected"] {
                for abrupt in [false, true] {
                    let source = format!(
                        r#"
                    function hit(name){{if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function matcher(){{return {{toString(){{hit('convert');return 'lookup';}}}};}}
                    function locales(){{return {{get length(){{hit('locale');return 1;}},0:'en'}};}}
                    function options(){{var value={{get localeMatcher(){{hit('matcher');return matcher();}}}};Object.defineProperty(value,'{key}',{{get(){{hit('selected');return '{expected}';}}}});return value;}}
                    function target(){{return new Proxy(function(){{}},{{get(value,key){{if(key==='prototype'){{hit('prototype');return {{marker:'expected'}};}}return Reflect.get(value,key);}}}});}}
                    function inspect(value){{return Object.getPrototypeOf(value).marker+':'+Intl.{kind}.prototype.resolvedOptions.call(value)['{key}'];}}
                    "#
                    );
                    let program = compile(&source, "intl-constructor-views.js").unwrap();
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    vm.execute(&program).unwrap();
                    let mut args = Vec::new();
                    let mut owners = Vec::new();
                    for name in ["locales", "options", "target"] {
                        let atom = vm.intern_atom(name);
                        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                        let value = vm
                            .call_value(&program, factory, Value::UNDEFINED, &[])
                            .unwrap();
                        args.push(value);
                        owners.push(vm.heap.root(value));
                    }
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = match kind {
                        "DisplayNames" => {
                            vm.intl_display_names_construct(&program, &args[..2], args[2])
                        }
                        "DurationFormat" => {
                            vm.intl_duration_format_construct(&program, &args[..2], args[2])
                        }
                        "DateTimeFormat" => {
                            vm.intl_date_time_format_construct(&program, &args[..2], args[2])
                        }
                        _ => unreachable!(),
                    };
                    assert_eq!(result.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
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
                                format!("expected:{expected}"),
                                "{kind}/{phase}"
                            );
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
                    for owner in owners {
                        vm.heap.release_root(owner);
                    }
                    vm.collect_now(&program);
                }
            }
        }
    }
}

#[test]
fn intl_locale_roots_boxed_options_and_fresh_prototype_views() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for kind in ["boxed", "object"] {
            for phase in [
                "language-string",
                "prototype",
                "tag",
                "language",
                "region",
                "calendar",
                "calendar-string",
            ] {
                for abrupt in [false, true] {
                    let source = format!(
                        r#"
                    var trace=[];
                    function hit(name){{trace.push(name);if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                    function language(){{return {{toString(){{hit('language-string');return 'fr';}}}};}}
                    function calendar(){{return {{toString(){{hit('calendar-string');return 'gregory';}}}};}}
                    Object.defineProperty(Number.prototype,'language',{{configurable:true,get(){{hit('language');return language();}}}});
                    Object.defineProperty(Number.prototype,'region',{{configurable:true,get(){{hit('region');return 'US';}}}});
                    Object.defineProperty(Number.prototype,'calendar',{{configurable:true,get(){{hit('calendar');return calendar();}}}});
                    function tag(){{return {{toString(){{hit('tag');return 'en';}}}};}}
                    function options(){{return '{kind}'==='boxed'?7:Object.create(Number.prototype);}}
                    function target(){{return new Proxy(function(){{}},{{get(value,key){{if(key==='prototype'){{hit('prototype');return {{marker:'expected'}};}}return Reflect.get(value,key);}}}});}}
                    function inspect(value){{return Object.getPrototypeOf(value).marker+'|'+Intl.Locale.prototype.toString.call(value);}}
                    function traceLog(){{return trace.join(',');}}
                    "#
                    );
                    let program = compile(&source, "intl-locale-views.js").unwrap();
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    vm.execute(&program).unwrap();
                    let mut args = Vec::new();
                    let mut owners = Vec::new();
                    for name in ["tag", "options", "target"] {
                        let atom = vm.intern_atom(name);
                        let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                        let value = vm
                            .call_value(&program, factory, Value::UNDEFINED, &[])
                            .unwrap();
                        args.push(value);
                        owners.push(vm.heap.root(value));
                    }
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = vm.intl_namespace_construct(
                        &program,
                        Native::IntlLocale,
                        &args[..2],
                        args[2],
                    );
                    assert_eq!(result.is_ok(), !abrupt, "{kind}/{phase}/{abrupt}");
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    match result {
                        Ok(instance) => {
                            let weak = vm.heap.weak_handle(instance).unwrap();
                            let owner = vm.heap.root(instance);
                            vm.collect_now(&program);
                            let atom = vm.intern_atom("inspect");
                            let function = vm.own_property(vm.realm.globals, atom).unwrap();
                            let output = vm
                                .call_value(&program, function, Value::UNDEFINED, &[instance])
                                .unwrap();
                            assert_eq!(
                                vm.to_string(&program, output).unwrap(),
                                "expected|fr-US-u-ca-gregory",
                                "{kind}/{phase}"
                            );
                            let atom = vm.intern_atom("traceLog");
                            let function = vm.own_property(vm.realm.globals, atom).unwrap();
                            let output = vm
                                .call_value(&program, function, Value::UNDEFINED, &[])
                                .unwrap();
                            assert_eq!(
                                vm.to_string(&program, output).unwrap(),
                                "prototype,tag,language,language-string,region,calendar,calendar-string",
                                "{kind}/{phase}"
                            );
                            vm.heap.release_root(owner);
                            vm.collect_now(&program);
                            assert!(vm.heap.weak_value(weak).is_none());
                        }
                        Err(error) => {
                            let atom = vm.intern_atom("kind");
                            let value = vm
                                .own_property(error.thrown_value().unwrap(), atom)
                                .unwrap();
                            assert_eq!(vm.to_string(&program, value).unwrap(), phase);
                        }
                    }
                    for owner in owners {
                        vm.heap.release_root(owner);
                    }
                    vm.collect_now(&program);
                }
            }
        }
    }
}

#[test]
fn intl_supported_locales_roots_callback_views_and_releases_results() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for service in [
            "RelativeTimeFormat",
            "Segmenter",
            "Collator",
            "NumberFormat",
            "DateTimeFormat",
            "PluralRules",
            "DurationFormat",
            "ListFormat",
            "DisplayNames",
        ] {
            for kind in ["boxed", "object"] {
                for phase in [
                    "length",
                    "has",
                    "index",
                    "locale",
                    "matcher",
                    "matcher-string",
                ] {
                    for abrupt in [false, true] {
                        let source = format!(
                            r#"
                        var trace=[];
                        function hit(name){{trace.push(name);if(name==='{phase}'){{$262.gc();if({abrupt})throw {{kind:name}};}}}}
                        function locale(){{return {{toString(){{hit('locale');return 'en';}}}};}}
                        function matcher(){{return {{toString(){{hit('matcher-string');return 'lookup';}}}};}}
                        Object.defineProperty(Number.prototype,'localeMatcher',{{configurable:true,get(){{hit('matcher');return matcher();}}}});
                        function locales(){{return new Proxy({{length:1}},{{get(value,key){{if(key==='length'){{hit('length');return 1;}}hit('index');return locale();}},has(){{hit('has');return true;}}}});}}
                        function options(){{return '{kind}'==='boxed'?7:Object.create(Number.prototype);}}
                        function query(){{return Intl['{service}'].supportedLocalesOf;}}
                        function inspect(value){{return value.join(',')+'|'+trace.join(',');}}
                        "#
                        );
                        let program = compile(&source, "intl-supported-locales-views.js").unwrap();
                        let mut vm = Vm::new(TestHost::default().with_test262());
                        vm.execute(&program).unwrap();
                        let mut inputs = Vec::new();
                        let mut owners = Vec::new();
                        for name in ["query", "locales", "options"] {
                            let atom = vm.intern_atom(name);
                            let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                            let value = vm
                                .call_value(&program, factory, Value::UNDEFINED, &[])
                                .unwrap();
                            inputs.push(value);
                            owners.push(vm.heap.root(value));
                        }
                        let roots = vm.heap.root_count_for_test();
                        let calls = vm.active_call_roots.len();
                        let result =
                            vm.call_value(&program, inputs[0], Value::UNDEFINED, &inputs[1..]);
                        assert_eq!(result.is_ok(), !abrupt, "{service}/{kind}/{phase}/{abrupt}");
                        assert_eq!(vm.heap.root_count_for_test(), roots);
                        assert_eq!(vm.active_call_roots.len(), calls);
                        match result {
                            Ok(value) => {
                                let weak = vm.heap.weak_handle(value).unwrap();
                                let owner = vm.heap.root(value);
                                vm.collect_now(&program);
                                let atom = vm.intern_atom("inspect");
                                let function = vm.own_property(vm.realm.globals, atom).unwrap();
                                let output = vm
                                    .call_value(&program, function, Value::UNDEFINED, &[value])
                                    .unwrap();
                                assert_eq!(
                                    vm.to_string(&program, output).unwrap(),
                                    "en|length,has,index,locale,matcher,matcher-string",
                                    "{service}/{kind}/{phase}"
                                );
                                vm.heap.release_root(owner);
                                vm.collect_now(&program);
                                assert!(vm.heap.weak_value(weak).is_none());
                            }
                            Err(error) => {
                                let atom = vm.intern_atom("kind");
                                let value = vm
                                    .own_property(error.thrown_value().unwrap(), atom)
                                    .unwrap();
                                assert_eq!(vm.to_string(&program, value).unwrap(), phase);
                            }
                        }
                        for owner in owners {
                            vm.heap.release_root(owner);
                        }
                        vm.collect_now(&program);
                    }
                }
            }
        }
    }
}
