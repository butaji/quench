// Each invocation can reuse a register window. The captured binding belongs
// to this invocation and can change when the loop calls a closure.
function scan(seed, n) {
  let link = seed;
  function advance() { link = (link + 1) | 0; }
  advance();
  let total = 0;
  for (let i = 0; i < n; i++) {
    total = (total + link) | 0;
    if ((i & 1023) === 1023) advance();
  }
  return total;
}
let checksum = 0;
for (let i = 0; i < 48; i++) checksum += scan(i, 20000);
console.log(checksum);
