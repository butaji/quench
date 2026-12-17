function flag(x) {
    if (x === 0) return true;
    return false;
}
function mixed(x) {
    if (x === 0) return false;
    if (x === 1) return true;
    return 7;
}
function count(n) {
    let result = 0;
    for (let i = 0; i < n; i++) {
        if (flag(i & 1)) result++;
        if (!flag(i & 1)) result += 2;
        if (mixed(i & 3)) result += 4;
        let x = flag(i & 1);
        if (i & 2) x = 0;
        if (x) result += 8;
    }
    return result;
}
console.log(count(100000));
