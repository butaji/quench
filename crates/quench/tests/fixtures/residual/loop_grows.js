// A loop that pushes: a call may grow any array, so the loop has no summary.
function push(n) {
    var a = [];
    for (var i = 0; i < n; i++) a.push(i);
    return a;
}
var grown = push(3);
