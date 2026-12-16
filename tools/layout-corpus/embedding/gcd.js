let a = Number(process.argv[2]);
let b = Number(process.argv[3]);
while (b !== 0) {
    const remainder = a % b;
    a = b;
    b = remainder;
}
console.log(a);
