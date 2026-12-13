function leaf(n, r) { for (var o = 0; o < r.length; o++) n.push(r[o]); return true; }
     var bad = 0;
     for (var k = 0; k < 3000; k++) {
       var out = { a: [], push: function (x) { this.a.push(x); return true; } };
       leaf(out, ['a', 'b', 'c', 'd']);
       if (out.a.join(',') !== 'a,b,c,d') bad++;
     }
     throw bad;