function value() { return 24; }
function visit(fn) { return fn(value()); }
function observe(fn) { return fn(value()); }

function update() {
    var record = { x: 0 };
    var output = { x: 0 };
    visit((x) => { record.x = x; });
    observe(() => { output.x = record.x; });
    return output.x;
}

let result = 0;
for (let i = 0; i < 2; i++) result = update();
if (result !== 24) throw "bad update";
console.log(result + (process.argv[2] ? 2 : 0));
