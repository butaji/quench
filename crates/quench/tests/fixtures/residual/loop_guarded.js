// A store at the counter, to an array of the loop's own length: its key is a form the guard proves in bounds.
function fill(n) {
    var a = new Array(n);
    for (var i = 0; i < n; i++) a[i] = i * 2;
    return a;
}
// A call in the loop body (a builtin, not unfolded): the callee may write what the loop reads, so the loop has no summary.
function calls(n) {
    var a = new Array(n);
    for (var i = 0; i < n; i++) a[i] = Math.abs(i);
    return a;
}
var filled = [fill(4), calls(4)];
