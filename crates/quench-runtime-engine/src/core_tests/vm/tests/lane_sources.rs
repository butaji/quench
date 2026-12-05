//! VM regressions: lane source and expected-output fixtures shared by the lane tests.

#[cfg(not(quench_profiled))]
pub(super) const LANE_TAGGED_INT32_BITWISE_OPS_FALL_BACK_EXACTLY_SOURCE: &str = r#"
          function bitAnd(left, right) {
            let result = 0;
            for (let pass = 0; pass < 2; pass++) result = left & right;
            return result;
          }
          function bitOr(left, right) {
            let result = 0;
            for (let pass = 0; pass < 2; pass++) result = left | right;
            return result;
          }
          function bitXor(left, right) {
            let result = 0;
            for (let pass = 0; pass < 2; pass++) result = left ^ right;
            return result;
          }
          function shiftLeft(left, right) {
            let result = 0;
            for (let pass = 0; pass < 2; pass++) result = left << right;
            return result;
          }
          function shiftRight(left, right) {
            let result = 0;
            for (let pass = 0; pass < 2; pass++) result = left >> right;
            return result;
          }
          function shiftRightUnsigned(left, right) {
            let result = 0;
            for (let pass = 0; pass < 2; pass++) result = left >>> right;
            return result;
          }
          var result = 0;
          for (let index = 0; index < 20000; index++) {
            result += bitAnd(index, 127) + bitOr(index, 32) + bitXor(index, 7);
            result += shiftLeft(index, 2) + shiftRight(-index, 1);
            result += shiftRightUnsigned(-1, index & 31);
          }
          if (bitAnd(6, 3) !== 2 || bitOr(6, 3) !== 7 || bitXor(6, 3) !== 5) {
            throw Error('tagged bitwise operation');
          }
          if (shiftLeft(-2, 2) !== -8 || shiftRight(-8, 2) !== -2) {
            throw Error('signed shift operation');
          }
          if (shiftRightUnsigned(-1, 0) !== 4294967295) {
            throw Error('unsigned shift must box outside int32');
          }
          let conversions = 0;
          const coercible = { valueOf() { conversions++; return 13; } };
          if (bitXor(coercible, 10) !== 7 || conversions !== 2) {
            throw Error('object coercion fallback');
          }
          if (bitXor(2.5, 7) !== 5 || bitXor(4294967296, 7) !== 7) {
            throw Error('numeric conversion fallback');
          }
          if (bitXor('13', 10) !== 7 || bitXor(NaN, 7) !== 7) {
            throw Error('primitive conversion fallback');
          }
          let bigintThrew = false;
          try { bitXor(13n, 1); } catch (error) { bigintThrew = error instanceof TypeError; }
          if (!bigintThrew) throw Error('mixed bigint fallback');
        "#;

#[cfg(not(quench_profiled))]
pub(super) const LANE_DYNAMIC_PROPERTIES_RUN_WITH_SHARED_VM_SEMANTICS_SOURCE: &str = r#"
      function read(target, key) {
        try { return target[key]; } catch (error) { return error; }
      }
      function write(target, key, value) {
        try { target[key] = value; return target[key]; } catch (error) { return error; }
      }
      function writeFixed(target, value) {
        try { target.fallback = value; return target.fallback; } catch (error) { return error; }
      }
      function strictWriteGetter(target) {
        'use strict';
        try { target.value = 99; return false; }
        catch (error) { return error instanceof TypeError; }
      }
      function readFixed(target) {
        try { return target.fallback; } catch (error) { return error; }
      }
      function readFixedGetter(target) {
        try { return target.value; } catch (error) { return error; }
      }
      let getterCalls = 0;
      const marker = {};
      const target = {
        get value() { getterCalls++; return getterCalls; },
        get throwing() { throw marker; },
        fallback: 0
      };
      for (let index = 1; index <= 48; index++) {
        if (read(target, 'value') !== index * 2 - 1) throw Error('getter result');
        if (write(target, 'fallback', index) !== index) throw Error('dynamic write result');
        if (readFixed(target) !== index) throw Error('cached field result');
        if (writeFixed(target, index + 100) !== index + 100) throw Error('cached own store result');
        if (readFixedGetter(target) !== index * 2) throw Error('cached getter result');
        if (!strictWriteGetter(target)) throw Error('strict getter-only store fallback');
      }
      if (getterCalls !== 96 || target.fallback !== 148) throw Error('dynamic property effects');
      if (read(target, 'throwing') !== marker) throw Error('caught getter throw');
    "#;

#[cfg(not(quench_profiled))]
pub(super) const LANE_STATIC_GLOBAL_NAME_LOADS_KEEP_EXACT_FALLBACKS_SOURCE: &str = r#"
          globalThis.cachedData = 41;
          globalThis.nameGetterCalls = 0;
          Object.defineProperty(globalThis, 'accessorData', {
            configurable: true,
            get() { nameGetterCalls++; return 73; }
          });
          function strictTarget() { 'use strict'; return this === undefined; }
          globalThis.dynamicStrictTarget = strictTarget;

          function readCachedData() { return cachedData; }
          function callStrictTarget() { return dynamicStrictTarget(); }
          function readLexicalShadow() { return lexicalShadow; }
          function readTdz() { return tdzName; }
          function readAccessor() { return accessorData; }
          function readMissing() {
            try { return missingName; }
            catch (error) { return error instanceof ReferenceError; }
          }
          function typeofMissing() { return typeof missingName; }

          let lexicalShadow = 59;
          let sawTdz = true;
          for (let index = 0; index < 48; index++) {
            if (readCachedData() !== 41) throw Error('cached global data');
            if (!callStrictTarget()) throw Error('strict global call receiver');
            if (readLexicalShadow() !== 59) throw Error('global lexical shadow');
            try { readTdz(); sawTdz = false; }
            catch (error) { if (!(error instanceof ReferenceError)) throw error; }
            if (readAccessor() !== 73) throw Error('global accessor');
            if (!readMissing()) throw Error('missing global must throw');
            if (typeofMissing() !== 'undefined') throw Error('typeof missing global');
          }
          let tdzName = 61;
          if (!sawTdz) throw Error('global lexical TDZ');
          if (nameGetterCalls !== 48) throw Error('accessor count');
          globalThis.nameLoadResult = [
            readCachedData(), callStrictTarget(), readLexicalShadow(),
            readAccessor(), readMissing(), typeofMissing(), nameGetterCalls
          ];
        "#;

#[cfg(not(quench_profiled))]
pub(super) const LANE_NUMBER_ARITHMETIC_FALLS_BACK_EXACTLY_SOURCE: &str = r#"
      function combine(left, right) {
        try { const result = left + right; return result; }
        catch (error) { return error instanceof TypeError; }
      }
      function subtract(left, right) {
        try { const result = left - right; return result; }
        catch (error) { return error instanceof TypeError; }
      }
      function negate(value) {
        try { return -value; }
        catch (error) { return error instanceof TypeError; }
      }
      function positive(value) {
        try { return +value; }
        catch (error) { return error instanceof TypeError; }
      }
      function multiply(left, right) {
        try { const result = left * right; return result; }
        catch (error) { return error instanceof TypeError; }
      }
      for (let index = 0; index < 48; index++) {
        if (combine(index, 0.5) !== index + 0.5) throw Error('number result');
        if (negate(index) !== -index) throw Error('unary minus');
        if (positive(index) !== index) throw Error('unary plus');
        if (multiply(index, 2) !== index * 2) throw Error('integer multiply');
        if (subtract(index, 2) !== index - 2) throw Error('integer subtract');
      }
      if (combine(-2, -3) !== -5) throw Error('negative integer add');
      if (!Object.is(combine(-0, -0), -0)) throw Error('negative zero');
      if (combine(2147483647, 1) !== 2147483648) throw Error('integer boundary');
      if (!Object.is(multiply(0, -1), -0)) throw Error('integer multiply negative zero');
      if (multiply(50000, 50000) !== 2500000000) throw Error('integer multiply overflow');
      // Explicit Number expectations ensure overflow uses the original operands,
      // not a wrapped int32 payload. Exercise both signs and both zero factors.
      for (const row of [
        [2147483647, 2147483647, 4294967294, 0, 4611686014132420609],
        [-2147483648, -2147483648, -4294967296, 0, 4611686018427387904],
        [-2147483648, 1, -2147483647, -2147483649, -2147483648],
        [2147483647, -1, 2147483646, 2147483648, -2147483647],
        [-2147483648, -1, -2147483649, -2147483647, 2147483648],
        [0, -2147483648, -2147483648, 2147483648, -0],
        [-2147483648, 0, -2147483648, -2147483648, -0],
        [0, 0, 0, 0, 0],
        [46340, 46340, 92680, 0, 2147395600],
        [46341, 46341, 92682, 0, 2147488281],
      ]) {
        if (!Object.is(combine(row[0], row[1]), row[2])) throw Error('checked add');
        if (!Object.is(subtract(row[0], row[1]), row[3])) throw Error('checked subtract');
        if (!Object.is(multiply(row[0], row[1]), row[4])) throw Error('checked multiply');
      }
      let conversions = '';
      const leftObject = {valueOf() { conversions += 'L'; return -2147483648; }};
      const rightObject = {valueOf() { conversions += 'R'; return -1; }};
      if (multiply(leftObject, rightObject) !== 2147483648 || conversions !== 'LR') {
        throw Error('multiply fallback effects');
      }
      conversions = '';
      if (subtract(leftObject, rightObject) !== -2147483647 || conversions !== 'LR') {
        throw Error('subtract fallback effects');
      }
      if (combine('left', 'right') !== 'leftright') throw Error('string fallback');
      if (combine(Symbol('value'), 1) !== true) throw Error('throw fallback');
      if (!Number.isNaN(combine(NaN, 1))) throw Error('NaN result');
      if (!Object.is(negate(0), -0) || !Object.is(negate(-0), 0)) {
        throw Error('unary zero signs');
      }
      if (negate(Symbol('value')) !== true || positive(Symbol('value')) !== true) {
        throw Error('unary throw fallback');
      }
    "#;

#[cfg(not(quench_profiled))]
pub(super) const LANE_DENSE_ARRAY_ELEMENT_READS_FALL_BACK_EXACTLY_SOURCE: &str = r#"
      function readIndex(array, key) { return array[key]; }
      const first = [10, 20];
      const second = [30, 40];
      for (let index = 0; index < 48; index++) {
        const array = index % 2 === 0 ? first : second;
        if (readIndex(array, 0) !== (index % 2 === 0 ? 10 : 30)) throw Error('alternating receiver');
      }

      const copy = first.slice();
      copy[0] = 11;
      if (readIndex(copy, 0) !== 11 || readIndex(first, 0) !== 10) throw Error('copy-on-write backing');
      first[1] = 21;
      if (readIndex(first, 1) !== 21) throw Error('live backing value');

      let getterCalls = 0;
      const inherited = [1, 2];
      delete inherited[1];
      Object.setPrototypeOf(inherited, { get 1() { getterCalls++; return 50; } });
      if (readIndex(inherited, 1) !== 50 || getterCalls !== 1) throw Error('hole prototype getter');

      let proxyCalls = 0;
      const proxy = new Proxy([60], { get(target, key, receiver) {
        if (key === '0') proxyCalls++;
        return Reflect.get(target, key, receiver);
      } });
      if (readIndex(proxy, 0) !== 60 || proxyCalls !== 1) throw Error('proxy fallback');

      let coercions = 0;
      const key = { toString() { coercions++; return '0'; } };
      if (readIndex(second, key) !== 30 || coercions !== 1) throw Error('key coercion fallback');

      let accessorCalls = 0;
      const accessor = [];
      Object.defineProperty(accessor, 0, { get() { accessorCalls++; return 70; } });
      if (readIndex(accessor, 0) !== 70 || accessorCalls !== 1) throw Error('accessor fallback');
    "#;

#[cfg(not(quench_profiled))]
pub(super) const LANE_OWN_FIELD_READS_FALL_BACK_EXACTLY_SOURCE: &str = r#"
      // The read feeds a test, so it is a plain GetField rather than a returning one.
      function readField(object) { const value = object.value; if (value === null) return null; return value; }
      // Three own properties keep the values in the property arena.
      const first = { value: 10, other: 1, more: 2 };
      const second = { other: 3, more: 4, value: 20 };
      for (let index = 0; index < 64; index++) {
        const object = index % 2 === 0 ? first : second;
        if (readField(object) !== (index % 2 === 0 ? 10 : 20)) throw Error('alternating shapes');
      }
      first.value = 11;
      if (readField(first) !== 11) throw Error('live value');

      const small = { value: 30 };
      if (readField(small) !== 30) throw Error('inline storage');
      const reference = { marker: 1 };
      for (const value of [-7, 0, 17, true, false, null, undefined, reference, 'text']) {
        const inline = { value };
        if (readField(inline) !== value) throw Error('inline value');
      }
      small.value = 1.5;
      if (readField(small) !== 1.5) throw Error('inline to wide storage');

      const inherited = Object.create({ value: 40 });
      if (readField(inherited) !== 40) throw Error('prototype holder fallback');

      const prototype = { value: 70, a: 1, b: 2 };
      const child = Object.assign(Object.create(prototype), { a: 3, b: 4, c: 5 });
      for (let index = 0; index < 64; index++) {
        if (readField(child) !== 70) throw Error('prototype cache');
      }
      prototype.value = 71;
      if (readField(child) !== 71) throw Error('prototype live value');
      child.value = 72;
      if (readField(child) !== 72) throw Error('own shadow');
      delete child.value;
      if (readField(child) !== 71) throw Error('remove shadow');
      Object.defineProperty(prototype, 'value', { get() { return 73; }, configurable: true });
      if (readField(child) !== 73) throw Error('prototype accessor');
      Object.setPrototypeOf(child, { value: 74 });
      if (readField(child) !== 74) throw Error('prototype replacement');

      let getterCalls = 0;
      const accessor = { other: 1, more: 2, get value() { getterCalls++; return 50; } };
      if (readField(accessor) !== 50 || getterCalls !== 1) throw Error('accessor fallback');

      let proxyCalls = 0;
      const proxy = new Proxy(first, { get(target, key, receiver) {
        if (key === 'value') proxyCalls++;
        return Reflect.get(target, key, receiver);
      } });
      if (readField(proxy) !== 11 || proxyCalls !== 1) throw Error('proxy fallback');

      const dictionary = { value: 60, other: 1, more: 2, extra: 3 };
      delete dictionary.extra;
      delete dictionary.other;
      if (readField(dictionary) !== 60) throw Error('dictionary fallback');

      if (readField('text') !== undefined) throw Error('primitive fallback');
      if (readField(first) !== 11) throw Error('cached shape after misses');
    "#;

#[cfg(not(quench_profiled))]
pub(super) const LANE_OWN_FIELD_STORES_FALL_BACK_EXACTLY_SOURCE: &str = r#"
      function writeField(object, value) { object.value = value; }
      // Three own properties keep the values in the property arena.
      const first = { value: 0, other: 1, more: 2 };
      const second = { other: 3, more: 4, value: 0 };
      for (let index = 0; index < 64; index++) {
        writeField(index % 2 === 0 ? first : second, index);
      }
      if (first.value !== 62 || second.value !== 63) throw Error('alternating shapes');

      const target = { other: 5 };
      writeField(first, target);
      if (first.value !== target) throw Error('heap value fallback');

      let setterValue;
      const accessor = { other: 1, more: 2, set value(value) { setterValue = value; } };
      writeField(accessor, 7);
      if (setterValue !== 7) throw Error('setter fallback');

      const frozen = Object.freeze({ value: 8, other: 1, more: 2 });
      writeField(frozen, 9);
      if (frozen.value !== 8) throw Error('frozen fallback');

      const seen = [];
      const proxy = new Proxy({ value: 0, other: 1, more: 2 }, { set(target, key, value) {
        seen.push(key);
        target[key] = value;
        return true;
      } });
      writeField(proxy, 10);
      if (seen.join() !== 'value') throw Error('proxy fallback');

      // A method cache naming the property makes its stores take the VM path, which
      // invalidates the cached method.
      const methods = { other: 1, more: 2, value() { return 1; } };
      for (let index = 0; index < 8; index++) if (methods.value() !== 1) throw Error('method');
      writeField(methods, function () { return 2; });
      if (methods.value() !== 2) throw Error('method cache invalidation');
      writeField(first, 11);
      if (first.value !== 11) throw Error('cached shape after misses');
    "#;

pub(super) const LANE_METHOD_SITES_SOURCE: &str = r#"(function () {
  const MASK = 65535;
  function Cell(id) { this.id = id; this.sum = 0; this.peer = null; }
  Cell.prototype.add = function (a, b) { this.sum = (this.sum + a * 3 + b) & MASK; return this.sum; };
  Cell.prototype.pair = function (a, b) { return (this.add(b, a) + this.add(a, b)) & MASK; };
  Cell.prototype.far = function (p, q, r) { return (p - q + r * 2) & MASK; };
  Cell.prototype.drive = function drive(n, other) {
    let total = 0;
    for (let i = 0; i < n; i++) {
      const x = i & 255, y = (i * 7) & 127, z = (i * 3) & 63;
      total = (total + this.pair(x, y) + this.add(z, x) + this.add(y, z)) & MASK;
      total = (total + other.add(x, y) + other.far(z, y, x) + this.far(x, x, z)) & MASK;
    }
    return total;
  };
  let sum = 0;
  const cell = new Cell(1), other = new Cell(2);
  for (let round = 0; round < 400; round++) {
    sum = (sum + cell.drive(48, other) + cell.add(round, sum & 7)) & MASK;
  }
  globalThis.answer = sum + cell.sum + other.sum;
})();"#;

/// The staged builtin rows (`staged::builtins`, `staged::strings`) run in hot functions of
/// the interpreter's lane and its native body alike: `charCodeAt`, `charAt`, `length`,
/// `push`, `pop` and `Number.isInteger`, and the cases a row leaves for the native: ropes,
/// slices, wide strings, odd indexes, frozen and sealed arrays, holes, shared backings,
/// an index on a prototype, array-likes, and a replaced method. Expected value is Node's.
pub(super) const LANE_BUILTIN_ROWS_SOURCE: &str = r#"
      var out = [];
      function code(s, i) { return s.charCodeAt(i); }
      function chr(s, i) { return s.charAt(i); }
      function len(s) { return s.length; }
      function push(a, v) { return a.push(v); }
      function pop(a) { return a.pop(); }
      function integer(x) { return Number.isInteger(x); }
      function show(v) { return Object.is(v, -0) ? "-0" : String(v); }
      var narrow = "hello world, this string is long enough to leave the inline form";
      var wide = "h€llo\ud800";
      var rope = "ab"; for (var k = 0; k < 40; k++) rope = rope + "cd" + k;
      var sum = 0, i;
      for (i = 0; i < 400; i++) {
        sum += code(narrow, i % 70) | 0;
        sum += code(wide, i % 8) | 0;
        sum += chr(narrow, i % 70).length + len(narrow) + len(wide);
        sum += integer(i) + integer(i + 0.5) + integer(i / 2);
      }
      out.push(sum);
      var indexes = [0, 1, 5, -1, 1000, 1.5, NaN, "2", undefined, null, true, 2147483647, -2147483648, 4294967296, -0];
      for (i = 0; i < indexes.length; i++) {
        out.push(show(code(narrow, indexes[i])), show(code(wide, indexes[i])), JSON.stringify(chr(narrow, indexes[i])), JSON.stringify(chr(wide, indexes[i])), show(code(rope, indexes[i])), chr(rope, indexes[i]));
      }
      out.push(len(rope), len("") , len(wide), len(rope.slice(3, 50)), code(rope.slice(3, 50), 4), chr(rope.slice(3, 50), 2));
      out.push(len({ length: 5 }), len([1, 2, 3]), len(function (a, b) {}));
      var a = [1, 2];
      for (i = 0; i < 300; i++) { push(a, i); if (i % 3) pop(a); }
      out.push(a.length, a[a.length - 1], pop([]), pop([,]), pop([1, , ]), show(pop([0.5, -0])));
      var frozen = Object.freeze([1, 2, 3]);
      try { push(frozen, 4); } catch (e) { out.push(e.constructor.name); }
      try { pop(frozen); } catch (e) { out.push(e.constructor.name); }
      var sealed = Object.seal([1, 2]);
      try { push(sealed, 4); } catch (e) { out.push(e.constructor.name); }
      try { pop(sealed); } catch (e) { out.push(e.constructor.name); }
      var held = [1, , 3]; out.push(push(held, 4), held.length, 1 in held);
      var objects = []; for (i = 0; i < 5; i++) out.push(push(objects, { i: i }), push(objects, "s" + i), push(objects, i + 0.5));
      out.push(objects.length, pop(objects).toString(), typeof pop(objects));
      var shared = [1, 2, 3]; var copy = shared.slice(); push(copy, 9); out.push(shared.length, copy.length, pop(copy), pop(copy), shared.join());
      Array.prototype[4] = "proto"; var inherit = [1, 2, 3, 4]; out.push(push(inherit, 5), inherit[4], inherit.length); delete Array.prototype[4];
      var count = 0, stored = 2; var observed = { get length() { count++; return stored; }, set length(v) { stored = v; }, 0: 1, 1: 2, push: Array.prototype.push, pop: Array.prototype.pop };
      out.push(push(observed, 7), pop(observed), count, stored);
      var values = [0, -0, 1, 1.5, NaN, Infinity, -Infinity, 2147483647, 2147483648, 9007199254740992, 1e300, "1", null, undefined, true, {}, 5n];
      for (i = 0; i < values.length; i++) out.push(integer(values[i]));
      try { code(null, 0); } catch (e) { out.push(e.constructor.name); }
      try { code({ charCodeAt: String.prototype.charCodeAt }, 0); out.push("object receiver"); } catch (e) { out.push(e.constructor.name); }
      var savedCode = String.prototype.charCodeAt;
      String.prototype.charCodeAt = function (i) { return "mine" + i; };
      out.push(code("abc", 1));
      String.prototype.charCodeAt = savedCode;
      out.push(code("abc", 1));
      var savedPush = Array.prototype.push;
      Array.prototype.push = function (v) { return "mine" + v; };
      out.push(push([], 1));
      Array.prototype.push = savedPush;
      out.push(push([], 1));
      print(out.join("|"));
    "#;

/// Node's output for `LANE_BUILTIN_ROWS_SOURCE`.
pub(super) const LANE_BUILTIN_ROWS_EXPECTED: &str = r#"3268350|104|104|"h"|"h"|97|a|101|8364|"e"|"€"|98|b|32|55296|" "|"\ud800"|99|c|NaN|NaN|""|""|NaN||NaN|NaN|""|""|NaN||101|8364|"e"|"€"|98|b|104|104|"h"|"h"|97|a|108|108|"l"|"l"|99|c|104|104|"h"|"h"|97|a|104|104|"h"|"h"|97|a|101|8364|"e"|"€"|98|b|NaN|NaN|""|""|NaN||NaN|NaN|""|""|NaN||NaN|NaN|""|""|NaN||104|104|"h"|"h"|97|a|152|0|6|47|49|c|5|3|2|102|297||||-0|TypeError|TypeError|TypeError|TypeError|4|4|false|1|2|3|4|5|6|7|8|9|10|11|12|13|14|15|15|4.5|string|3|4|9|3|1,2,3|5|5|5|3|7|2|2|true|true|true|false|false|false|false|true|true|true|true|false|false|false|false|false|false|TypeError|object receiver|mine1|98|1"#;
