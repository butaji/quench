function f0(y, i) {
       var s = y.c;
       for (var j = 0; j < 2; j++) i = i + 1;
       return s;
     }
     var B = [{ v: 1 }, { a: 1, b: 2 }];
     var bad = 0;
     for (var k = 0; k < 3000; k++) {
       if (f0(B[k & 1], k) !== undefined) bad++;
     }
     throw bad;
