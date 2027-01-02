// `__proto__`, and small members of the library that large programs use.
function A() { } A.prototype = { f() { return 1; } };
function B() { } B.prototype = { g() { return 2; } }; B.prototype.__proto__ = A.prototype;
{ let b = new B(); console.log(b.f(), b.g(), b.__proto__ === B.prototype, b.__proto__.__proto__ === A.prototype, String(Object.keys(b.__proto__))); }
{ let o = { a: 1, __proto__: { b: 2 } }; console.log(o.b, String(Object.keys(o)), o.__proto__.b); for (let k in o) console.log(k); }
console.log(({}).__proto__ === Object.prototype, [].__proto__ === Array.prototype, (5).__proto__ === Number.prototype, 'x'.__proto__ === String.prototype);
{ let o = {}; o.__proto__ = 5; console.log(o.__proto__ === Object.prototype, String(o)); o.__proto__ = null; console.log(Object.getPrototypeOf(o), o.__proto__, o.toString); }
{ let o = {}; console.log(String(o.__proto__)); o.__proto__ = { q: 4 }; console.log(o.q); }
console.assert(1 < 2, 'never said'); console.info('said', 1); console.debug('too');
console.log(typeof RegExp.escape === "undefined" || RegExp.escape("foo.b$1(a|b)-\n\v\u2028\u00a0é/1'`") === "\\x66oo\\.b\\$1\\(a\\|b\\)\\x2d\\n\\v\\u2028\\xa0é\\/1\\x27\\x60");
