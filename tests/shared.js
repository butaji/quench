// A small file whose list is shared with the finished program: its notes are no part of its length.
var V=[0,1]; for (var r = 0; r < 4; r++) console.log(V[r%2]);

// The same two parts joined again give the text made before. Collections and other texts in between change nothing.
function joinedAgain() {
  var kept = [], junk, bad = 0;
  for (var i = 0; i < 40000; i++) {
    var tag = String(i >> 3) + "." + (i >> 5), t = "text for " + tag + " in place";
    junk = { a: i, b: [i, t], c: t + i };
    if (t !== ["text for ", tag, " in place"].join("")) bad++;
    if (junk.c.length !== t.length + String(i).length) bad++;
    if (i % 997 === 0) kept.push([tag, t]);
  }
  for (var k = 0; k < kept.length; k++) if (kept[k][1] !== ["text for ", kept[k][0], " in place"].join("")) bad++;
  return kept.length + " kept, " + bad + " wrong";
}
console.log(joinedAgain());
// Part of a text joined, and a join with nothing.
(function () { var s = "abcdefghijklmnopqrstuvwxyz", o = []; for (var i = 0; i < 27; i += 3) o.push(("<" + s.substring(0, i)) + ("" + s.substring(i, i + 2)) + (s.substring(0, i) + "")); console.log(o.join(" ")); })();
