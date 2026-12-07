// RegExp literals' exec (nothing reads what it answers) and replace by a text, global and not, of ASCII subjects.
var trim = /^\s*|\s*$/g;
var spaces = /^[\s\xa0]+|[\s\xa0]+$/g;
var hash = /\#/g;
var first = /b+/;
var anchored = /^ba/;
var inputs = ["  hello world  ", "a.b.c#d#", "", "   ", "abbbc", "x\t y", "bad"];
var out = [];
for (var i = 0; i < inputs.length; i++) {
    var s = inputs[i];
    anchored.exec(s);
    out.push("[" + s.replace(trim, '') + "|" + s.replace(spaces, '') + "|" + s.replace(hash, '') + "|" +
        s.replace(first, '-') + "|" + s.replace(/[aeiou]/g, '') + "]");
}
console.log(out.join(""));
