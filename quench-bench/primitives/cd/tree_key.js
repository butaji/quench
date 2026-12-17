const proto = {bias: 2};

function make(n) {
    return Object.setPrototypeOf({x: n}, proto);
}
function run(n) {
    const node = {key: make(n)};
    return node.key.x;
}
console.log(run(process.argv[2] ? 26 : 24));
