// A subject past ASCII fails the matcher's check: the run starts again as the engine's and prints what Node prints.
var vowels = /[aeiou]/g;
var words = ["plain", "café au lait"];
var out = [];
for (var i = 0; i < words.length; i++) out.push(words[i].replace(vowels, ''));
console.log(out.join("|"));
