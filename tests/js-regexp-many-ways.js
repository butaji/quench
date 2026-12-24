// Patterns with very many ways to fail finish at once: a repeat remembers where it already failed.
const n = 28, a = "a".repeat(n);
const cases = [
  [new RegExp("a?".repeat(n) + a), a, true],
  [new RegExp("^" + "a?".repeat(n) + a + "b"), a, false],
  [new RegExp("^" + "a*".repeat(n) + "b"), a, false],
  [new RegExp("^" + "a*?".repeat(n) + "b"), a, false],
  [new RegExp("^(?:" + "a?".repeat(n) + ")" + a + "b"), a, false],
  [new RegExp("^(?:a|a)*b"), a, false],
  [new RegExp("^(?:a*)*b"), a, false],
];
for (const [re, s, want] of cases) {
  const got = re.test(s);
  if (got !== want) throw new Error(re.source.slice(0, 40) + ": " + got);
}
console.log("ok");
