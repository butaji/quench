const assert = require('assert');
const strict = require('assert/strict');
for (const [alias, target] of [
  ['equal', 'strictEqual'], ['notEqual', 'notStrictEqual'],
  ['deepEqual', 'deepStrictEqual'], ['notDeepEqual', 'notDeepStrictEqual']
]) {
  assert.strictEqual(strict[alias], assert[target]);
  assert.strictEqual(strict[alias], strict[target]);
}
assert.strictEqual(strict, assert.strict);
strict.deepEqual({ value: 1 }, { value: 1 });
strict.notEqual(1, '1');
strict.notDeepEqual({ value: 1 }, { value: '1' });
assert.throws(() => strict.deepEqual({ value: 1 }, { value: '1' }), { code: 'ERR_ASSERTION' });
assert.throws(() => strict.notDeepEqual({ value: 1 }, { value: 1 }), { code: 'ERR_ASSERTION' });
assert.throws(() => strict.notEqual(1, 1), { code: 'ERR_ASSERTION' });
console.log('strict-assert-aliases: ok');
