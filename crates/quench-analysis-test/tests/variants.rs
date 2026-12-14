//! Static arguments select residual bodies. Lexical state and heap
//! identities still belong to the source program.

use quench_runtime::Engine;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{self, DecodeContext, abstract_program};

fn project(source: &str) -> Vec<Option<Solved>> {
    let program = Engine::specialize(source, "variants.js").unwrap();
    let mut frame = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
    frame.slots.fill(Slot::ANY);
    let constant_at = |index| staged::Constant::from_pool(&program, index);
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    abstract_program::project(&mut Abstract::default(), &program, context, (0, frame))
}

fn targets(body: &Solved) -> Vec<usize> {
    body.before
        .iter()
        .flatten()
        .filter_map(|row| match row.effect {
            Some(Effect::Direct(target)) => Some(target as usize),
            _ => None,
        })
        .collect()
}

fn body(bodies: &[Option<Solved>], index: usize) -> &Solved {
    bodies[index].as_ref().unwrap()
}

fn exact(body: &Solved, value: i64) {
    let result = body.returned.ty.int_range().unwrap();
    assert_eq!((result.min, result.max), (value, value));
}

#[test]
fn distinct_keys_have_distinct_returns_and_repeated_keys_reuse_a_body() {
    let bodies = project(
        "const t={a:1,b:2}; function read(k){return t[k]}
         read('a'); read('b'); read('a');",
    );
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0], calls[2]);
    assert_ne!(calls[0], calls[1]);
    let a = body(&bodies, calls[0]);
    let b = body(&bodies, calls[1]);
    assert_eq!(a.source, b.source);
    exact(a, 1);
    exact(b, 2);
}

#[test]
fn nested_calls_propagate_keys_to_their_own_callees() {
    let bodies = project(
        "const t={a:1,b:2}; function inner(t,k){return t[k]}
         function outer(k){return inner(t,k)} outer('a'); outer('b');",
    );
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 2);
    for (i, call) in calls.into_iter().enumerate() {
        let outer = body(&bodies, call);
        let inner = body(&bodies, targets(outer)[0]);
        exact(inner, i as i64 + 1);
        exact(outer, i as i64 + 1);
    }
}

#[test]
fn recursion_reuses_a_summary_before_it_returns() {
    let bodies = project("function cycle(k){return cycle(k)} if (unknown) cycle('a'); else cycle('b');");
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 2);
    assert_ne!(calls[0], calls[1]);
    for index in calls {
        assert_eq!(targets(body(&bodies, index)), [index]);
    }
}

#[test]
fn a_call_without_normal_exits_has_no_fallthrough() {
    for source in [
        "function cycle(k){return cycle(k)} cycle('a'); cycle('b');",
        "function fail(k){throw k} fail('a'); fail('b');",
    ] {
        let bodies = project(source);
        let entry = body(&bodies, 0);
        assert_eq!(targets(entry).len(), 1);
        assert_eq!(entry.returned, Slot::UNSET);
    }
}

#[test]
fn late_writes_invalidate_only_the_facts_the_reader_depends_on() {
    let bodies = project(
        "const t={a:1,b:2}; function read(k){return t[k]}
         function update(){t.a=7} read('a'); read('b'); update();",
    );
    let calls = targets(body(&bodies, 0));
    let result = body(&bodies, calls[0]).returned.ty.int_range().unwrap();
    assert!(result.min <= 1 && result.max >= 7);
    exact(body(&bodies, calls[1]), 2);
}

#[test]
fn dynamic_keys_do_not_enter_a_literal_summary() {
    let bodies = project(
        "const t={a:1,b:2}; function read(k){return t[k]}
         read('a'); read(unknown ? 'a' : 'b');",
    );
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 2);
    assert_ne!(calls[0], calls[1]);
    exact(body(&bodies, calls[0]), 1);
    let general = body(&bodies, calls[1]);
    assert_eq!(general.source as usize, calls[1]);
    let result = general.returned.ty.int_range().unwrap();
    assert!(result.min <= 1 && result.max >= 2);
}

#[test]
fn many_distinct_keys_share_a_bounded_general_body() {
    let mut source = String::from("function use(k){return 7}");
    for i in 0..100 {
        source.push_str(&format!("use('x{i}');"));
    }
    let bodies = project(&source);
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 100);
    assert_ne!(calls[0], calls[1]);
    assert!(bodies.len() < calls.len());
    for index in calls {
        exact(body(&bodies, index), 7);
    }
}

fn clock_reads(body: &str) -> usize {
    project(&format!("(function(){{ {body} }})();"))
        .iter()
        .flatten()
        .flat_map(|function| function.before.iter().flatten())
        .filter(|row| matches!(row.effect, Some(Effect::Clock)))
        .count()
}

#[test]
fn clock_samples_survive_numeric_use_and_local_copies() {
    let code = "const a = new Date(); const b = new Date(); return b - a >= 0;";
    assert_eq!(clock_reads(code), 2);
    assert_eq!(clock_reads("return new Date() >= new Date();"), 2);
}

#[test]
fn time_payload_cannot_replace_an_observable_record() {
    for body in [
        "const a = new Date(); return a === a;",
        "const a = new Date(); return a == 0;",
        "const a = new Date(); return a + 0;",
        "const a = new Date(); return a.valueOf;",
        "const a = new Date(); a.valueOf = function(){return 1}; return a - 0;",
        "return new Date(0) - 0;",
        "return Date();",
    ] {
        assert_eq!(clock_reads(body), 0, "{body}");
    }
}

#[test]
fn string_decisions_follow_utf16_order_and_jump_polarity() {
    for (a, b, expected) in [
        ("abc", "abd", true),
        ("abc", "abc", false),
        ("😀", "\u{e000}", true),
    ] {
        let source = format!("(function(a){{if (a < '{b}') return 1; return 0}})('{a}')");
        let bodies = project(&source);
        let body = bodies
            .iter()
            .flatten()
            .find(|body| body.source == 1)
            .unwrap();
        assert_eq!(
            body.returned.ty.int_range().unwrap().min,
            i64::from(expected)
        );
        assert_eq!(
            body.returned.ty.int_range().unwrap().max,
            i64::from(expected)
        );
    }
}

#[test]
fn a_recursive_entry_starts_with_its_own_uninitialized_slots() {
    let bodies = project(
        "function recur(k) {
            var x;
            function capture() { return x; }
            if (k === 'outer') { x = 7; return recur('inner'); }
            return x;
        }
        recur('outer');",
    );
    let outer = body(&bodies, targets(body(&bodies, 0))[0]);
    let inner = body(&bodies, targets(outer)[0]);
    assert_ne!(inner.returned, Slot::UNSET);
    let absent = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Undefined);
    assert!(absent.is_subtype(inner.returned.ty), "{:?}", inner.returned);
}

#[test]
fn a_specialized_body_reports_initialization_to_its_caller() {
    let bodies = project(
        "var value; function init(label) { value = 42; }
         function read() { return value; } init('once'); read();",
    );
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 2);
    assert_ne!(body(&bodies, calls[0]).source as usize, calls[0]);
    exact(body(&bodies, calls[1]), 42);
}

#[test]
fn equal_return_values_do_not_hide_a_new_path_without_a_write() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let bodies = project(
        "var value; function init(flag) { if (flag) value = 42; return 0; }
         function run(flag) { init(flag); return value; } run(true); run(false);",
    );
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls[0], calls[1]);
    let result = body(&bodies, calls[0]).returned.ty;
    assert!(Type::language(ValueType::Undefined).is_subtype(result));
    assert!(Type::immediate(quench_runtime::Value::integer(42)).is_subtype(result));
}

#[test]
fn fixed_view_only_observed_through_geometry_leaves_constants() {
    let bodies = project("function f() { const a = new Float32Array(3.9); return a.byteLength + a.length + a.byteOffset; } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    let mut values = vec![];
    for effect in body.before.iter().flatten().filter_map(|row| row.effect) {
        match effect {
            Effect::FreshView(_) => panic!("geometry kept an allocation"),
            Effect::Constant(value) => values.push(value.as_number().unwrap()),
            _ => {}
        }
    }
    assert_eq!(values, [12.0, 3.0, 0.0]);
}

#[test]
fn a_view_escape_cannot_authorize_elision() {
    for observation in [
        "return a;",
        "throw a;",
        "return a.buffer;",
        "a[0] = 5; return a.length;",
        "return a[3];",
        "return a.length + a[-1];",
        "const b = a; b.x = 4; return a.byteOffset;",
    ] {
        let bodies = project(&format!("function f() {{ const a = new Uint32Array(3); {observation} }} f();"));
        assert!(bodies.iter().flatten().flat_map(|body| body.before.iter().flatten()).any(
            |row| matches!(row.effect, Some(Effect::FreshView(_)))
        ), "{observation}");
    }
}

#[test]
fn an_alias_only_carrying_a_view_to_a_getter_needs_no_storage() {
    let bodies = project("function f(){ const a = new Int16Array(9); const b = a; return b.byteLength; } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
    assert!(effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(18.0))));
    assert!(!effects().any(|e| matches!(e, Effect::FreshView(_))));
}

#[test]
fn window_elision_is_atomic_per_backing() {
    for (observation, allocations) in [
        ("return b.length;", 0),
        ("return b;", 2),
        ("throw b.buffer;", 2),
        ("a[0] = 7; return b.length;", 2),
        ("b[0] = 7; return a.length;", 2),
    ] {
        let bodies = project(&format!("function f() {{
            const a = new Uint8Array(16);
            const buffer = a.buffer;
            const b = new Int32Array(buffer, 4, 2);
            {observation}
        }} f();"));
        let rows = bodies.iter().flatten().flat_map(|body| body.before.iter().flatten());
        assert_eq!(rows.filter(|row| matches!(row.effect, Some(Effect::FreshView(_)))).count(), allocations, "{observation}");
    }
}

#[test]
fn copy_demand_flows_only_toward_inputs() {
    for (observation, allocations) in [
        ("return c.byteLength;", 0),
        ("return a;", 1),
        ("return b;", 2),
        ("return c;", 3),
        ("c[0] = 2; return a.length;", 3),
        ("b[0] = 2; return c.length;", 2),
    ] {
        let bodies = project(&format!("function f() {{
            const a = new Uint8Array(16);
            const b = new Float32Array(a);
            const c = new Int16Array(b);
            {observation}
        }} f();"));
        let rows = bodies.iter().flatten().flat_map(|body| body.before.iter().flatten());
        let remaining = rows.filter(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(remaining.count(), allocations, "{observation}");
    }
}

#[test]
fn dense_source_storage_follows_the_typed_consumer() {
    for (observation, materialized) in [
        ("return b.length;", false),
        ("return b;", true),
        ("return b[0];", false),
    ] {
        let bodies = project(&format!("function f() {{
            const a = [1, 2, 3, 4];
            const b = new Float32Array(a);
            {observation}
        }} f();"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
        assert_eq!(effects().any(|e| matches!(e, Effect::FreshView(_))), materialized);
        if !materialized {
            assert!(effects().filter(|e| matches!(e, Effect::Virtual)).count() >= 2);
        }
    }
}

#[test]
fn later_prototype_write_retires_a_literal_consumers_proof() {
    let bodies = project("function size() { return new Float32Array([1, 2]).length; }
        function change() { Array.prototype[Symbol.iterator] = function () {}; }
        size(); change(); size();");
    let readers = bodies.iter().flatten().filter(|body| body.source == 1);
    assert!(readers.clone().next().is_some());
    for body in readers {
        assert_eq!(body.returned.value.word.as_constant(), None);
    }
}

#[test]
fn fixed_reads_observe_the_staged_conversion() {
    for (expression, expected) in [
        ("new Int8Array([255])[0]", -1.0),
        ("new Float32Array([16777217])[0]", 16777216.0),
        ("new Uint8ClampedArray([2.5])[0]", 2.0),
        ("new Uint32Array([4294967295])[0]", 4294967295.0),
        ("new Int32Array(16)[15]", 0.0),
        ("new Uint16Array(new Uint8Array([1,2,3,4]).buffer,2)[0]",
            f64::from(u16::from_ne_bytes([3,4]))),
    ] {
        let bodies = project(&format!("function f() {{ return {expression}; }} f();"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
        assert!(effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(expected))), "{expression}");
        assert!(!effects().any(|e| matches!(e, Effect::FreshView(_))), "{expression}");
    }
}

#[test]
fn writes_through_a_sibling_prevent_constant_reads() {
    let bodies = project("function f() {
        const a = new Uint32Array([42]);
        const b = new Uint8Array(a.buffer);
        b[0] = 1;
        return a[0];
    } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
    assert_eq!(effects().filter(|e| matches!(e, Effect::FreshView(_))).count(), 2);
    assert!(!effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(42.0))));
}
