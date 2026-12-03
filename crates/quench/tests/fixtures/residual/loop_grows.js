// A loop that appends to its array: its store's key is the array's length, which no counter form gives.
function append(n) {
    var a = [];
    for (var i = 0; i < n; i++) a[a.length] = i;
    return a;
}
// A loop that pushes: a call may grow any array.
function push(n) {
    var a = [];
    for (var i = 0; i < n; i++) a.push(i);
    return a;
}
console.log(append(3).length, push(3).length);
