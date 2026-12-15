//! Residual storage and range proofs for typed views.
use super::*;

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
        "a[0] = 5; return a;",
        "a[3] = 5; return a.length;",
        "a[0] = {}; return a.length;",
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
        ("a[0] = 7; return b.length;", 0),
        ("a[0] = 7; return b;", 2),
        ("b[0] = 7; return a.length;", 0),
        ("b[2] = 7; return a.length;", 2),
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
        ("c[0] = 2; return a.length;", 0),
        ("c[0] = 2; return c;", 3),
        ("b[0] = 2; return c.length;", 0),
        ("b[0] = 2; return b;", 2),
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
fn writes_through_a_sibling_update_the_shared_bytes() {
    let bodies = project("function f() {
        const a = new Uint32Array([42]);
        const b = new Uint8Array(a.buffer);
        b[0] = 1;
        return a[0];
    } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
    let mut bytes = 42u32.to_ne_bytes();
    bytes[0] = 1;
    let expected = f64::from(u32::from_ne_bytes(bytes));
    assert!(!effects().any(|e| matches!(e, Effect::FreshView(_))));
    assert!(effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(expected))));
    assert!(!effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(42.0))));
}

#[test]
fn view_sites_preserve_correlated_dimensions_without_cross_products() {
    let bodies = project("function last(a, width, height) {
        return a[(height - 1) * width];
    }
    const x = new Int16Array(24), y = new Int16Array(24);
    last(x, 8, 3); last(y, 3, 8); last(x, 8, 3);");
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 3);
    assert_ne!(calls[0], calls[1]);
    assert_eq!(calls[0], calls[2]);
    for index in calls {
        assert!(body(&bodies, index).returned.ty.is_int32());
    }
}

#[test]
fn zero_storage_answers_only_fully_covered_intervals() {
    for (input, bound, folded) in [
        ("8", 4, true),
        ("8", 5, false),
        ("[1,2,3,4,5,6,7,8]", 4, false),
    ] {
        let bodies = project(&format!("function f() {{
            const a = new Uint16Array({input});
            let value = 0;
            for (let i = 0; i < {bound}; i++) value = a[i * 2];
            return value;
        }} f();"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
        assert_eq!(effects().any(|e| matches!(e, Effect::FreshView(_))), !folded, "{input} {bound}");
        assert_eq!(effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(0.0))), folded);
    }
}

#[test]
fn a_single_view_site_still_joins_distinct_bounds() {
    let bodies = project("function read(a, stride) { return a[stride * 2]; }
        const a = new Uint8Array(6); read(a, 2); read(a, 3);");
    let calls = targets(body(&bodies, 0));
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(body(&bodies, calls[0]).returned.number_held(), None);
}

#[test]
fn paired_steps_preserve_the_offset_only_on_every_back_edge() {
    for (size, start, test, step, folded) in [
        (64, "i*8", "j=0;j<8;j++", "p++", true),
        (64, "i*8+7", "j=7;j>=0;j--", "p--", true),
        (63, "i*8", "j=0;j<8;j++", "p++", false),
        (64, "i*8", "j=0;j<8;j++", "p++; p++", false),
        (64, "i*8", "j=0;j<8;j++", "if(j<5)p++; p++", false),
        (64, "i*8", "j=0;j<8;j++", "p++; p=70", false),
        (64, "i*8", "j=0;j<8;j++", "p--", false),
        (64, "i*8+0.5", "j=0;j<8;j++", "p++", false),
    ] {
        let bodies = project(&format!("function f() {{
            const a = new Uint16Array({size});
            let value = 0;
            for(let i=0; i<8; i++) {{
                let p={start};
                for(let {test}) {{ value=a[p]; {step}; }}
            }}
            return value;
        }} f();"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let retained = body.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(retained, !folded, "{size} {start} {test} {step}");
    }
}

#[test]
fn exit_uses_the_final_counter_and_includes_zero_iterations() {
    for (bound, read, folded) in [(8, "p-1", true), (8, "p", false), (0, "p-1", false)] {
        let bodies = project(&format!("function f() {{
            const a = new Uint16Array(64);
            let value = 0;
            for (let i=0; i<8; i++) {{
                let p=i*8;
                for (let j=0; j<{bound}; j++) p++;
                value=a[{read}];
            }}
            return value;
        }} f();"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let retained = body.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(retained, !folded, "{bound} {read}");
    }
}

#[test]
fn one_counter_bounds_each_exact_stride_independently() {
    for (size, start, step, read, folded) in [
        (32, "0", "p+=4", "p+3", true),
        (31, "0", "p+=4", "p+3", false),
        (32, "31", "p-=4", "p-3", true),
        (32, "30", "p-=4", "p-3", false),
        (32, "0", "p+=4; p++", "p", false),
        (32, "0", "p+=4.5", "p", false),
        (32, "0", "p+=4; p=40", "p", false),
        (32, "0", "p+=2147483647", "p", false),
    ] {
        let bodies = project(&format!("function f() {{
            const a=new Uint16Array({size});
            let p={start}, q=1, v=0;
            for(let j=0;j<8;j++) {{
                v=a[{read}]+a[q];
                {step}; q+=3;
            }}
            return v;
        }} f();"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let retained = body.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::FreshView(_))));
        assert_eq!(retained, !folded, "{size} {start} {step} {read}");
    }
}

#[test]
fn changing_a_stride_inside_the_loop_revokes_the_initial_constant() {
    let bodies = project("function f() {
        const a=new Uint16Array(32);
        let p=0, step=4, v=0;
        for(let j=0;j<8;j++) { v=a[p]; p+=step; step+=1; }
        return v;
    } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    assert!(body.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::FreshView(_)))));
}

#[test]
fn exit_of_one_stride_seeds_a_reverse_traversal() {
    let bodies = project("function f() {
        const a=new Uint16Array(32);
        let p=0, v=0;
        for(let j=0;j<8;j++) p+=4;
        p-=4;
        for(let j=7;j>=0;j--) {v=a[p]; p-=4;}
        return v;
    } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    assert!(!body.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::FreshView(_)))));
}

#[test]
fn overlapping_windows_observe_writes_in_order() {
    let bodies = project("function f() {
        const a = new Uint8Array([1,2,3,4]);
        const b = new Uint16Array(a.buffer, 2);
        const x = b[0];
        a[2] = 257;
        const y = b[0];
        b[0] = 65535;
        return x + y + a[3];
    } f();");
    let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
    let mut values = Vec::new();
    for effect in body.before.iter().flatten().filter_map(|row| row.effect) {
        match effect {
            Effect::FreshView(_) => panic!("fixed accesses kept a backing"),
            Effect::Constant(value) => values.push(value.as_number().unwrap()),
            _ => {}
        }
    }
    assert_eq!(values, [
        f64::from(u16::from_ne_bytes([3,4])), f64::from(u16::from_ne_bytes([1,4])), 255.0
    ]);
}

#[test]
fn modified_storage_cannot_use_initial_bytes_across_control_flow() {
    for action in [
        "a[0]=42; if(n) return a[0]; return 1;",
        "if(n) a[0]=42; return a[0];",
        "for(let i=0;i<3;i++) a[0]=i; return a[0];",
        "a[0]=42; const b=new Uint8Array(a); return b;",
    ] {
        let bodies = project(&format!("function f(n) {{
            const a = new Uint8Array(2); {action}
        }} f(0); f(1);"));
        let body = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
        assert!(effects().any(|e| matches!(e, Effect::FreshView(_))), "{action}");
        assert!(!effects().any(|e| matches!(e, Effect::Constant(n) if n.as_number() == Some(0.0))), "{action}");
    }
}
