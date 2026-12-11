// The guard of each loop fails, so its checked copy runs: a read one past the end (a[j + 1] with j up to length - 1)
// reads undefined, and a store one past the end (a[i] with i up to the length) grows the array.
function reads_past(n) {
    var a = new Array(n);
    for (var i = 0; i < n; i++) a[i] = i;
    var s = 0;
    for (var j = 0; j < n; j++) s += a[j + 1] === undefined ? 1000 : a[j + 1];
    return s;
}
function writes_past(n) {
    var a = new Array(n);
    for (var i = 0; i <= n; i++) a[i] = i * 3;
    return a;
}
var total = reads_past(5);
var grown = writes_past(4);
console.log(total, grown.length, grown[4], grown[3]);
