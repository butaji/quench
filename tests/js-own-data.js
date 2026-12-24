// The Unicode data in the packed binary: an archive inside an archive.
const has = [["ID_Start", "i"], ["ID_Continue", "9"], ["White_Space", " "], ["Lu", "Q"], ["Script=Greek", "\u03b1"], ["Emoji", "\u{1f600}"]];
for (const [name, text] of has) {
  const property = new RegExp("^\\p{" + name + "}$", "u");
  if (!property.test(text) || property.test("\u0001")) throw new Error("wrong Unicode property " + name);
}
console.log("ok");
