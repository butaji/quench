let a=[];for(let i=0;i<16;i++)a.push(new Uint8Array(4000000));print(a[15].length===4000000?"ok":"bad")
