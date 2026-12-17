function append(v, i) {
  if (i > v.storage.n) {
    v.storage = { n: 2 * v.storage.n };
  }
}

const hasArg = process.argv[2];
const v = { last: 1, storage: { n: hasArg ? 6 : 10 } };
for (let i = 1; i <= 21; i++) append(v, i);
console.log(v.storage.n);
