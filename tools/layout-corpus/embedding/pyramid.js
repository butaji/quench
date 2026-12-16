// Sum triangular layers of a truncated tetrahedron.
const top = Number(process.argv[2] || 1);
const base = Number(process.argv[3] || 10);
let blocks = 0;
for (let side = top; side <= base; side++) {
    let layer = 0;
    for (let row = 1; row <= side; row++) layer += row;
    blocks += layer;
}
console.log(blocks);
