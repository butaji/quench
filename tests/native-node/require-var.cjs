var require;
console.log('bare var', typeof require);
var require = 12;
console.log('initialized var', require);
require = 13;
console.log('assignment', require);
