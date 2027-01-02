{let t=x=>Object.prototype.toString.call(x); console.log([5,'a',true,undefined,null,[],{},()=>1,/a/,new Date(0),new Error('x'),new TypeError('x'),new Map,new Set,Symbol('a'),Math,JSON,Promise.resolve(1),new WeakMap,function*(){}(),class{}].map(t).join())}
{(function(){ console.log(Object.prototype.toString.call(arguments)) })(1)}
{class A{get [Symbol.toStringTag](){return 'AA'}} console.log(String(new A()), Object.prototype.toString.call(new A()), ''+{[Symbol.toStringTag]:'Q'})}
{console.log(Object.prototype.toString.call(new Uint8Array(1)),Object.prototype.toString.call(new ArrayBuffer(1)),Object.prototype.toString.call([][Symbol.iterator]()))}
{console.log(Object.prototype.toString.call(new Number(4)),Object.prototype.toString.call(new String('a')),Object.prototype.toString.call(new Boolean(true)))}
{let o={name_:1,f(){return 2}}; let g=Object.assign(function(){return 3},o); console.log(g(),g.f(),g.name_,Object.keys(g).join())}
{console.log(typeof new Number(4), new Number(4)+1, typeof Object(5), new String('ab').length, typeof new Boolean(false), new Number(3) instanceof Number, Object('a') instanceof String)}
{console.log((function(){return typeof arguments+arguments.length+Object.keys(arguments)+Array.isArray(arguments)+(Object.getPrototypeOf(arguments)===Object.prototype)+[...arguments]})(1,2))}
{(function(){console.log(Object.getPrototypeOf(arguments)===Object.prototype, arguments.hasOwnProperty('0'), typeof arguments.toString, arguments[Symbol.iterator]===Array.prototype[Symbol.iterator])})(1)}
{(function(){let r=[];for(const x of arguments)r.push(x);console.log(r.join(),Array.from(arguments).join(),Math.max(...arguments))})(1,5,3)}
{console.log(new String('ab').length, String(new Number(5))+new String('q')+new Boolean(false), JSON.stringify({a:new Number(4),b:new String('x')}), Object.keys(Object('ab')).length>=0, new Number(5).toFixed(2), new Number(7).valueOf()===7, +new Number(8))}
{let a=[1,2]; console.log(typeof a[Symbol.iterator])}
{function f(){let a=arguments; console.log(typeof a[Symbol.iterator], typeof a.hasOwnProperty)} f(1)}
{function f(){let a=arguments; console.log(typeof a.hasOwnProperty)} f(1)}
{function f(){let a=arguments; console.log(Object.getPrototypeOf(a)===Object.prototype)} f(1)}
{let p=function*(){}(); console.log(typeof p[Symbol.iterator])}
{let p=function*(){yield 4}(); for(const x of p)console.log(x)}
{function f(){return arguments} console.log([...f(4,5)].join())}
console.log(Boolean(false), [false].map(Boolean)[0], new Boolean(!1)+"");
