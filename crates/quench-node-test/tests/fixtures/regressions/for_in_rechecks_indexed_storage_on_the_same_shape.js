function keys(o) {
  const seen = [];
  for (const k in o) seen.push(k);
  return seen.join(',');
}
for (const index of [0, 2, 1000000]) {
  const receiver = {};
  receiver[index] = true;
  console.log(keys({}), keys(receiver));
  const named = { a: 1 };
  console.log(keys(named));
  named[index] = 2;
  console.log(keys(named));
  delete named[index];
  console.log(keys(named));
}
