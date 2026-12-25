// JSON.stringify joins its pieces every 256 values: long arrays, nesting, escapes, gaps, replacers and toJSON across that mark.
// The wanted lengths and checksums are Node's.
const said = [];
const say = (...xs) => said.push(xs.join(" "));
const big = Array.from({length: 3000}, (_, i) => i % 7 ? {i, s: "a\"\n\ud800é" + i, n: [i / 3, null, undefined, i % 2 === 0]} : [i, [String(i)]]);
const h = (s) => { let x = 0; for (let i = 0; i < s.length; i++) x = (x * 31 + s.charCodeAt(i)) | 0; return s.length + ":" + x; };
say(h(JSON.stringify(big)), h(JSON.stringify(big, null, 2)), h(JSON.stringify(big, ["i", "n"])), h(JSON.stringify(big, (k, v) => typeof v === "number" ? v + 1 : v)));
const inner = {toJSON() { return JSON.stringify(big.slice(0, 600)).length; }};
say(h(JSON.stringify([big, inner, big])), JSON.stringify(JSON.parse(JSON.stringify(big))) === JSON.stringify(big));
let deep = []; for (let i = 0; i < 2000; i++) deep = [i, deep]; say(h(JSON.stringify(deep)));
const c = {a: big}; c.c = c; try { JSON.stringify(c); } catch (e) { say(e.name); } say(JSON.stringify(undefined), JSON.stringify("x"), JSON.stringify([]));
const want = [
  "181890:1596381676 340450:749465382 123707:1062720850 181893:1948940284",
  "363789:-1631847567 true",
  "12892:1689556780",
  "TypeError",
  " \"x\" []"
];
want.forEach((w, i) => { if (said[i] !== w) throw new Error("line " + i + ": " + said[i] + " is not " + w); });
console.log("js json rounds ok");
