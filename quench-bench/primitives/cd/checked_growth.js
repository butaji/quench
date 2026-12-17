const n=process.argv[2] ? 6 : 10;
const s={n};
const v={storage:s};
for(let i=1;i<=13;i++){
  if(v.storage.n<1000){
    v.storage.n=2*v.storage.n;
  }
}
console.log(v.storage.n);
