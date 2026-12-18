'use strict';
// Drives napi_cxx.node (path in argv[2]) and prints one observation per line.
const addon = require(process.argv[2]);
const show = (label, value) => console.log(label, JSON.stringify(value));

show('keys', Object.keys(addon));
show('count-1', addon.count());
show('count-2', addon.count());
show('checked', addon.checked(7));
try {
  show('checked-negative', addon.checked(-3));
} catch (error) {
  show('checked-negative', [error.constructor.name, error.code, error.message]);
}
show('count-after-throw', addon.count());
show('thread-sum', addon.threadSum(1000));
show('thread-sum-zero', addon.threadSum(0));
show('alloc', addon.alloc(10000));
show('alloc-zero', addon.alloc(0));
try {
  addon.alloc('x');
} catch (error) {
  show('alloc-type-error', [error.constructor.name, error.message]);
}
show('count-3', addon.count());
