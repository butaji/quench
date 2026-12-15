// forms: Specialized
// A lane strict (in)equality against a string or BigInt constant
// (`lane_jump_strict_constant_false`) is identity or equal contents: `typeof` names
// against built strings of the same text, one-unit and empty strings, composed and
// decomposed text, BigInts of equal value and values of other types. Node 26 prints the
// same.

(function () {
const values = [1, "1", "number", "num" + "ber", ["str", "ing"].join(""), "string", undefined, null, 1n, 10n ** 20n, Symbol.iterator, {}, "/", "a/".slice(1), "", "é", "é".normalize(), true];
const counts = [0, 0, 0, 0, 0, 0, 0];
for (let r = 0; r < 200; r++) {
  for (const v of values) {
    if (v === "number") counts[0]++;
    if (typeof v === "number") counts[1]++;
    if (v !== "string") counts[2]++;
    if (v === "/") counts[3]++;
    if (v === 100000000000000000000n) counts[4]++;
    if (v === "é") counts[5]++;
    if (typeof v !== "bigint" && v !== "") counts[6]++;
  }
}
print(counts.join(" "));
})();
// expect: 400 200 3200 400 200 400 3000
