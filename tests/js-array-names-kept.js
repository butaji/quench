// An array whose places for (in) names, and a collection while it does
function run() {
  let d = "GGCCGGGCGCGGTGG\nCTCACGCCTGTA".repeat(600), o = "";
  const q = [/zz/ig, /zz/ig]; let i;
  d = d.replace(/>.*\n|\n/g, "");
  for (i in q) o += q[i].source + " " + (d.match(q[i]) || []).length + "\n";
  return o;
}
console.log(run());
