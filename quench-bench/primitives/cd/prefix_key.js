function load(name, value) {
    name = name.replace(/^\.\//, "");
    const registry = { cd: value };
    return registry[name];
}
console.log(load("./cd", process.argv[2] ? 26 : 24));
