// The result object of a match has one remembered layout; own exec, own flags and changed results must behave as before.
const o=[];for(const [e,s] of [[/(\d+)-(?<n>x)?/,'a12-'],[/b/,'abc'],[/b/y,'abc'],[/b/gd,'abcb'],[/(z)|b/d,'ab']]){const m=s.match(e);o.push(JSON.stringify(m),m&&JSON.stringify(Object.getOwnPropertyDescriptors(m)),JSON.stringify(e.exec(s)),e.lastIndex);if(m){m.index=9;m.extra=1;delete m.input;o.push(Object.keys(m).join())}}
class R extends RegExp{exec(s){o.push('own');return super.exec(s)}} o.push('xb'.match(new R('b')).index);const r=/b/;r.lastIndex={valueOf(){o.push('li');return 0}};o.push('ab'.match(r).index);
Object.defineProperty(RegExp.prototype,'flags',{get(){o.push('fl');return ''},configurable:true});o.push('abb'.match(/b/g).length);console.log(o.join(' '));
