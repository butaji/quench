function visit(fn) { fn(); }

function update() {
    var record = { x: 0 };
    visit(() => { record.x = 24; });
    return record.x;
}

let result = 0;
for (let i = 0; i < 2; i++) result = update();
console.log(result + (process.argv[2] ? 2 : 0));
