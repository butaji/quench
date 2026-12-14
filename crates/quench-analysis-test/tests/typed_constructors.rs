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
fn observing_the_backing_revokes_only_that_views_dimensions() {
    let source = "function f() {
        const a = new Uint32Array(7);
        const b = new Uint32Array(9);
        const size = a.byteLength;
        const backing = a.buffer;
        return size;
    }";
    let result = common::solved(source, "f").returned;
    assert_eq!(result.value.word.as_constant(), None);
    let other = source.replace("a.buffer", "b.buffer");
    common::returns(&other, "f", 28);
}
