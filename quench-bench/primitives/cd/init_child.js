function initialize(owner, child, n) {
    child.x = n;
}
function run(n) {
    const owner = {exports: {}};
    initialize(owner, owner.exports, n);
    return owner.exports.x;
}
console.log(run(process.argv[2] ? 26 : 24));
