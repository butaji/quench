function f(a){
 let s=0;
 for (let i=0;i<a;i++) {
  s=(s+i*3)%1000;
 }
 return s;
}
print(f(30000));
