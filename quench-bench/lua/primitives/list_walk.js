const N = Number(process.argv[2] || 0);
let head=null; for (let k=1;k<=100;k++) head={v:k,next:head}; let s=0; for (let i=1;i<=Math.floor(N/100);i++){let p=head; while(p){s=(s+p.v)%65536; p=p.next}} console.log(s)
