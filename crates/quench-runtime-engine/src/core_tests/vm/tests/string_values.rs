//! VM regressions: string values.

use super::*;

#[test]
fn string_method_reads_follow_the_prototype_values() {
    // A string primitive's method read keeps `String.prototype`'s answer as its record's hint
    // (`Vm::string_hint_hit`): a method replaced by assignment, restored, and redefined each
    // reads the method `String.prototype` holds then. Expected value is Node's (v26).
    let source = r#"
      function code(str, k) { return str.charCodeAt(k); }
      function tail(str) { return str.slice(1); }
      var s = 0, i, text = "hello world";
      for (i = 0; i < 500; i++) s += code(text, i % 11) + tail(i & 1 ? "ab" : "xyz").length;
      var original = String.prototype.charCodeAt;
      String.prototype.charCodeAt = function (k) { return 1000 + k; };
      for (i = 0; i < 300; i++) s += code(text, i % 11);
      String.prototype.charCodeAt = original;
      for (i = 0; i < 300; i++) s += code(i & 1 ? text : "QQ", i % 2);
      Object.defineProperty(String.prototype, "slice", { value: function () { return "zzzz"; }, writable: true, configurable: true });
      for (i = 0; i < 300; i++) s += tail("ab").length;
      print(String(s));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "string-read-hints.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["381490"]);
}

#[test]
fn string_indices_are_canonical_and_iterator_results_define_data_properties() {
    // Only canonical array-index names read a string's units; other names reach the
    // prototype. Iterator results define `value` and `done` without running setters.
    let source = "String.prototype[3] = 'p';\n\
         var s = 'abc', keys = ['01', '+1', '1', '1.0', '3', 2];\n\
         var units = keys.map(function (k) { return String(s[k]); }).join();\n\
         Object.defineProperty(Object.prototype, 'value', { set: function () { throw 1; }, configurable: true });\n\
         var it = (function* () { yield 1; })(), first = it.next(), last = it.next();\n\
         delete Object.prototype.value; delete String.prototype[3];\n\
         var result = [units, Object.keys(first).join(), first.value, first.done, last.done].join('|');";
    assert_eq!(
        global_text(source, "result"),
        "undefined,undefined,b,undefined,p,c|value,done|1|false|true"
    );
}

#[test]
fn dynamic_primitive_strings_are_canonicalized() {
    let mut vm = Vm::new(TestHost::default());
    let first = vm.intern_dynamic_value("same text".into());
    let second = vm.intern_dynamic_value("same text".into());
    assert_eq!(first, second);
}

#[test]
fn primitive_strings_keep_the_intrinsic_prototype_after_global_reassignment() {
    let program = Engine::specialize(
        r#"
            function readCode() { return "a".charCodeAt(0); }
            if (readCode() !== 97) throw new Error("initial String prototype");
            String.prototype.charCodeAt = function() { return 99; };
            if (readCode() !== 99) throw new Error("live prototype value");
            String = function ReplacedString() {};
            if (readCode() !== 99) throw new Error("intrinsic String prototype");
        "#,
        "primitive-string-intrinsic-prototype.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
}

#[test]
fn repeated_string_concatenations_preserve_values_across_collection() {
    let mut vm = Vm::new(TestHost::default());
    let left = vm.intern_dynamic_value("left".into());
    let right = vm.intern_dynamic_value("right".into());
    let first = vm.intern_dynamic_concat(left, right).unwrap();
    let second = vm.intern_dynamic_concat(left, right).unwrap();
    assert_eq!(vm.core.heap.string(first), vm.core.heap.string(second));
    assert_eq!(
        vm.core.heap.string(first).unwrap().host_string(),
        "leftright"
    );
    vm.core.heap.collect([left, right, first, second]);
    let third = vm.intern_dynamic_concat(left, right).unwrap();
    assert_eq!(vm.core.heap.string(first), vm.core.heap.string(third));
}

#[test]
fn dynamic_atoms_distinguish_lone_surrogate_units() {
    let mut vm = Vm::new(TestHost::default());
    let first = vm.intern_js_atom(&JsString::from_units(&[0xD800]));
    let second = vm.intern_js_atom(&JsString::from_units(&[0xD800]));
    let other = vm.intern_js_atom(&JsString::from_units(&[0xD801]));
    assert_eq!(first, second);
    assert_ne!(first, other);
    assert_eq!(vm.atom_value(first).units(), &[0xD800]);
}

#[test]
fn string_repeat_limits_preserve_lazy_utf16_length_and_fractional_counts() {
    let limit = super::super::wtf16::MAX_STRING_UNITS;
    let source = format!(
        r#"
      print('x'.repeat({limit}).length);
      print('x'.repeat(70000000).repeat(2).length);
      print('xy'.repeat(-0.5).length);
      print('日'.repeat(3).length);
      try {{ 'x'.repeat({limit} + 1); }}
      catch (error) {{ print(error.name + ':' + error.message); }}
    "#
    );
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(&source, "string-repeat-limit.js").unwrap();
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [
                limit.to_string(),
                "140000000".into(),
                "0".into(),
                "3".into(),
                "RangeError:Invalid string length".into()
            ]
        );
    }
}

#[test]
fn empty_string_repeat_keeps_coercion_order_without_allocating_a_copy() {
    let source = r#"
      let conversions = 0;
      const empty = '';
      const repeated = empty.repeat({
        valueOf() { conversions++; return Number.MAX_SAFE_INTEGER; }
      });
      print(repeated === '');
      print(conversions);
      print(new String('').repeat(Number.MAX_SAFE_INTEGER) === '');
      for (const invalid of [Infinity, -1]) {
        try { empty.repeat(invalid); print('missing error'); }
        catch (error) { print(error.name); }
      }
      try { empty.repeat(Symbol()); print('missing error'); }
      catch (error) { print(error.name); }
    "#;
    let program = Engine::specialize(source, "empty-repeat-fast-path.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["true", "1", "true", "RangeError", "RangeError", "TypeError"]
    );
}

#[test]
fn char_at_and_from_char_code_share_ascii_unit_strings() {
    // One-unit ASCII results come from a cache a collection empties (`ascii_unit_strings`);
    // every other unit, an index out of range and a coerced index take the native. The
    // output is Node's, through many collections.
    let source = r#"
var s = "aZé中😀~", out = [];
for (var i = -1; i < 9; i++) out.push(JSON.stringify(s.charAt(i)), s.charAt(i).length);
var junk = []; for (var k = 0; k < 200000; k++) junk.push({k: k, t: String.fromCharCode(65 + k % 26) + s.charAt(k % 3)});
out.push(junk[12345].t, String.fromCharCode(0).length, String.fromCharCode(127).length, String.fromCharCode(128).charCodeAt(0), "x".charAt(0) === "x", "abc".charAt(1.7), "abc".charAt("2"));
var r = ""; for (var j = 0; j < 300; j++) r += "0123456789abcdef".charAt(j & 15); out.push(r.length, r.slice(250));
print(out.join("|"));
    "#;
    let expected = [
        r#"""|0|"a"|1|"Z"|1|"é"|1|"中"|1|"\ud83d"|1|"\ude00"|1|"~"|1|""|0|""|0|Va|1|1|128|true|b|c|300|abcdef0123456789abcdef0123456789abcdef0123456789ab"#,
    ];
    let program = Engine::specialize(source, "ascii-unit-strings.js").unwrap();
    for mode in [None, Some(quench_runtime::ExecutionMode::Compiled)] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if let Some(mode) = mode {
            vm.set_execution_mode(mode);
        }
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode:?}");
    }
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_loads_rooted_string_and_bigint_constants() {
    assert_lane_matches_interpreter(
        r#"
          function literal(flag) {
            const value = flag
              ? 'shared constant'
              : 123456789012345678901234567890n;
            $262.gc();
            return value;
          }
          for (let index = 0; index < 48; index++) globalThis.result = literal(index % 2 === 0);
          if (literal(true) !== 'shared constant') throw Error('string constant');
          if (literal(false) !== 123456789012345678901234567890n) throw Error('bigint constant');
        "#,
        "js-jit-general-constants.js",
        &["result"],
    );
}

#[test]
fn lane_char_code_at_keeps_its_coercions_and_patched_methods() {
    // `charCodeAt` of a string at an integer index runs in the lane; other receivers and
    // indexes, out-of-range positions and a replaced method keep their semantics.
    let source = r#"
      const out = [];
      function scan(s) { let t = 0; for (let i = -1; i <= s.length; i++) { const c = s.charCodeAt(i); t += Number.isNaN(c) ? 1000 : c; } return t; }
      for (let k = 0; k < 3; k++) {
        out.push(scan("abc"), scan(""), scan("é\u{1F600}"), "abc".charCodeAt(), "abc".charCodeAt(1.7), "abc".charCodeAt("2"), "abc".charCodeAt(NaN));
        out.push(new String("xyz").charCodeAt(1), String.prototype.charCodeAt.call(12, 0), "a".charCodeAt(2 ** 31));
        try { String.prototype.charCodeAt.call(null, 0); } catch (e) { out.push(e.constructor.name); }
        const o = { valueOf() { out.push("vo"); return 1; } }; out.push("abc".charCodeAt(o));
      }
      const saved = String.prototype.charCodeAt;
      String.prototype.charCodeAt = function (i) { return "patched" + i; };
      out.push("abc".charCodeAt(1));
      String.prototype.charCodeAt = saved;
      out.push("abc".charCodeAt(1));
      print(out.join(","));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-char-code-at.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "2294,2000,114422,97,98,99,97,121,49,NaN,TypeError,vo,98,2294,2000,114422,97,98,99,97,121,49,NaN,TypeError,vo,98,2294,2000,114422,97,98,99,97,121,49,NaN,TypeError,vo,98,patched1,98"
        ]
    );
}

#[test]
fn ascii_string_building_keeps_text_across_the_inline_length() {
    // ASCII concatenation builds short results inline and longer ones in one buffer.
    let source = r#"
      const out = [];
      for (let n = 18; n <= 26; n++) {
        const a = "x".repeat(n - 4), s = `${a}${n}`;
        out.push(s.length, s.slice(-3), s === "x".repeat(n - 4) + String(n), (a + "é").length, `${a}é${n}`.charCodeAt(n - 4));
      }
      const parts = ["ab", "", "cd", "efghijklmnopqrstuvwxyz0123"]; let joined = "";
      for (const p of parts) joined = `${joined}${p}`;
      out.push(joined, joined.length, `${1}${2}${3}`, `${""}`, `${"a".repeat(22)}`.length, `${"a".repeat(23)}`.length);
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "string-building.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "16|x18|true|15|233|17|x19|true|16|233|18|x20|true|17|233|19|x21|true|18|233|20|x22|true|19|233|21|x23|true|20|233|22|x24|true|21|233|23|x25|true|22|233|24|x26|true|23|233|abcdefghijklmnopqrstuvwxyz0123|30|123||22|23"
        ]
    );
}

#[test]
fn quoted_keys_with_lone_surrogates_and_escapes_keep_their_semantics() {
    // A quoted key is a static name only when well-formed (`string::is_well_formed`): lone
    // surrogates, escapes, a quoted `__proto__` and quoted class method names as Node gives them.
    let source = r#"
const o = { "a": 1, "\uD800": 2, "b": 3, "__proto__": { p: 4 }, "x\ty": 5, "\uDC00z": 7 };
class C { "\uD800m"() { return 8; } "ok"() { return 9; } }
const c = new C();
print(JSON.stringify(Object.keys(o).map((k) => Array.from(k, (ch) => ch.charCodeAt(0)))) + "|" + o.p + "|" + o["\uD800"] + "|" + c["\uD800m"]() + "|" + c.ok() + "|" + Object.getOwnPropertyNames(C.prototype).map((k) => k.length).join());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "quoted-keys.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["[[97],[55296],[98],[120,9,121],[56320,122]]|4|2|8|9|11,2,2"]
    );
}

#[test]
fn appended_strings_keep_their_text_when_appends_extend_a_shared_buffer() {
    // Text built by `+=` past the copy bound grows in an append buffer (`AppendBuffer`):
    // strings taken along the way, two appends to one string, ASCII text meeting non-ASCII,
    // wide text, keys, long appends, regexps and comparisons read as in Node (v22.23).
    let source = "var log = [];\n\
         function hash(s) { var h = 0; for (var i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0; return h; }\n\
         // ASCII text past the copy bound grows by appends; earlier strings keep their text.\n\
         var out = \"\", kept = [];\n\
         for (var i = 0; i < 3000; i++) { out += \"<i>\" + i + \"</i>\"; if (i % 700 === 0) kept.push(out); }\n\
         log.push(out.length, hash(out), kept.map(function (k) { return k.length + \":\" + hash(k); }).join(\",\"));\n\
         // Two appends to one string: the second must not see the first.\n\
         var base = out, a = base + \"A\", b = base + \"BB\";\n\
         log.push(a.length, b.length, a.slice(-3), b.slice(-3), base.slice(-4), a === base + \"A\", b.endsWith(\"BB\"));\n\
         // An ASCII buffer meeting non-ASCII text, then ASCII again.\n\
         var w = out; w += \"Château\"; w += \" ok\"; var w2 = w + \"🍷\";\n\
         log.push(w.length, w.slice(-11), w2.length, w2.charCodeAt(w2.length - 1), hash(w2), w.indexOf(\"â\"));\n\
         // Wide text built by appends, with branches and keys.\n\
         var t = \"é\";\n\
         for (var j = 0; j < 4000; j++) t += j % 3 ? \"x\" + j : \"î\";\n\
         var t1 = t + \"1\", t2 = t + \"2\";\n\
         var o = {}; o[t1] = 1; o[t2] = 2;\n\
         log.push(t.length, hash(t), t1 < t2, o[t + \"1\"], o[t + \"2\"], t1.charAt(t1.length - 1), t2.lastIndexOf(\"î\"));\n\
         // Long appends, regexps, splitting, JSON and comparisons on built text.\n\
         var big = out; for (var k = 0; k < 5; k++) big += big.slice(0, 600);\n\
         log.push(big.length, hash(big), /<i>2999<\\/i>/.test(big), big.match(/<i>\\d+<\\/i>/g).length, big.split(\"</i>\").length);\n\
         log.push(JSON.stringify(w.slice(-7)), (out + \"z\") > out, (out + \"z\").localeCompare(out + \"y\"), String(out + \"\").length);\n\
         var result = log.join(\"|\");";
    let expected = "31890|1893119096|8:2009183303,6900:2055862346,14301:1906283492,22001:249205826,29701:1813277707|31891|31892|i>A|>BB|</i>|true|true|31900|>Château ok|31902|57207|-153158003|31892|13927|1601758801|true|1|2|1|13926|34890|982673343|true|3335|3336|\"teau ok\"|true|1|31890";
    for policy in quench_runtime::MemoryPolicy::ALL {
        assert_eq!(
            global_text_under(policy, source, "result"),
            expected,
            "{policy:?}"
        );
    }
}
