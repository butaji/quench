// Long arrays that live long and are written all over between collections: what only they hold must stay.
const queue = [], ring = [], holes = [];
for (let i = 0; i < 300; i++) { queue.unshift({ n: i, s: "q" + i }); ring.push(null); }
let sum = 0;
for (let k = 300; k < 60000; k++) {
  queue.unshift({ n: k, s: "q" + k });
  const last = queue.pop();
  if (last.s !== "q" + last.n || last.n !== k - 300) throw new Error("queue lost " + k);
  ring[(k * 7) % 300] = [k, "r" + k];
  const seen = ring[(k * 11) % 300];
  if (seen !== null && seen[1] !== "r" + seen[0]) throw new Error("ring lost " + k);
  if (k % 100 === 0) { holes.splice(k % 50, 0, { k }, { k: k + 1 }); if (holes.length > 500) holes.splice(100, 200); }
  sum += last.n % 3;
}
for (let i = 1; i < queue.length; i++) if (queue[i].n !== queue[i - 1].n - 1) throw new Error("queue order " + i);
for (const h of holes) if (typeof h.k !== "number") throw new Error("holes lost");
console.log("old queue ok", sum);
