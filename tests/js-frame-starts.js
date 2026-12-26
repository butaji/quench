function probe(a,b) {
  let previous = 11, result = 0, closures = [];
  for (let i = 0; i < 4; ++i) {
    try { result += later; } catch (e) { if (e instanceof ReferenceError) result += 10; else throw e; }
    let later = a + i, temp;
    if (temp !== undefined) throw Error("temp");
    temp = previous + later;
    closures.push(() => temp);
  }
  { let x = 1, y = 3; result += x + y; }
  { let x, y; if (x !== undefined || y !== undefined) throw Error("reuse"); }
  return [previous, a, b, result, closures.map(f => f()).join(",")].join("|");
}
if (probe(2, 5) !== "11|2|5|44|13,14,15,16" || probe(4) !== "11|4||44|15,16,17,18")
  throw Error("lexical initialization overwrote a parameter or retained a prior binding");
