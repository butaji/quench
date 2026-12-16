const size = Number(process.argv[2] || 0), rounds = Number(process.argv[3] || 1);
let total = 0;
for (let r = 0; r < rounds; r++) {
    let count = 0;
    for (let i = 2; i <= size; i++) count = count + 1;
    total = total + count;
}
console.log(total);
