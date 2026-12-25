// Every pattern answers the same however often it is asked, on texts with breaks, wide characters and no match.
const text = "let a1 = 'it\\'s' /* c */ + 42.5; var über = \"x\";\n\tconst Foo_9 = [1,2,3];\r\nfoo.BAR foo.baz aab abab \u{1F0A1}\u{1F0B1} \u00a0end\u2028last 2024-01-31 aaaaab";
const patterns = [
  /[a-z]+\d/g, /\d+(?:\.\d+)?/g, /(?:var|let|const)\s+(\w+)/g, /'(?:[^'\\]|\\.)*'/g, /\/\*.*?\*\//g,
  /(\w+)|(\d+)|([-+*=;.,()]+)|(\s+)/g, /foo\.(bar|baz)/gi, /\d+$/gm, /^\s*\w+/gm, /(a+)(b+)?/g, /(ab)+/g, /(?:(a)|(b))+/g,
  /(\w)\1/g, /(?<y>\d{4})-(?<m>\d\d)-(?<d>\d\d)/g, /\k<q>(?<q>a)/g, /(?=(a+))a*b\1/g, /(?!foo)\b\w{3}\b/g, /(?<=foo\.)\w+/gi, /(?<!foo)\.\w/g,
  /[^\s\w]+/g, /[\u{1F0A1}-\u{1F0BF}]{2}/gu, /./gu, /\p{Lu}\w*/gu, /[\p{L}--[a-z]]/gv, /\u017f|K/giu, /a{2,3}?/g, /a{2,3}/g, /a*?b/g, /(?:a|ab)(?:c|bcd)?(d*)/g,
  /()|x/g, /(?:)/g, /(z)?(a)?/g, /[]/g, /[^]/g, /\bend\b/g, /\Bo/g, /(?:a*)*b/g, /(?:a?){3}/g, /x/y, /l/y, /((a)|(b)|c)*/g, /(?i:FOO)\.b/g, /.$/gs, /.$/gm, /^./gm, /^$/gm,
];
const show = (re, s) => {
  re.lastIndex = 0; const out = []; let m, n = 0;
  while ((m = re.exec(s)) && n++ < 400) {
    out.push(m.index + ":" + JSON.stringify(m) + (m.groups ? JSON.stringify(m.groups) : ""));
    if (!re.global) break;
    if (m[0] === "") re.lastIndex++;
  }
  return out.join("|");
};
const texts = [text, "", "aaaa", "ab".repeat(20) + "c", text.toUpperCase(), "\u2029\u2028b\u2028", "\u00a8b\u2027c", text + "\ud83c"];
const first = patterns.map((re) => texts.map((s) => show(re, s)));
let wrong = 0;
const until = Date.now() + 5000;
for (let r = 0; r < 400 && Date.now() < until; r++)
  patterns.forEach((re, i) => texts.forEach((s, j) => { if (show(re, s) !== first[i][j]) { if (!wrong++) console.log("changed", String(re), j, show(re, s), first[i][j]); } }));
console.log("answers changed:", wrong);
first.forEach((a, i) => console.log(String(patterns[i]), a.join(" # ")));
// a hot pattern used from replace, split, match and a call back into itself
const re = /(\w)(\w*)/g; let last = "";
for (let i = 0; i < 3000; i++) last = "one two three".replace(re, (m, a, b) => a.toUpperCase() + b.replace(/e/g, "3"));
console.log(last, "a,b;c".split(/[,;]/), "x1y22".match(/\d+/g));
