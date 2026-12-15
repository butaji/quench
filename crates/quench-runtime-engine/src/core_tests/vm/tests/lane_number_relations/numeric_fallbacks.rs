//! Lane number relation tests: numeric fallbacks.

use super::*;

#[test]
fn numeric_binary_fast_paths_preserve_number_edges_and_generic_coercion() {
    let source = r#"
        function assert(condition) {
            if (!condition) throw new Error('numeric fast-path mismatch');
        }
        assert(Object.is(0 * -1, -0));
        assert(Object.is(-2 % 2, -0));
        assert(Object.is(0 / -1, -0));
        assert(Object.is((-2147483648) % -1, -0));
        assert(6 / 3 === 2);
        assert(1 / 2 === 0.5);
        assert((2147483647 + 1) === 2147483648);
        assert((1 << 31) === -2147483648);
        assert((1 << 33) === 2);
        assert((-1 >>> 0) === 4294967295);
        assert(!((0 / 0) < 1));

        let order = '';
        const left = { valueOf() { order += 'l'; return 9; } };
        const right = { valueOf() { order += 'r'; return 4; } };
        assert(left - right === 5 && order === 'lr');

        let mixedBigIntThrows = false;
        try { 1n - 1; } catch (error) { mixedBigIntThrows = true; }
        assert(mixedBigIntThrows);
    "#;
    let program = Engine::specialize(source, "numeric-binary-fast-paths.js").unwrap();
    Vm::new(TestHost::default()).execute(&program).unwrap();
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_number_arithmetic_falls_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_NUMBER_ARITHMETIC_FALLS_BACK_EXACTLY_SOURCE,
        "js-jit-general-arithmetic.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_nullish_branches_preserve_html_dda_and_strictness() {
    assert_lane_matches_interpreter(
        r#"
      function loose(value) { if (value == null) return 1; return 0; }
      function notLoose(value) { if (value != null) return 1; return 0; }
      function strict(value) { if (value === null) return 1; return 0; }
      function notStrict(value) { if (value !== undefined) return 1; return 0; }
      for (let i = 0; i < 64; i++) {
        for (const value of [null, undefined, 0, false, '', {}, [], () => {}, $262.IsHTMLDDA]) {
          const isNullish = value === null || value === undefined || value === $262.IsHTMLDDA;
          if (loose(value) !== (isNullish ? 1 : 0)) throw Error('loose null');
          if (notLoose(value) !== (isNullish ? 0 : 1)) throw Error('loose inequality');
          if (strict(value) !== (value === null ? 1 : 0)) throw Error('strict null');
          if (notStrict(value) !== (value !== undefined ? 1 : 0)) throw Error('strict undefined');
        }
      }
    "#,
        "js-jit-nullish.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_number_relations_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function identity(value) { return value; }
      function less(left, right) { return identity(left < right); }
      function strictEqual(left, right) { return identity(left === right); }
      function notEqual(left, right) { return identity(left !== right); }
      function looseEqual(left, right) { return identity(left == right); }
      for (let index = 0; index < 48; index++) {
        if (less(index, index + 1) !== true) throw Error('numeric less-than');
        if (strictEqual(index, index) !== true) throw Error('numeric strict equality');
        if (notEqual(index, index + 1) !== true) throw Error('numeric strict inequality');
        if (looseEqual(index, index) !== true) throw Error('numeric loose equality');
      }
      if (less(0, -0) || !strictEqual(0, -0)) throw Error('signed zero relations');
      if (less(NaN, 1) || less(1, NaN) || strictEqual(NaN, NaN)) {
        throw Error('unordered numeric relations');
      }
      if (!notEqual(NaN, NaN)) throw Error('NaN inequality');
      if (!less(-Infinity, -1) || !less(1.5, Infinity)) throw Error('float relation');
      if (!less('10', '2')) throw Error('string comparison fallback');

      let coercions = 0;
      const boxed = { valueOf() { coercions++; return 4; } };
      if (!less(boxed, 5) || coercions !== 1) throw Error('relational coercion fallback');
      if (!looseEqual(boxed, 4) || coercions !== 2) throw Error('loose equality coercion fallback');
      let symbolThrew = false;
      try { less(Symbol('value'), 1); }
      catch (error) { symbolThrew = error instanceof TypeError; }
      if (!symbolThrew) throw Error('symbol relational fallback');
      if (strictEqual(Symbol('value'), Symbol('value'))) throw Error('symbol equality');
    "#,
        "js-jit-general-relations.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_dense_array_element_reads_fall_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_DENSE_ARRAY_ELEMENT_READS_FALL_BACK_EXACTLY_SOURCE,
        "js-jit-general-dense-array-index.js",
        &[],
    );
}

#[test]
fn lane_relations_of_tagged_operands_compare_ints_and_numbers_like_the_interpreter() {
    // Operands only their tags type compare as int32 where both are ints, else as Numbers:
    // NaN, -0, the int32 bounds and doubles take the Number path.
    let source = r#"(function () {
      var STATE = 2;
      function rank(o, b) { var a = o.v; if (a < b) return 1; if (a == STATE) return 2; if (a >= b) return 3; return 4; }
      var xs = [1, 2, 3, 2.5, -0, 0, NaN, 2147483647, -2147483648, 1e300, 2.0000001];
      var total = 0;
      for (var k = 0; k < 4000; k++) {
        var o = { v: xs[k % xs.length] };
        total = (total * 5 + rank(o, xs[(k * 7) % xs.length])) % 1000003;
      }
      globalThis.answer = total;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(61024.0));
}
