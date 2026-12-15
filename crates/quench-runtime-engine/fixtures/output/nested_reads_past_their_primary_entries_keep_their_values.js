// forms: Specialized
// A nested `GetField` whose steps miss their primary own entries reads the polymorphic
// entries and a string's own `length` (`nested_polymorphic_value_in_lane`): strings of
// astral and accented code points, arrays and an object with its own `length`, a middle
// step over many shapes, an inherited one, then a getter installed on its prototype and
// a primitive in its place. Node 26 prints the same. A semantics check: the iteration
// build's lane does not reach these sites, which the release build's reads do.
// Nested reads over many node shapes, then a shape whose middle step changes.

(function () {
const out = [];
function P(input) { this.input = input; this.pos = 0; }
P.prototype.len = function () { return this.input.length; };
P.prototype.kind = function () { return this.node.type.label; };
const inputs = ["abc", "", "héllo", "😀x", [1, 2, 3], { length: 7 }, "z".repeat(40)];
let total = 0;
for (let round = 0; round < 300; round++) for (const input of inputs) total += new P(input).len();
out.push(total);
const shapes = [];
for (let k = 0; k < 12; k++) { const o = { type: { label: "t" + k } }; o["extra" + k] = k; shapes.push(o); }
let labels = "";
for (let round = 0; round < 200; round++) for (const node of shapes) { const p = new P("x"); p.node = node; labels = p.kind(); }
out.push(labels);
const proto = { label: "inherited" };
const node = { type: Object.create(proto) };
for (let round = 0; round < 50; round++) { const p = new P("x"); p.node = node; labels = p.kind(); }
out.push(labels);
Object.defineProperty(proto, "label", { get() { return "getter"; } });
const p = new P("x"); p.node = node; out.push(p.kind());
node.type = "str"; out.push(String(p.kind()));
print(out.join(" "));
})();
// expect: 18300 t11 inherited getter undefined
