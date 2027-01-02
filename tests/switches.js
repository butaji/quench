// A default that stands in front of other cases is taken when none of them fits.
(function () { switch(5){default: console.log(1); case 3: console.log(3)} })();
(function () { switch(3){default: console.log(1); case 3: console.log(3)} })();
(function () { function f(x){ var o=[]; switch(x){case 1: o.push(1); default: o.push(2); case 3: o.push(3); break; case 4: o.push(4); case 5: o.push(5)} return o.join() } for(var i=0;i<7;i++)console.log(f(i)) })();
(function () { function f(x){ for(;;){ switch(x){case 1: x=7; continue; default: x++; if(x>9)return x; break; case 3: x=5; switch(x){default: x=6; case 1: break} } } } console.log(f(1),f(0),f(3)) })();
(function () { function f(a){ let r=0; for(let i=0;i<9000;i++){ switch(i%4){ case 0: r+=1; break; default: r+=2; case 2: r+=3 } } return r } console.log(f()) })();
(function () { if(a=1,a)console.log(a) })();
(function () { var i=0; while(i++,i<5); console.log(i); for(var j=0;j++,j<5;); console.log(j); do j--; while(i--,j>0) console.log(i,j) })();
