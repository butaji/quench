// forms: Specialized
// A `GetIndex` that reads a string takes its unit inside the length (`allocated_element_in_lane`),
// an ASCII unit's string shared as `charAt`'s is; past the length, or at a key that is
// no index, the read still finds `String.prototype`'s index property.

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
// expect: 97 98 99 undefined undefined undefined proto 104 233 8364 55357 undefined undefined proto 120 121 undefined undefined undefined undefined proto undefined undefined undefined undefined undefined undefined proto b undefined undefined|97 98 99 undefined undefined undefined proto 104 233 8364 55357 undefined undefined proto 120 121 undefined undefined undefined undefined proto undefined undefined undefined undefined undefined undefined proto b undefined undefined|97 98 99 undefined undefined undefined proto 104 233 8364 55357 undefined undefined proto 120 121 undefined undefined undefined undefined proto undefined undefined undefined undefined undefined undefined proto b undefined undefined|3326|true
