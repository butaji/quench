var n = 0; function inner(a) { for (var i = 0; i < 4; i++) {} a.forEach(function () { n++; throw 0; }); }
     for (var k = 0; k < 40; k++) { try { inner([1]); } catch (e) {} } throw n;