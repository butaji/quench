// A store at the counter, to an array of the loop's own length: its key is a form the guard proves in bounds.
function fill(n) {
    var a = new Array(n);
    for (var i = 0; i < n; i++) a[i] = i * 2;
    return a;
}
// A loop with a call in its body: the callee may write what the loop reads, so the loop has no summary.
function helper(v) { return v + 1; }
function calls(n) {
    var a = new Array(n);
    for (var i = 0; i < n; i++) a[i] = helper(i);
    return a;
}
console.log(fill(4)[3], calls(4)[3]);
