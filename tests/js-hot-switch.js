// A hot switch over many texts is compiled with a table: the unit's helpers are the program's own, whatever else shares their name.
const words = ["a", "bb", "ccc", "dddd", "e", "f", "g", "h", "i", "j", "none"];
function kind(t) {
  switch (t) {
    case "a": return 1; case "bb": return 2; case "ccc": return 3; case "dddd": return 4; case "e": return 5;
    case "f": return 6; case "g": return 7; case "h": return 8; case "i": return 9; case "j": return 10;
    default: return 0;
  }
}
let n = 0;
for (let i = 0; i < 1100000; i++) n += kind(words[i % 11]);
if (n !== 100000 * 55) throw new Error("got " + n);
console.log("js hot switch ok");
