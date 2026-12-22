var N=25;let keep=[],x="x";for(let i=0;i<20;i++)x+=x;for(let i=0;i<N;i++){let big=x+i;let n=i;keep.push(()=>n)}print(keep[7]()===7?"ok":"bad")
