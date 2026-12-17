const cache = {};
function initialize(owner, child, value) { child.x = value; }
function load(name, value) {
    if (!(name in cache)) {
        const owner = {exports: {}};
        cache[name] = owner.exports;
        initialize(owner, owner.exports, value);
        cache[name] = owner.exports;
    }
    return cache[name].x;
}
console.log(load("cd", process.argv[2] ? 26 : 24));
