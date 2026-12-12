const N = Number(process.argv[2] || 0);
function mk(i){return function(){return i}} let f; for (let i=1;i<=N;i++) f=mk(i); console.log(f&&f())
