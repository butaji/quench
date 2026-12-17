function scale(x) { return x * 2; }

function run(present) {
    const v = {x: present ? 13.5 : 11.5};
    return scale(v.x) > 25 ? 26 : 24;
}
console.log(run(process.argv[2]));
