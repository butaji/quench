function load(name, value) {
    name = name.replace(/^\.\//, "");
    return name === "cd" ? value : 0;
}
console.log(load("./cd", process.argv[2] ? 26 : 24));
