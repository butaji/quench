// A captured slot is mutated through a closure partway through the loop.
function sum(value, next) {
  const set = () => (value = next);
  let total = 0;
  for (let i = 0; i < 10000; ++i) {
    if (i === 6000) set();
    total += Number(value);
  }
  return total;
}
for (const value of [3, 1.5, "8", true]) console.log(sum(1, value));

// A write through the mapped arguments object must reach closures reading the
// parameter. Deleting the element breaks that link, even if it is recreated.
function mapped(value) {
  const read = () => value;
  arguments[0] = 11;
  const linked = read();
  delete arguments[0];
  arguments[0] = 23;
  const detached = read();
  value = 37;
  console.log(linked, detached, read(), arguments[0]);
}
mapped(1);
mapped(2);
