function array(n) {
    const t={};
    t.n=n;
    return t;
}

function make(init) {
    return {storage:init, first:1, last:1};
}

function visit(v) {
    if (v.storage===null) {
        v.storage=array(10);
    } else if (v.last>v.storage.n) {
        v.storage=array(v.storage.n*2);
    }
    v.last=v.last+1;
}

const v=make(process.argv[2] ? array(6) : null);
for (let i=1; i<=13; ++i) visit(v);
console.log(v.storage.n+v.last-v.first);
