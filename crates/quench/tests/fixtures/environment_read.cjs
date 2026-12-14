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
