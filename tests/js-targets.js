// What may stand in front of a sign that writes.
(function(){let a=1,b=2;[a,b]=[b,a];console.log(a,b)})();
(function(){let a=1,b=2;if(a)[a,b]=[b,a];console.log(a,b)})();
(function(){let a=1,b=2;if(a){}[a,b]=[b,a];console.log(a,b)})();
(function(){let a=1,b=2;if(a){};if(a);[a,b]=[b,a];console.log(a,b)})();
(function(){let a=1,b=2;a&&([a,b]=[b,a]);console.log(a,b)})();
(function(){let a=1,b=2;(a)=3;console.log(a,b)})();
(function(){let a=1,b=2;(a)+=3;(a)++;console.log(a,b)})();
(function(){var tt;(tt=function(){return 1}).x=2;console.log(tt.x)})();
(function(){var tt,x=3;(tt||(tt={})).x=2;x&&(tt=5),console.log(tt)})();
(function(){var tt,x=3;for(tt=0,x=1;x<3;x++)tt+=x;console.log(tt);do tt--;while(tt);console.log(tt)})();
(function(){var tt,x=3;switch(x){case 3:tt=4}console.log(tt);l:tt=3})();
(function(){let a=1;const f=()=>a;(a)=3;console.log(f());(a)++;console.log(f(),++(a));(a)=9;console.log(a)})();
(function(){var z;(z)=3;console.log(z);function g(){(z)+=1}g();console.log(z)})();
(function(){let a=[1],b=()=>a;b()[0]=7;console.log(a[0]);{}[a[0]]=[8];console.log(a[0])})();
(function(){let a,f;(f)=function(){};console.log(f.name,typeof (f),(f)());(a)||(a)||((a)=4);console.log((a),-(a))})();
(function(){"use strict";var r={};r.eval=function(){};var o={f(){arguments[0]=this;arguments.x=this;return arguments[0]===o}};console.log(o.f(1))})();
