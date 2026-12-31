function A(x){this.x = x;}
function B(x){this.x = x;}
A.prototype.f = function(){return this.x + 1;};
B.prototype.f = function(){return this.x - 1;};
function value(t) { return t.f(); }
var s = 0;
for(var i=0; i<200; i++) s+=value(i%2 ? new A(i) : new B(i));
console.log(s);
