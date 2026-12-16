// Same four length pairs and exit weights as control.lua. The receiver is
// implicit in JavaScript and is unused by the comparator in both languages.
const args = typeof process === 'undefined' ? scriptArgs.slice(1) : process.argv.slice(2);
const rounds = Number(args[0]);
const mode = args[1];
function shorter(x, y) {
    while (y) {
        if (!x) return true;
        x = x.next;
        y = y.next;
    }
    return false;
}
const methods = {shorter};
function make(n) {
    let head = null;
    for (let i = 1; i <= n; i++) {
        const node = {val: i, next: head};
        if (mode !== 'plain') Object.setPrototypeOf(node, methods);
        head = node;
    }
    return head;
}
const a = make(6), b = make(7);
let total = 0;
if (mode === 'method') {
    for (let i = 1; i <= rounds; i++) {
        if (methods.shorter(a, b)) total += 1;
        if (methods.shorter(b, a)) total += 2;
        if (methods.shorter(a, a)) total += 4;
        if (methods.shorter(b, b)) total += 8;
    }
} else {
    if (mode !== 'plain' && mode !== 'direct') throw new Error('unknown mode');
    for (let i = 1; i <= rounds; i++) {
        if (shorter(a, b)) total += 1;
        if (shorter(b, a)) total += 2;
        if (shorter(a, a)) total += 4;
        if (shorter(b, b)) total += 8;
    }
}
console.log(total);
