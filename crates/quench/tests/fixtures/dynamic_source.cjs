function counter(start) {
  let n = start;
  const read = eval("() => n");
  const bump = eval("(step) => { n += step; return read(); }");
  return {read, bump};
}

const make = Function("factory", "initial", "return factory(initial)");
const a = make(counter, 10);
const b = make(counter, 30);
console.log(a.bump(2), b.read(), b.bump(7), a.read());
try {
  eval("function {");
} catch (error) {
  console.log(error.name, a.bump(-1));
}
