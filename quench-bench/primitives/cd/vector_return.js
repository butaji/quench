function Vector() {
    let sum = 0;
    for (let i = 1; i <= 3; i++) sum += i;
    this.first_idx = 1;
    this.last_idx = sum;
}
Vector.prototype.first_idx = 79;
const n = process.argv[3] ? 9 : (process.argv[2] ? 18000 : 0);
const v = new Vector();
console.log(v.first_idx + n);
