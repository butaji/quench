const text = 'require("path")';
// require('path') in a comment must not create a global binding.
console.log(text, typeof globalThis.require, Object.prototype.hasOwnProperty.call(globalThis, 'require'));
