// A literal's `false` in a field other stores make a boolean, and `undefined` stored over an object in a field.
function Node(next) { this.next = next; }
var scale = process.argv.length > 2 ? 3 : 2;
var options = { shadows: false, depth: scale };
var head = new Node(null), sum = 0;
for (var i = 0; i < 4; i++) {
    if (i == scale) options.shadows = true;
    head.next = i % 2 == 0 ? new Node(null) : undefined;
    sum += (options.shadows ? 10 : 1) + (head.next === undefined ? 100 : 0) + (head.next === null ? 1000 : 0);
}
console.log(sum, options.depth);
