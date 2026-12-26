// script
const scale = 3;
let enabled = true;
let total = 0;
function add(x) {
  if (enabled) total += Math.abs(x) * scale;
}
for (let i = -3; i < 4; i++) add(i);
enabled = false;
add(100);
total++;
if (total !== 37) throw "numeric reads, writes or captured flags";
console.log(total);
