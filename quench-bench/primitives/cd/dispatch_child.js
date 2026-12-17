const modules = {};
function load(name, n) {
    const owner = {exports: {}};
    modules[name](owner, owner.exports, n);
    return owner.exports.x;
}
modules.cd = function(owner, child, n) { child.x = n; };
console.log(load("cd", process.argv[2] ? 26 : 24));
