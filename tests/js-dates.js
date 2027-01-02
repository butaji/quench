(function () {
const d=new Date(0); console.log(d+"",d.getTime(),d.toISOString(),typeof Date(),typeof Date.now(),d.getFullYear(),+d,d-5,`${d}`)
})();
(function () {
const d=new Date(2024,1,29,13,5,9,77); console.log(d.toISOString(),d.getDay(),d.getMonth(),d.getDate(),d.getHours(),d.getMinutes(),d.getSeconds(),d.getMilliseconds(),d.getTimezoneOffset(),d.getUTCDay(),d.getUTCHours()); d.setMonth(12); console.log(d.toISOString()); d.setFullYear(2023,0,31); d.setDate(32); d.setHours(25,61); console.log(d.toString(),d.valueOf()); d.setMilliseconds(-1); console.log(d.toJSON())
})();
(function () {
for(const s of ['2020-01-02','2020-01-02T03:04:05Z','2020-01-02T03:04:05.678+02:00','2020-01','Dec 25, 1995 13:30 PST','25 December 1995','12/25/1995','1/2/99 4:05:06 PM','Sat, 01 Jan 2000 08:00:00 GMT','Sat Jan 01 2000 08:00:00 GMT+0430 (X)','nonsense','','2020-13-01','2020-02-30','Jan 1 2007 1:11:11','2007/3/4 5:06','1','+012345-01-01','Tue Mar 01 2011']) console.log(s,new Date(s).getTime())
})();
(function () {
console.log(new Date(NaN)+"",new Date('x').getTime(),isNaN(new Date(8.64e15+1)),new Date(8.64e15).toISOString(),new Date(-62198755200000).toISOString(),new Date(-1).toUTCString()); try{ new Date(NaN).toISOString() }catch(e){ console.log(e instanceof RangeError,e.message,e.name) }
})();
(function () {
console.log(Date.UTC(99,5),Date.UTC(2020),Date.UTC(2020,0,1,2,3,4,5),Date.parse('2000-01-01'),new Date(99,0).getFullYear(),new Date(2020,0)<new Date(2020,1),new Date(5)==5,new Date(5)=='x')
})();
(function () {
const a=new Date(1e12),b=new Date(a); console.log(b.getTime(),a===b,b instanceof Date,a.toLocaleString(),a.toLocaleDateString(),a.toLocaleTimeString(),a.toDateString(),a.toTimeString(),a.getYear(),Object.keys(a).length)
})();
(function () {
class X extends Date{ next(){ return new X(this.getTime()+864e5) } } const x=new X(0).next(); console.log(x.toISOString(),x instanceof X,x.constructor===X)
})();
(function () {
Date.prototype.fmt=function(){ return this.getFullYear()+'-'+(this.getMonth()+1) }; console.log(new Date(0).fmt()); let y=0; for(let i=0;i<500;i++){ const d=new Date(2000,0,i); y+=d.getDate()+d.getMonth() } console.log(y)
})();
(function () {
const o={[Symbol.toPrimitive](h){ return h==='number'?7:h==='string'?'s':'d' }}; console.log(+o,`${o}`,o+'',o+1,o==='d',o=='d',o*2)
})();
(function () {
try{ 'a'.repeat(-1) }catch(e){ console.log(e instanceof RangeError,e instanceof Error,e.name,e+'',e.constructor===RangeError) } const u=new URIError('q'); console.log(u.message,u.name,u instanceof URIError,RangeError('z').message); class Y extends RangeError{ constructor(){ super('yy'); this.k=1 } } const q=new Y; console.log(q.message,q.k,q instanceof Y,q instanceof RangeError)
})();
(function () {
const o={valueOf(){return 1},toString(){return "s"}}; function f(x){return `<${x}|${x}>`} console.log(f(o),f(1),f("q"),f(null),f([1,[2]]),f(1.5),f({}),o+"")
})();
(function () {
const p=performance.now(); console.log(p>=0,p<5000,performance.now()>=p,typeof performance.timeOrigin)
})();
(function () {
console.log(escape('a b+c/%'),unescape('a%20b%2Bc%u0041'),escape("~!@#$^&*()_+|"));console.log(unescape(escape('x y&z')))
})();
