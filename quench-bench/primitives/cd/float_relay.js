function scale(x) { return x * 2; }

function run(n) {
    const v = {x: n / 2};
    return scale(v.x) > 25 ? 26 : 24;
}
console.log(run(process.argv[2] ? 27 : 23));
