'use strict';
const object = { eval: 0, arguments: 0 };
object.eval ||= 1;
object.arguments ||= 2;
let count = 0;
count ||= 4;
if (object.eval !== 1 || object.arguments !== 2 || count !== 4) throw Error('valid strict assignment targets');
print(object.eval, object.arguments, count);
