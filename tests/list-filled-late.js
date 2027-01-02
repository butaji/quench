// A sort that collects while its lists are still being filled finds no leftovers in them.
let junk = [], sum = 0;
function hand(k) {
  const a = [];
  for (let i = 0; i < k; i++) a.push({ v: (i * 7919) % 101, w: [i, [i]] });
  a.sort((x, y) => { const q = [x.v, [y.v]]; junk.push(q); if (junk.length > 50) junk = []; return q[0] - q[1][0]; });
  for (let i = 1; i < k; i++) if (a[i - 1].v > a[i].v) throw new Error("not sorted");
  return a[k >> 1].w[0];
}
for (let r = 0; r < 20000; r++) sum += hand(5 + r % 8) + /(a+)(b*)(c)?/.exec("xaab" + r)[1].length;
console.log(sum);
