// Texts in the order of a language: letters first, case only between texts that are otherwise the same.
const ws = ["", "a", "A", "b", "B", "ab", "aB", "Ab", "AB", "abc", "abd", "ABD", "foo1", "foo10", "foo2", "Foo2", "z", "Z", "same text", "same text", "same Text"];
const c = new Intl.Collator("en"), base = new Intl.Collator("en", { sensitivity: "base" });
console.log(ws.map((x) => ws.map((y) => Math.sign(x.localeCompare(y)) + 1).join("")).join(" "));
console.log(ws.map((x) => ws.map((y) => Math.sign(c.compare(x, y)) + 1).join("")).join(" "));
console.log(ws.map((x) => ws.map((y) => Math.sign(base.compare(x, y)) + 1).join("")).join(" "));
console.log([...ws].sort((x, y) => x.localeCompare(y)).join("|"));
