// A variable that is only computed with keeps its floats as they come; every other read sees the whole number.
function check(ok, what) { if (!ok) throw new Error("raw sums: " + what); }
let half = 8.5;
for (let i = 0; i < 3; i++) half = half - 0.5;
check(half === 7 && Object.is(half, 7) && String(half) === "7", "global let");
check([0, 1, 2, 3, 4, 5, 6, "seven"][half] === "seven", "index");
check(new Map([[7, "m"]]).get(half) === "m" && new Set([half]).has(7), "map key");
check((0, eval)("Object.is(half, 7) && [half][0] === 7 && `${half}` === '7'"), "indirect eval");
check(eval("typeof half + half") === "number7", "direct eval");
if (typeof $262 !== "undefined") check($262.evalScript("Object.is(half, 7)"), "another script");
let zero = 1;
for (let i = 0; i < 3; i++) zero = zero * -0;
check(Object.is(zero, -0) && 1 / zero === -Infinity, "minus zero");
let text = 1.5;
for (let i = 0; i < 3; i++) text = i === 1 ? text : text + 1.5;
check(text === 4.5, "not a sum");
let mixed = 1.5;
for (let i = 0; i < 2; i++) mixed += i === 0 ? 1.5 : "!";
check(mixed === "3!", "string at the end: " + mixed);
function kept(n) {
    var sum = 0.5, seen = [];
    const read = () => sum;
    for (let i = 0; i < n; i++) { sum += 0.5; const twice = sum * 2; seen.push(() => twice); }
    check(Object.is(read(), 2) && Object.is(seen[0](), 2), "closures");
    return sum;
}
check(Object.is(kept(3), 2) && JSON.stringify([kept(3)]) === "[2]", "returned");
function given(p) { for (let i = 0; i < 2; i++) p = p + 0.5; return [arguments[0], p]; }
check(Object.is(given(1)[0], 2) && Object.is(given(1)[1], 2), "arguments share the parameter");
let last, once = 1.5;
for (let i = 0; i < 1; i++) last = once = once + 0.5;
check(Object.is(last, 2), "value of an assignment");
let post = 0.5, was;
for (let i = 0; i < 2; i++) { post = post + 0.5; if (i === 1) was = post++; }
check(Object.is(was, 1.5) && post === 2.5, "update");
let early = "";
try { for (;;) { late = late + 1.5; } let late = 0; } catch (e) { early = e.name; }
check(early === "ReferenceError", "before its let");
let fixed = "";
try { for (;;) { const one = 1; one = one + 0.5; } } catch (e) { fixed = e.name; }
check(fixed === "TypeError", "a const");
for (let i = 0; i < 1; i++) { let named = () => 1; named = named; check(named.name === "named", "function name"); let v = 0; v = v + 1.5; }
let o = 0.5;
with ({ o: 1.5 }) { for (let i = 0; i < 1; i++) { o = o + 0.5; check(Object.is(o, 2), "with"); } }
for (let i = 0; i < 1; i++) o = o + 0.5;
check(Object.is(o, 1), "outside with");
console.log("ok");
