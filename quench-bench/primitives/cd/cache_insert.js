const cache = {};
function load(name, value) {
    if (!(name in cache)) cache[name] = value;
    return cache[name];
}
console.log(load("cd", process.argv[2] ? 26 : 24));
