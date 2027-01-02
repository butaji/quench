const path = require('path');
const cwd = path.resolve();
console.log(cwd.startsWith('/'), path.resolve('one', '..') === cwd);
console.log(path.resolve('/a', 'b', '..', 'c'));
console.log(path.resolve('one', '/a', '..', 'b'));
console.log(path.relative('/a/b', '/a/c/d'));
console.log(JSON.stringify(path.relative('/a/b', '/a/b')));
console.log(path.relative('a/b', 'a/c'));
console.log(path.relative('/', '/a/b'));
let deep = '/a'; for (let i = 0; i < 39; i++) deep += '/a';
console.log(path.relative(deep, '/b'));
try { path.resolve('a', 1); } catch (error) { console.log(error.name); }
try { path.relative('a', 1); } catch (error) { console.log(error.name); }
