const resolve = require.resolve;
console.log(typeof resolve, resolve === require.resolve);
console.log(resolve('path'), resolve('node:path'));
for (const spec of [1, 'quench-native-no-such-module']) {
  try { resolve(spec); } catch (error) { console.log(error.name, error.code); }
}
try { resolve(); } catch (error) { console.log(error.name, error.code); }
