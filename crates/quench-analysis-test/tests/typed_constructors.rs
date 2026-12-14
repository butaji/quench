//! The concrete realm and the solver consume the same typed-array rows.
mod common;

#[test]
fn constructor_width_survives_an_alias() {
    for (kind, width) in [
        ("Uint8", 1),
        ("Uint8Clamped", 1),
        ("Int8", 1),
        ("Uint16", 2),
        ("Int16", 2),
        ("Float16", 2),
        ("Uint32", 4),
        ("Int32", 4),
        ("Float32", 4),
        ("BigInt64", 8),
        ("BigUint64", 8),
        ("Float64", 8),
    ] {
        let source =
            format!("function f() {{ const C = {kind}Array; return C.BYTES_PER_ELEMENT; }}");
        common::returns(&source, "f", width);
    }
}

#[test]
fn only_the_proven_constructor_and_property_supply_a_constant() {
    for source in [
        "function f(Float32Array) { return Float32Array.BYTES_PER_ELEMENT; }",
        "function f(x) { return (x ? Uint8Array : Float32Array).BYTES_PER_ELEMENT; }",
        "function f() { return Float32Array.prototype; }",
        "function f() { return Float32Array.from; }",
    ] {
        let result = common::solved(source, "f").returned;
        assert_eq!(result.value.word.as_constant(), None, "{source}");
    }
}

#[test]
fn exact_realm_reads_supply_the_immediate_to_emit() {
    use quench_runtime::staged::abstract_frame::Effect;
    for (expression, expected) in [
        ("Math.PI", std::f64::consts::PI),
        ("Float32Array.BYTES_PER_ELEMENT", 4.0),
        ("Uint8Array.BYTES_PER_ELEMENT", 1.0),
    ] {
        let source = format!("function f() {{ return {expression}; }}");
        let body = common::solved(&source, "f");
        assert!(
            body.before.iter().flatten().any(|row| {
                matches!(row.effect, Some(Effect::Constant(n)) if n.as_number() == Some(expected))
            }),
            "{expression}"
        );
    }
}

#[test]
fn releasing_the_backing_revokes_only_that_views_dimensions() {
    let source = "function f(opaque) {
        const a = new Uint32Array(7);
        const b = new Uint32Array(9);
        const size = a.byteLength;
        opaque(a.buffer);
        return size;
    }";
    let result = common::solved(source, "f").returned;
    assert_eq!(result.value.word.as_constant(), None);
    let other = source.replace("a.buffer", "b.buffer");
    common::returns(&other, "f", 28);
}

#[test]
fn windows_use_the_full_original_buffer() {
    for (expression, expected) in [
        ("a.length", 16),
        ("b.length", 2),
        ("b.byteOffset", 4),
        ("b.byteLength", 8),
        ("new Float64Array(b.buffer).length", 2),
        ("new Int16Array(b.buffer, 16).length", 0),
    ] {
        let source = format!("function f() {{
            const a = new Uint8Array(16);
            const b = new Uint32Array(a.buffer, 4.9, 2);
            return {expression};
        }}");
        common::returns(&source, "f", expected);
    }
}

#[test]
fn invalid_windows_never_fold() {
    for args in ["", ", 1", ", 4, 2", ", 8, 0", ", -4", ", 0, -1"] {
        let source = format!("function f() {{
            const a = new Uint8Array(7);
            return new Uint32Array(a.buffer{args}).length;
        }}");
        assert_eq!(common::solved(&source, "f").returned.value.word.as_constant(), None);
    }
}

#[test]
fn releasing_a_window_invalidates_siblings_and_root() {
    for field in ["a.length", "c.byteOffset", "c.length"] {
        let source = format!("function f(opaque) {{
            const a = new Uint8Array(16);
            const b = new Uint16Array(a.buffer, 4);
            const c = new Uint32Array(b.buffer, 8);
            const result = {field};
            opaque(b);
            return result;
        }}");
        assert_eq!(common::solved(&source, "f").returned.value.word.as_constant(), None);
    }
}

#[test]
fn copies_take_element_count_from_the_source_window() {
    for (expression, expected) in [
        ("b.length", 3),
        ("b.byteOffset", 0),
        ("b.byteLength", 24),
        ("new Uint8Array(b.buffer).length", 24),
    ] {
        let source = format!("function f() {{
            const a = new Uint16Array(new Uint8Array(32).buffer, 4, 3);
            const b = new Float64Array(a, -1, -1);
            return {expression};
        }}");
        common::returns(&source, "f", expected);
    }
}

#[test]
fn copies_require_matching_numeric_content_even_when_empty() {
    for expression in [
        "new Float32Array(new BigInt64Array(0))",
        "new BigUint64Array(new Uint8Array(4))",
    ] {
        let source = format!("function f() {{ return {expression}.length; }}");
        assert_eq!(common::solved(&source, "f").returned.value.word.as_constant(), None);
    }
    common::returns("function f() { return new BigUint64Array(new BigInt64Array(3)).length; }", "f", 3);
}

#[test]
fn dense_number_literals_supply_their_element_count() {
    for literal in ["[1,2,3,4]", "[1.5,-2,0,3]", "[x,x,x,x]"] {
        let source = format!("function f() {{ const x = 1; return new Float32Array({literal}).byteLength; }}");
        common::returns(&source, "f", 16);
    }
}

#[test]
fn observable_list_initialization_cannot_supply_dimensions() {
    for code in [
        "return new Float32Array([1,,3]).length;",
        "return new Float32Array([1,{},3]).length;",
        "return new BigInt64Array([1,2]).length;",
        "const a = [1,2,3]; a.length = 1; return new Int32Array(a).length;",
        "const a = [1,2,3]; a[0] = {}; return new Int32Array(a).length;",
        "Array.prototype[Symbol.iterator] = f; return new Int32Array([1,2,3]).length;",
        "Object.getPrototypeOf([][Symbol.iterator]()).next = f; return new Int32Array([1,2]).length;",
        "Object.defineProperty(Array.prototype, Symbol.iterator, {value: f}); return new Int32Array([1,2]).length;",
        "const a = [1,2,3]; a[Symbol.iterator] = f; return new Int32Array(a).length;",
    ] {
        let body = common::solved(&format!("function f() {{ {code} }}"), "f");
        assert_eq!(body.returned.value.word.as_constant(), None, "{code}");
    }
}

#[test]
fn only_proven_indices_get_numeric_homes() {
    use quench_runtime::staged::closed_numbers::NumberHeld;
    for (expression, home) in [
        ("new Uint8Array(1)[0]", Some(NumberHeld::Int32)),
        ("new Int32Array(3)[2]", Some(NumberHeld::Int32)),
        ("new Uint32Array(3)[2]", Some(NumberHeld::Float64)),
        ("new Float32Array(3)[2]", Some(NumberHeld::Float64)),
        ("new Uint8Array(1)[1]", None),
        ("new Int32Array(1)[x]", None),
        ("new BigInt64Array(1)[0]", None),
    ] {
        let source = format!("function f(x) {{ return {expression}; }}");
        assert_eq!(common::solved(&source, "f").returned.number_held(), home, "{expression}");
    }
}
