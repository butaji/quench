//! Language subset tests: object slots.

use super::*;

fn source_literal_of_forwarding_constructors_keep_their_initializers_constant_fields()
-> &'static str {
    (r#"
(function () {
var Class = { create: function() { return function() { this.initialize.apply(this, arguments); }; } };
function A(x) { this.x = x; }
var B = Class.create();
B.prototype = { initialize: function(x) { this.y = x + 1; } };
var C = Class.create();
C.prototype = { initialize: function(x) { this.z = (x ? x : 4); this.w = 1; } };
function make(K, v) { return new K(v); }
var out = [];
for (var i = 0; i < 3000; i++) { var a = new (i % 3 == 0 ? A : i % 3 == 1 ? B : C)(i % 7); if (i > 2990) out.push(JSON.stringify(a)); }
for (var i = 0; i < 3000; i++) { var k = [A, B, C][i % 3]; var o = new k(i % 5); if (i > 2990) out.push(JSON.stringify(o)); }
for (var i = 0; i < 3000; i++) { var o = make([A, B, C][i % 3], i % 5); if (i > 2990) out.push(JSON.stringify(o)); }
var o1; for (var i = 0; i < 3000; i++) { o1 = new A(i); } for (var i = 0; i < 3000; i++) { var K = i < 1500 ? A : (i < 2000 ? B : C); var o2 = new K(i % 4); if (i % 500 == 499) out.push(JSON.stringify(o2)); }
print(out.join('\n'));
})();
"#) as _
}

/// The lines `forwarding_constructors_keep_their_initializers_constant_fields` prints.
const FORWARDING_CONSTRUCTOR_OUTPUT: &str = r##"{"x":2}
{"y":4}
{"z":4,"w":1}
{"x":5}
{"y":7}
{"z":4,"w":1}
{"x":1}
{"y":3}
{"z":3,"w":1}
{"x":1}
{"y":3}
{"z":3,"w":1}
{"x":4}
{"y":1}
{"z":1,"w":1}
{"x":2}
{"y":4}
{"z":4,"w":1}
{"x":1}
{"y":3}
{"z":3,"w":1}
{"x":4}
{"y":1}
{"z":1,"w":1}
{"x":2}
{"y":4}
{"z":4,"w":1}
{"x":3}
{"x":3}
{"x":3}
{"y":4}
{"z":3,"w":1}
{"z":3,"w":1}"##;

#[test]
fn forwarding_constructors_keep_their_initializers_constant_fields() {
    // Two closures of one forwarding constructor (`this.initialize.apply(this, arguments)`)
    // whose initializers differ: the plan a forwarded construction records keeps which of
    // its fields are constants (`record_forwarded_fields_in_lane`), so C's `this.w = 1` stays 1
    // beside a defaulted parameter field. In a function, whose loops run in the lane. Node
    // prints the same.
    let source =
        source_literal_of_forwarding_constructors_keep_their_initializers_constant_fields();
    assert_eq!(output(source).join("\n"), FORWARDING_CONSTRUCTOR_OUTPUT);
}

#[test]
fn array_patterns_read_elements_directly_only_while_no_step_is_observable() {
    let source = r#"
      let out = [];
      function t(name, f) { try { out.push(name + "=" + JSON.stringify(f())); } catch (e) { out.push(name + "!" + e.constructor.name); } }
      for (let round = 0; round < 3; round++) {
        t("basic", () => { const [a, b] = [1, 2]; return [a, b]; });
        t("short", () => { const [a, b, c] = [1, 2]; return [a, b, c]; });
        t("elision", () => { const [, b] = [1, 2, 3]; return b; });
        t("self", () => { var a = [1, 2], b; [a, b] = a; return [a, b]; });
        t("swap", () => { let x = 1, y = 2; [x, y] = [y, x]; return [x, y]; });
        t("hole", () => { const [a, b] = [1, , 3]; return [a, b]; });
        t("str", () => { const [a, b] = "hi"; return [a, b]; });
        t("closeObserved", () => { let log = []; const p = Object.getPrototypeOf([][Symbol.iterator]()); p.return = function () { log.push("ret"); return {}; }; const [a] = [1, 2]; delete p.return; return [a, log]; });
        t("iterPatched", () => { const save = Array.prototype[Symbol.iterator]; Array.prototype[Symbol.iterator] = function* () { yield 9; }; const [a, b] = [1, 2]; Array.prototype[Symbol.iterator] = save; return [a, b]; });
        t("constAssign", () => { const c = 1; let r; try { [r, c] = [2, 3]; } catch (e) { return [r, e.constructor.name]; } });
        t("ownIter", () => { const arr = [1, 2]; arr[Symbol.iterator] = function* () { yield 7; }; const [a, b] = arr; return [a, b]; });
        t("loop", () => { let a = 0, b = 1; for (let i = 0; i < 10; i++) [a, b] = [b, a + b]; return a; });
        t("protoReturn", () => { let n = 0; Object.defineProperty(Object.prototype, "return", { get() { n++; return undefined; }, configurable: true }); const [a] = [1, 2]; delete Object.prototype.return; return [a, n]; });
      }
      console.log(out.slice(0, 13).join("|"));
      console.log(String(out.slice(13, 26).join("|") === out.slice(0, 13).join("|") && out.slice(26).join("|") === out.slice(0, 13).join("|")));
    "#;
    assert_eq!(output(source), vec![
        r#"basic=[1,2]|short=[1,2,null]|elision=2|self=[1,2]|swap=[2,1]|hole=[1,null]|str=["h","i"]|closeObserved=[1,["ret"]]|iterPatched=[9,null]|constAssign=[2,"TypeError"]|ownIter=[7,null]|loop=55|protoReturn=[1,1]"#.to_string(),
        "true".to_string(),
    ]);
}
