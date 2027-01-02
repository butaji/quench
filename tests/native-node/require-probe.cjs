const hadGlobal = Object.prototype.hasOwnProperty.call(globalThis, 'require');
const path = require('path');
const nodePath = require('node:path');
console.log('alias', path === nodePath, path === require('path'));
path.extra = 17;
console.log('mutation', require('node:path').extra);
console.log('direct eval', eval('typeof require'), eval('require') === require);
console.log('indirect eval', (0, eval)('typeof require'));
const escaped = requ\u0069re;
console.log('escaped', escaped === require);
for (const spec of ['missing-one', 'missing-two']) {
  try { require(spec); } catch (e) { console.log('error', e.name, e.code); }
}
try { require(1); } catch (e) { console.log('invalid', e.name, e.code); }
console.log('global', hadGlobal, Object.prototype.hasOwnProperty.call(globalThis, 'require'));
