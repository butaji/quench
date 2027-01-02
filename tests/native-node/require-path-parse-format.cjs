const path = require('path');
for (const value of ['', 'foo', 'foo.txt', '.x', '..', '...', '/', '/foo', '/foo/bar.txt', 'foo//bar', '/foo/', './foo/']) {
  console.log(JSON.stringify(path.parse(value)));
}
console.log(path.format({ root: '/', name: 'foo', ext: '.js' }));
console.log(path.format({ dir: '/a', root: '/', base: 'b.txt', name: 'ignored', ext: '.x' }));
console.log(path.format({ dir: '', root: '/', name: 'foo', ext: '.js' }));
console.log(path.format({ name: 'foo', ext: '.js' }));
console.log(Object.getPrototypeOf(path.parse('x')) === Object.prototype);
for (const value of ['foo.', 'a..', '.foo.']) console.log(JSON.stringify(path.parse(value)));
console.log(path.format({ dir: 'a', root: '/', name: 'b', ext: '.txt' }));
try { path.format(null); } catch (error) { console.log(error.name); }
try { path.parse(5); } catch (error) { console.log(error.name); }
const reads = [];
const object = { get dir() { reads.push('dir'); return '/a'; }, get root() { reads.push('root'); return '/'; }, get base() { reads.push('base'); return 'b'; }, get name() { reads.push('name'); return 'n'; }, get ext() { reads.push('ext'); return '.x'; } };
console.log(path.format(object), reads.join(','));
