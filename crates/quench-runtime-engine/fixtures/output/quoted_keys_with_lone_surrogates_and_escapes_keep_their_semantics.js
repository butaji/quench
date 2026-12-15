// forms: Specialized
// A quoted key is a static name only when well-formed (`string::is_well_formed`): lone
// surrogates, escapes, a quoted `__proto__` and quoted class method names as Node gives them.

const o = { "a": 1, "\uD800": 2, "b": 3, "__proto__": { p: 4 }, "x\ty": 5, "\uDC00z": 7 };
class C { "\uD800m"() { return 8; } "ok"() { return 9; } }
const c = new C();
print(JSON.stringify(Object.keys(o).map((k) => Array.from(k, (ch) => ch.charCodeAt(0)))) + "|" + o.p + "|" + o["\uD800"] + "|" + c["\uD800m"]() + "|" + c.ok() + "|" + Object.getOwnPropertyNames(C.prototype).map((k) => k.length).join());
    
// expect: [[97],[55296],[98],[120,9,121],[56320,122]]|4|2|8|9|11,2,2
