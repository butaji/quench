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
// A call's result that is used again in every round of a loop, while lists are made and moved.
function Cell(head, tail) { this.head = head; this.tail = tail; }
function upTo(n) { var r = null; for (var i = 0; i < n; i++) r = new Cell(i, r); return r; }
function turned(l) { var r = null; while (l !== null) { r = new Cell(l.head, r); l = l.tail; } return r; }
function turnedOften(n) { var l = upTo(n), k = []; for (var i = 0; i < 400; i++) k.push(turned(l)); return k; }
(function () { var s = 0, l = turnedOften(600)[9]; while (l !== null) { s += l.head; l = l.tail; } console.log(s); })();
// A constant text that is searched: where it stands moves with the finished file.
(function () { var t = '"ab"cd"efg"', o = []; for (var i = 0; i < 12; i++) o.push(t.indexOf('"', i)); console.log(o.join(" ")); })();
