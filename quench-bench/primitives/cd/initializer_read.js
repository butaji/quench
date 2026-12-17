function get(v) {
    return v.storage.n;
}
let v = {storage: {n: process.argv[2] ? 11 : 10}};
let result = 0;
for (let i = 1; i <= 4; i++) result = get(v);
console.log(result);
