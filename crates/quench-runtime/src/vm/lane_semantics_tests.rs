//! Lane semantics of own symbol proofs on accessor-bearing shapes, strict equality by kind, and
//! class field defines on receivers with extras.
use crate::test_host::printed;

#[test]
fn strict_equality_decides_symbols_and_distinct_heap_values_by_identity_or_contents() {
    // Symbols, objects and functions equal only themselves; strings and BigInts of equal
    // contents are equal, whichever form (jump, value, switch case) the comparison takes.
    let source = r#"
const s1 = Symbol('x'), s2 = Symbol('x'), r1 = Symbol.for('r'), r2 = Symbol.for('r');
const boxed = Object(s1), text1 = 'ab' + Math.floor(1.5), big = 10n ** 30n, big2 = 10n ** 30n;
const vals = [s1, s2, r1, r2, Symbol.iterator, boxed, Object(s1), big, big2, 5n, text1, 'ab1', {}, {}, () => 1, [], [], 1, NaN, null, undefined];
function jump(a, b) { if (a === b) return 1; return 0; }
function value(a, b) { return a !== b; }
function sw(a, b) { switch (a) { case b: return 1; default: return 0; } }
const out = [];
for (let round = 0; round < 3; round++) {
  out.length = 0;
  for (const a of vals) for (const b of vals) out.push(jump(a, b) + (value(a, b) ? 0 : 2) + sw(a, b) * 4);
}
print(out.map(String).join(''));
"#;
    let output = printed(source, "strict-equality-kinds.js");
    // Equal pairs: the diagonal (but NaN), the registered symbol, the BigInt and string pairs.
    let row = output[0].clone();
    let width = 21;
    let cell = |a: usize, b: usize| row.as_bytes()[a * width + b] - b'0';
    assert_eq!(cell(0, 0), 7);
    assert_eq!(cell(0, 1), 0);
    assert_eq!(cell(2, 3), 7);
    assert_eq!(cell(7, 8), 7);
    assert_eq!(cell(10, 11), 7);
    assert_eq!(cell(5, 6), 0);
    assert_eq!(cell(12, 13), 0);
    assert_eq!(cell(18, 18), 0);
    assert_eq!(cell(19, 19), 7);
}
