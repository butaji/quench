// Warm the same indexed read before the keys require property lookup.
const values = [10, 20, 30, 40];
const keys = [0, 1, 2, 3];
function sum() {
    let total = 0;
    for (let r = 0; r < 25000; r++) {
        for (let i = 0; i < 4; i++) total += values[keys[i]];
    }
    return total;
}
console.log(sum());
values[-1] = 12;
values[2.5] = 14;
keys[0] = -0;
keys[1] = -1;
keys[2] = "2";
keys[3] = 2.5;
console.log(sum());
