// Stored links survive integrity changes and transitions away from packed storage.
function walk(node) {
    let sum = 0;
    for (let i = 0; i < 100003; ++i) {
        node = node.next;
        sum += node.value;
    }
    console.log(sum);
}
const a = {value: 3, next: null};
const b = {value: 5, next: a};
a.next = b;
walk(a);
a.first = b.first = 1;
a.last = b.last = 2;
walk(b);
Object.preventExtensions(a);
Object.preventExtensions(b);
walk(a);
Object.seal(a);
Object.seal(b);
walk(b);
Object.freeze(a);
Object.freeze(b);
walk(a);
