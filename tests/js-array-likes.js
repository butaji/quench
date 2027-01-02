class S { #p=1; constructor(){ this[0]='a'; this[1]='b'; this.n=2 } get length(){ return this.n } set length(v){ this.n=v } }
const s=new S; console.log(Array.prototype.splice.call(s,0,s.length).join(), s.n, s[0]);
console.log([].slice.call(s).length, Array.prototype.indexOf.call({0:'x',length:1},'x'));
Array.prototype.push.call(s,'q'); console.log(s[0],s.n);
const it={get size(){ return 1}}; const q=[].slice.call(it); console.log(typeof q.push);
