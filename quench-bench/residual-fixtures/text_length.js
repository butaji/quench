var msg = "The quick brown fox é!";
var n = +process.argv[process.argv.length - 1], s = 0;
for (var i = 0; i < n; i++) s = (s + msg.length * i) | 0;
console.log("text_length", s, msg.length);
