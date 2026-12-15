//! The host-step rows in compiled mode (`Operation::host_step`): a lane body decides a row's common case
//! by words and calls the VM's own operation for the rest, so every program prints what the
//! interpreter prints, including the slow cases: string and BigInt equality, a symbol or
//! object property key, and the iterator protocol over a generator.
use crate::fixture_tests::in_both_modes;

#[test]
fn equality_of_strings_bigints_and_conversions_matches_the_interpreter() {
    let output = in_both_modes(
        r#"
      function classify(a, b) {
        const strict = a === b, loose = a == b, differ = a !== b, apart = a != b;
        return (strict ? 1 : 0) | (loose ? 2 : 0) | (differ ? 4 : 0) | (apart ? 8 : 0);
      }
      const samples = [1, 2.5, "a", "ab", "a" + "b", null, undefined, true, 0, -0, "0", 10n, 10n, NaN,
        { valueOf() { return 1; } }, [1], "1"];
      let codes = "";
      for (let repeat = 0; repeat < 400; repeat++) {
        codes = "";
        for (const a of samples) for (const b of samples) codes += classify(a, b).toString(16);
      }
      print(codes);
      print(classify("ab", "a" + "b") + " " + classify(10n, 10n) + " " + classify(1, "1") + " " + classify(null, undefined));
    "#,
    );
    assert_eq!(
        output[1], "3 3 6 6",
        "equal strings, equal BigInts, converting and nullish pairs"
    );
}

#[test]
fn property_keys_of_symbols_numbers_and_objects_match_the_interpreter() {
    let output = in_both_modes(
        r#"
      const marker = Symbol("marker");
      const text = { toString() { return "own"; } };
      function bump(target, key) { target[key] += 1; return target[key]; }
      function keyed(key, value) { const made = { [key]: value }; return Reflect.ownKeys(made).length; }
      const target = { a: 1, 1.5: 1, 7: 1, own: 1, [marker]: 1 };
      let last = 0;
      for (let repeat = 0; repeat < 600; repeat++) {
        for (const key of ["a", 1.5, 7, text, marker]) last = bump(target, key) + keyed(key, repeat);
      }
      print(last);
      print([target.a, target[1.5], target[7], target.own, target[marker]].join());
    "#,
    );
    assert_eq!(output[1], "601,601,601,601,601");
}

#[test]
fn relations_bigint_operators_instanceof_and_in_match_the_interpreter() {
    let output = in_both_modes(
        r#"
      class Base {} class Derived extends Base {}
      function relate(a, b) {
        const lt = a < b, le = a <= b, gt = a > b, ge = a >= b;
        return (lt ? 1 : 0) | (le ? 2 : 0) | (gt ? 4 : 0) | (ge ? 8 : 0);
      }
      function big(a, b) { const sum = a + b, product = a * b, difference = a - b, power = a ** b; return `${sum},${product},${difference},${power}`; }
      function probe(value, key, constructor) { const has = key in value, is = value instanceof constructor; return (has ? 1 : 0) + (is ? 2 : 0); }
      const texts = ["a", "b", "ab", "", "10", "9"];
      let all = "";
      for (let repeat = 0; repeat < 400; repeat++) {
        all = "";
        for (const a of texts) for (const b of texts) all += relate(a, b).toString(16);
        all += big(7n, 3n) + probe(new Derived(), "x", Base) + probe({ x: 1 }, "x", Base) + probe([], "length", Array);
      }
      print(all);
    "#,
    );
    assert!(output[0].ends_with("10,21,4,343213"), "{}", output[0]);
}

/// The program's output in both modes, with the global-name call-outs the compiled run made and
/// the direct global stores its bodies were emitted with.
fn counted(source: &str) -> (Vec<String>, usize, usize) {
    use super::call_out::counts::{DIRECT_GLOBAL_STORES, GLOBAL_CALL_OUTS, take};
    take(&GLOBAL_CALL_OUTS);
    take(&DIRECT_GLOBAL_STORES);
    let output = in_both_modes(source);
    (output, take(&GLOBAL_CALL_OUTS), take(&DIRECT_GLOBAL_STORES))
}

#[test]
fn a_hot_global_counter_is_written_directly_and_not_by_call_outs() {
    crate::vm::tier_policy::force_admission();
    let (output, call_outs, direct) = counted(
        r#"
      globalThis.counter = 0;
      function bump(n) { for (var i = 0; i < n; i++) counter = counter + 1; return counter; }
      let last = 0;
      for (let repeat = 0; repeat < 400; repeat++) last = bump(250);
      print(last);
      print(typeof counter);
    "#,
    );
    assert_eq!(output, ["100000", "number"]);
    assert!(direct > 0, "the loop's store is emitted as a direct write");
    assert!(
        call_outs < 10_000,
        "{call_outs} global call-outs of 100000 stores"
    );
}
