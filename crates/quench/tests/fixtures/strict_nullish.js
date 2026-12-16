// The same two terminal markers must stay distinct in a loop and across a call.
function terminal(x) {
  if (x === null) return 1;
  if (x === void 0) return 2;
  return 4;
}
function walk(x, n) {
  let total = 0;
  for (let i = 0; i < n; i++) {
    if (null !== x) total += 8;
    if (void 0 !== x) total += 16;
    total += terminal(x);
  }
  return total;
}
console.log(walk(null, 20000), walk(void 0, 20000), walk(false, 20000),
            walk(0, 20000), walk(3.25, 20000), walk({}, 20000), walk("null", 20000));
