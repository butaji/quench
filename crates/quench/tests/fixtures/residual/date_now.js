// Date.now() and a Date's time value: the clock edge, read where the program reads it.
var start = Date.now();
var date = new Date();
var time = date.getTime();
var sum = 0;
for (var i = 0; i < 1000; i++) sum += i;
var elapsed = Date.now() - start;
console.log(sum, elapsed >= 0, time === date.valueOf(), typeof Date.now, time >= start);
