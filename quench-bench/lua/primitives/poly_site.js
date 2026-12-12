const N = Number(process.argv[2] || 0);
function mk(){let v=0; return function(){v=v+1; return v}} const cs=[]; for (let k=0;k<10;k++) cs.push(mk()); let s=0; for (let i=1;i<=N;i++) s=cs[i%10](); console.log(s)
