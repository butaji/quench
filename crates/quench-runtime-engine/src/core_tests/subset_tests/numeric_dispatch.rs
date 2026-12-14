//! Language subset tests: numeric dispatch.

use super::*;

#[test]
fn deterministic_hash_random_preserves_es5_bitwise_semantics() {
    let source = r#"
      var seed = 49734321;
      function random() {
        seed = ((seed + 0x7ed55d16) + (seed << 12)) & 0xffffffff;
        seed = ((seed ^ 0xc761c23c) ^ (seed >>> 19)) & 0xffffffff;
        seed = ((seed + 0x165667b1) + (seed << 5)) & 0xffffffff;
        seed = ((seed + 0xd3a2646c) ^ (seed << 9)) & 0xffffffff;
        seed = ((seed + 0xfd7046c5) + (seed << 3)) & 0xffffffff;
        seed = ((seed ^ 0xb55a4f09) ^ (seed >>> 16)) & 0xffffffff;
        return (seed & 0xfffffff) / 0x10000000;
      }
      print(random()); print(random()); print(random());
    "#;
    assert_eq!(
        output(source),
        [
            "0.9872818551957607",
            "0.34880331158638",
            "0.5631933622062206"
        ]
    );
}

#[test]
fn numeric_dispatch_class_is_data_derived_and_semantics_neutral() {
    let body = r#"
      function dense(a, b) {
        var x = a + b;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        return x;
      }
      print(dense(2, 3));
    "#;
    let edited = format!("var irrelevant = 1; {body}");
    for source in [body, edited.as_str()] {
        let program = Engine::specialize(source, "dispatch-class.js").unwrap();
        assert!(
            program
                .disassemble()
                .lines()
                .any(|line| line.contains(" dense ") && line.ends_with("dispatch=Numeric"))
        );
        assert_eq!(output(source), ["258280325"]);
    }
    assert_tdz_bindings_run_under_numeric_dispatch();
}

/// Generated functions exercise the Numeric execution view's binding checks, which guest
/// conformance inputs cannot require a compiler to select.
fn assert_tdz_bindings_run_under_numeric_dispatch() {
    let arithmetic = std::iter::repeat_n("z", 50).collect::<Vec<_>>().join("+");
    for (index, binding) in ["let a = (a &&= 0);", "a = 0; let a;"]
        .into_iter()
        .enumerate()
    {
        let source = format!(
            "function tdz() {{ var z=1; var n={arithmetic}; {binding} }} \
             try {{ tdz(); print(false); }} catch(e) {{ print(e instanceof ReferenceError); }}"
        );
        let program = Engine::specialize(&source, "numeric-tdz.js").unwrap();
        assert!(
            program
                .disassemble()
                .lines()
                .any(|line| { line.contains(" tdz ") && line.ends_with("dispatch=Numeric") })
        );
        let path = std::env::temp_dir().join(format!(
            "quench-numeric-tdz-{}-{index}.residual",
            std::process::id()
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let generic = Engine::specialize_unspecialized(&source, "numeric-tdz.js").unwrap();
        for program in [&program, &decoded, &generic] {
            let host = TestHost::default();
            let view = host.clone();
            Runtime::new(host).execute(program).unwrap();
            assert_eq!(view.lines().as_slice(), ["true"]);
        }
    }
}

#[test]
fn numeric_method_arguments_flow_directly_from_caller_registers() {
    let source = r#"
      function Holder() {}
      Holder.prototype.dense = function(a, b) {
        var x = a + b;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        x = x * b; x = x + a; x = x * b; x = x + a;
        return x;
      };
      var holder = new Holder();
      print(holder.dense(2, 3));
    "#;
    let program = Engine::specialize(source, "numeric-method.js").unwrap();
    assert!(
        program
            .disassemble()
            .lines()
            .any(|line| line.ends_with("dispatch=Numeric"))
    );
    assert_eq!(output(source), ["258280325"]);
}

#[test]
fn case_mapping_preserves_lone_surrogates() {
    assert_eq!(
        output(
            "var s = 'a\\ud800b\\udc00\\ud83d\\ude00\\u03a3'; print(Array.from(s.toUpperCase(), function (c) { return c.codePointAt(0).toString(16); }).join()); print(Array.from(s.toLowerCase(), function (c) { return c.codePointAt(0).toString(16); }).join());"
        ),
        ["41,d800,42,dc00,1f600,3a3", "61,d800,62,dc00,1f600,3c3"]
    );
}

#[test]
fn shared_atomics_round_trip_negative_bigints() {
    assert_eq!(
        output(
            "const view = new BigInt64Array(new SharedArrayBuffer(16)); view[0] = -5n; const old = Atomics.add(view, 0, 2n); print([old, view[0], Atomics.exchange(view, 1, -1n), view[1]].join());"
        ),
        ["-5,-3,0,-1"]
    );
}

#[test]
fn string_index_sites_read_units_before_array_probes() {
    // A `GetIndex` that reads a string takes its unit inside the length (`allocated_element_in_lane`),
    // an ASCII unit's string shared as `charAt`'s is; past the length, or at a key that is
    // no index, the read still finds `String.prototype`'s index property.
    let source = r#"
const out = [];
String.prototype[6] = "proto";
const read = (s, i) => s[i];
const inputs = ["abc", "hé€\ud83d", new String("xy"), ""];
for (let round = 0; round < 3; round++) {
  const row = [];
  for (const s of inputs) for (let i = 0; i < 7; i++) { const v = read(s, i); row.push(typeof v === "string" && v.length === 1 ? v.charCodeAt(0) : String(v)); }
  row.push(read("abc", "1"), String(read("abc", -1)), String(read("abc", 1.5)));
  out.push(row.join(" "));
}
let codes = 0;
const text = "pino {\"msg\":\"request completed\"} ÿ";
for (let i = 0; i < text.length; i++) codes += text[i].charCodeAt(0) + (text[i] === text.charAt(i) ? 1 : 0);
out.push(codes, read("aa", 0) === read("ba", 1));
delete String.prototype[6];
print(out.join("|"));
"#;
    assert_eq!(output(source), ["97 98 99 undefined undefined undefined proto 104 233 8364 55357 undefined undefined proto 120 121 undefined undefined undefined undefined proto undefined undefined undefined undefined undefined undefined proto b undefined undefined|97 98 99 undefined undefined undefined proto 104 233 8364 55357 undefined undefined proto 120 121 undefined undefined undefined undefined proto undefined undefined undefined undefined undefined undefined proto b undefined undefined|97 98 99 undefined undefined undefined proto 104 233 8364 55357 undefined undefined proto 120 121 undefined undefined undefined undefined proto undefined undefined undefined undefined undefined undefined proto b undefined undefined|3326|true".to_string()]);
}

/// The string-switch program of `string_switches_select_the_first_strictly_equal_case`.
const STRING_SWITCH_SOURCE: &str = r#"
function kind(t) {
  switch (t) {
    case "div": return 1;
    case "span": return 2;
    case "a": case "b": return 3;
    default: return 9;
    case "span": return 4;
    case "é": return 5;
    case "": return 6;
    case "x\u{1F600}": return 7;
  }
}
const inputs = ["div", "span", "a", "b", "nope", "é", "", "x\u{1F600}", 1, null, undefined, new String("div"), {toString(){return "div"}}, "d" + "iv".slice(0), ["di", "v"].join(""), "spa" + "n".repeat(1)];
const out = inputs.map(kind);
function fall(t) {
  const seen = [];
  switch (t) {
    case "one": seen.push(1);
    case "two": seen.push(2); break;
    case "three": { let x = 3; seen.push(x); }
    case "four": seen.push(4);
  }
  return seen.join(",");
}
out.push(...["one","two","three","four","five"].map(fall));
function noDefault(t) { let r = "none"; switch (t) { case "p": r = "P"; break; case "q": r = "Q"; break; case "r": r = "R"; break; case "s": r = "S"; } return r; }
out.push(...["p","q","r","s","t", 5].map(noDefault));
let big = ""; for (let i = 0; i < 20; i++) big += "x";
function long(t) { switch (t) { case "xxxxxxxxxxxxxxxxxxxx": return "L"; case "xxxxxxxxxxxxxxxxxxxy": return "M"; case "y": return "Y"; case "z": return "Z"; default: return "D"; } }
out.push(long(big), long(big.slice(0, 19) + "y"), long("z"));
let hits = 0; for (let i = 0; i < 1000; i++) hits += kind(["div","span","li","a"][i & 3]);
out.push(hits);
print(JSON.stringify(out));
"#;

#[test]
fn string_switches_select_the_first_strictly_equal_case() {
    // A switch whose every test is a string literal selects its clause by one
    // `StringCaseIndex` and a branch table: the first equal case wins, a default anywhere
    // takes the rest, clauses fall through, and only a string primitive matches, by text
    // (ropes, slices, wide units) as `===` decides.
    assert_eq!(output(STRING_SWITCH_SOURCE), [r#"[1,2,3,3,9,5,6,7,9,9,9,9,9,1,1,2,"1,2","2","3,4","4","","P","Q","R","S","none","none","L","M","Z",3750]"#.to_string()]);
}
