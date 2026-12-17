const modules = {}, loaded = {};
function lookup(name) { return loaded[name] || modules[name]; }
console.log(process.argv[2] ? 26 : 24);
