console.log(1);
var receiver = { length: 2 };
Array.prototype.push.call(receiver, 4, 5);
console.log(receiver.length, receiver[2], receiver[3]);
