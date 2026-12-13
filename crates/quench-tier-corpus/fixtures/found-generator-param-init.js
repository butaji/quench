function* g(xs = [1, 2]) { for (let x of xs) yield x; }
     var s = 0; for (var k = 0; k < 40; k++) for (var v of g()) s += v; throw s;