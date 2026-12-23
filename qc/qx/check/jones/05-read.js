function sum(o, n) {
  let s = 0;
  for (let i = 0; i < n; i++) s = s + o.b;
  return s;
}
console.log(sum({ a: 1, b: 2 }, 100000));
