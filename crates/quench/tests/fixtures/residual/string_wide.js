// Strings past ASCII: length, charCodeAt, substring and the matchers count UTF-16 units of their UTF-8 bytes.
var inputs = ["café au lait", "x‰y—z", "plain", "¤¤", "a😀b"];
var out = [];
for (var i = 0; i < inputs.length; i++) {
    var s = inputs[i];
    var n = s.length;
    var code = s.charCodeAt(n - 1) + s.charCodeAt(0);
    var cut = s.substring(1, n - 1);
    /‰/g.exec(s);
    s.split(/y/);
    out.push(n + ":" + code + ":" + cut + ":" + s.replace(/[a-z]/g, '') + ":" + s.replace(/é|—/, '-'));
}
console.log(out.join("|"));
