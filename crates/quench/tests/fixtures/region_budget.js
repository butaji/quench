function sum(n) {
    let result = 0;
    for (let i=0; i<n; ++i) result = (result + 1) | 0;
    return result;
}
console.log(sum(3500001),sum(1048576),sum(1048577));
