// A constant array of different texts read at keys only the run knows: each element's string value is in its word.
function lengths(words) {
    var total = 0;
    for (var i = 0; i < words.length; i++) total += words[i].length;
    return total;
}
var words = ["alpha", "be", "gam"];
var line = "";
for (var i = 0; i < words.length; i++) line += words[i] + ";";
console.log(line + " " + lengths(words) + " " + lengths(["x", "yz"]));
