function each(f,x) { return f(x); }
function visit(f,x) { return f(x); }
function inner(self,x) {
    return each(function(i) { return self.limit+i; },x);
}
function handle(self,x) {
    const a=visit(function(i) { return self.limit-i; },x);
    const b=inner(self,x);
    return a+b;
}
function value(i) { return i+1; }
function round(n) {
    const receiver={};
    receiver.limit=n;
    let total=0;
    for(let i=1;i<=3;++i) {
        const current=handle(receiver,value(i));
        total+=current;
    }
    return total;
}
let total=0;
for(let n=1;n<=(process.argv[3] ? (process.argv[4] ? 18000 : 0) : (process.argv[2] ? 9 : 3));++n) total+=round(n);
console.log(total);
