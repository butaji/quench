const proto = {bias: 2};

function make(n) {
    return Object.setPrototypeOf({x: n}, proto);
}
function run(present) {
    const node = {key: make(present ? 26 : 31)};
    const current = present ? node : undefined;
    return current === node ? current.key.x : 24;
}
console.log(run(process.argv[2]));
