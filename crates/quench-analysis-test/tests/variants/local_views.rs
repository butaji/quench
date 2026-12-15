//! Mutable local backing decisions in the projected program.
use super::*;

#[test]
fn loop_updates_keep_one_local_backing_across_views() {
    let bodies = project(
        "function f() {
        const a = new Uint32Array(16);
        const b = new Uint16Array(a.buffer, 8);
        for (let i=0; i<8; i++) b[i]=i;
        return a[2];
    } f();",
    );
    let body = bodies
        .iter()
        .flatten()
        .find(|body| body.source == 1)
        .unwrap();
    let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
    let mut storage = effects().filter_map(|e| match e {
        Effect::LocalBytes { backing, bytes } => Some((backing, bytes)),
        _ => None,
    });
    let (site, bytes) = storage.next().expect("activation backing");
    assert_eq!(bytes, 64);
    assert!(storage.next().is_none());
    let accesses: Vec<_> = effects()
        .filter_map(|e| match e {
            Effect::LocalElement(access) => {
                Some((access.backing(), access.offset(), access.write()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(accesses, [(site, 8, true), (site, 0, false)]);
}

#[test]
fn unsafe_access_or_escape_prevents_partial_local_storage() {
    for observe in [
        "return a;",
        "return a[8];",
        "return a.buffer;",
        "a[0]={};return a[1];",
    ] {
        let bodies = project(&format!(
            "function f() {{
            const a = new Uint16Array(8);
            for (let i=0; i<8; i++) a[i]=i;
            {observe}
        }} f();"
        ));
        let body = bodies
            .iter()
            .flatten()
            .find(|body| body.source == 1)
            .unwrap();
        let effects = || body.before.iter().flatten().filter_map(|row| row.effect);
        assert!(
            effects().any(|e| matches!(e, Effect::FreshView(_))),
            "{observe}"
        );
        assert!(
            !effects().any(|e| matches!(e, Effect::LocalBytes { .. } | Effect::LocalElement(_)))
        );
    }
}
