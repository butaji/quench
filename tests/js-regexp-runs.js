// Greedy runs over a set stop at the same character whatever the set, the count and the text.
const sets = ["\\w", "\\W", "[a-c]", "[^a-c]", ".", "[^]", "\\s", "\\S", "\\d", "[\u00e9-\u00ff]", "[^\u00e9]", "x", "\u00e9", "\\p{L}", "\\P{L}", "[\\u{1F600}-\\u{1F64F}]", "[^\\u{1F600}]"];
const counts = ["*", "+", "{2}", "{0,3}", "{2,}", "{2,5}", "{0}", "*?", "{1,4}?"], ends = ["", "$", "c", "(?=b)", "\\b"];
const texts = ["", "abcabc", "aaaaaaaab", "x\u00e9\u00e9\u00ffz", "a\u{1F600}\u{1F601}b\u{1F600}", "\u{1F600}".repeat(5), "ab \n cd\t12", "\u4e2d\u6587abc", "a\ud83db", "\ude00\ud83d", "12345678901234567890", "x".repeat(70) + "\u00e9" + "c".repeat(5)];
let h = 0, n = 0; const mix = (s) => { for (let i = 0; i < s.length; i++) h = (Math.imul(h, 31) + s.charCodeAt(i)) | 0; n++; };
for (const flags of ["", "u", "i", "iu", "s", "su"]) { const line = []; for (const set of sets) { h = 0; for (const count of counts) for (const end of ends) { let r; try { r = new RegExp("(" + set + count + ")" + end, flags); } catch (e) { mix(e.name); continue; } for (const t of texts) { if (end === "$" && /[\ud800-\udfff]/.test(t)) continue; const m = r.exec(t); mix(m ? m.index + ":" + m[0] + ":" + m[1] : "none"); mix(t.replace(r, "<$1>")); } } line.push(h); } console.log(flags, line.join(" ")); }
console.log(n);
