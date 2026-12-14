var target = {};
function read() { return 42; }
function install(t) { t.read = read; }
function setup() { install(target); }
setup();
console.log(target.read());
