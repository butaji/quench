// Texts that begin alike sort as if every letter had been weighed, and a number's leading zeros never count.
const words = ["", "a", "A", "aa", "aA", "Aa", "ab", "aB", "a b", "a-b", "a_b", "ab ", "ab-", "ab1", "ab10", "ab9", "ab09", "ab9c", "ab10c", "abc", "abC", "Abc", "abc\u0301", "ab\u0107", "abć", "abd", "ab.d", "abd.", "é", "e", "eé", "ee", "a\u0000b", "resume", "résumé", "Resume", "foo123", "foo124", "foo1234", "Foo123", "Foo0123", "0", "00", "a0b", "a00B", "a1b2", "a01b2", "a1b02", "ab009"];
const sign = (n) => n < 0 ? "<" : n > 0 ? ">" : "=";
const table = (cmp) => { let h = 7, out = ""; for (const x of words) { let row = ""; for (const y of words) row += sign(cmp(x, y)); for (const c of row) h = (h * 31 + c.charCodeAt(0)) >>> 0; out += row + "\n"; } return h + " " + out.length; };
console.log(table((x, y) => x.localeCompare(y)));
for (const sensitivity of ["base", "accent", "case", "variant"])
  for (const numeric of [false, true])
    for (const ignorePunctuation of [false, true])
      for (const caseFirst of ["false", "upper"])
        console.log(sensitivity, numeric, ignorePunctuation, caseFirst, table(new Intl.Collator("en", { sensitivity, numeric, ignorePunctuation, caseFirst }).compare));
console.log([...words].sort((x, y) => x.localeCompare(y)).join("|"));
