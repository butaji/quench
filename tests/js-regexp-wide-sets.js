// A set of code points answers the same for a character whatever it answered before for its neighbours.
const sets = ["\\p{L}", "\\P{L}", "\\p{Lu}", "\\p{Nd}", "[^\\p{L}\\d]", "[\\u{1F0A1}-\\u{1F0DE}]", "[^\\u{1F0A1}-\\u{1F0DE}]", "[\\u00e9\\u4e00-\\u4e3f\\u{1F600}]", "[\\u007f-\\u0081\\u07ff-\\u0801\\uffff-\\u{10001}]", "\\W", "\\S", "[\\p{Script=Greek}\\p{Script=Han}]"];
const chunks = []; let one = "";
for (let c = 0; c <= 0x20400; c++) { if (c >= 0xd800 && c < 0xe000) continue; one += String.fromCodePoint(c); if ((c & 2047) === 2047) { chunks.push(one); one = ""; } }
chunks.push(one + "\u{10ffff}\u{10fffe}\u{e0100}");
for (const set of sets) for (const flags of ["gu", "giu"]) {
  const r = new RegExp("(?:" + set + ")+", flags), single = new RegExp(set, flags); let h = 0, n = 0;
  for (const t of chunks) { for (const m of t.matchAll(r)) { h = (Math.imul(h, 31) + m.index * 7 + m[0].length) | 0; } n += t.replace(single, "").length; }
  console.log(set, flags, h, n);
}
// Characters far apart that share a place in the memory.
const far = [0x100, 0x500, 0x900, 0x4e00, 0x5200, 0x1f600, 0x1f200, 0x100].map((c) => String.fromCodePoint(c, c + 1, c + 63, c + 64)).join(""), mix = /[\u0100\u0140\u0501\u4e3f\u5240\u{1f63f}\u{1f200}]/gu;
for (let i = 0; i < 3; i++) console.log([...far.matchAll(mix)].map((m) => m.index + ":" + m[0].codePointAt(0).toString(16)).join(" "));
