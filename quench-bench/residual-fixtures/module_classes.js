// A module-level constructor that another module function constructs: its binding is a slot of the
// module's shared record that every store fills with the same closure, so the store keeps no word.
function A() { this.x = 0; }
A.prototype.f = function () { return ID + this.x; };
var ID = 3;
function run() { var a = new A(); return a.f(); }
var n = +process.argv[process.argv.length - 1], s = 0;
for (var i = 0; i < n; i++) s = run();
console.log("module_classes " + s);
