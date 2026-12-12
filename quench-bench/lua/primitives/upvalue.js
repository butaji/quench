const N = Number(process.argv[2] || 0);
function mk(){let v=0; return function(){v=(v+1)%65536; return v}} const c=mk(); let s=0; for (let i=1;i<=N;i++) s=c(); console.log(s)
