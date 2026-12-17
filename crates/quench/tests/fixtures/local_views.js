function walk(initial, next) {
    let values = initial;
    function replace() { values = next; }
    let total = 0;
    for (let run = 0; run < 24; run++) {
        for (let i = 0; i < 1000; i++) total += values[i & 1].n;
        replace();
    }
    return total;
}
const a = [{n: 1}, {n: 3}], b = [{n: 4}, {n: 6}];
console.log(walk(a, b), walk(b, a), walk(a, {0: {n: 9}, 1: {n: 7}}));

function changing() {
    let values = a;
    function change(i) {
        if (i === 15000) values = b;
    }
    let total = 0;
    for (let i = 0; i < 30000; i++) {
        change(i);
        total += values[i & 1].n;
    }
    return total;
}
console.log(changing());
