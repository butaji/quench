// forms: Specialized, Compiled, CompiledLanes
// `String.prototype.replace(...).length` whose string nothing else reads takes the replacement's
// length in the lane (`regexp_calls`): the interpreter's values over ASCII and non-ASCII
// subjects, a literal and a `$` template, a match and none.
(function(){
      var inputs = ["abcabc", "xyz", "héllo wörld", "aaaa"];
      var total = 0;
      for (var i = 0; i < 3000; i++) {
        var s = inputs[i & 3];
        total = (total + s.replace(/a/g, "xy").length + s.replace(/zz/, "q").length
          + s.replace(/b/, "$&$&").length + s.replace(/l/g, "éé").length) | 0;
      }
      print(total);
})();
// expect: 79500
