var ONE=1.5, O={a:2}, S="ab", C=0, D=5;
function g(x){ return x+ONE+O.a+D }
function h(n){ var s=0; for (var i=0;i<n;i++){ s+=g(i); C=C+1; if (S=="ab") s+=1 } return s }
console.log(h(100000),C); ONE=2; console.log(h(1000)); O={b:1,a:7}; console.log(h(1000)); S=3; D="x"; console.log(h(3)); D=1; S="ab";console.log(h(100000),C);
