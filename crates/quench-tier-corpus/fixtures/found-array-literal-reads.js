function reads(k) {
       var lit = [7, 5, 2];
       var mixed = [1.5, 5, 2];
       return lit[0] * 100 + lit[2] * 10 + mixed[0] + k;
     }
     function stores(n) {
       var a = new Array(3);
       a[0] = n;
       a[2] = 2;
       var s = "";
       for (var k = 0; k < 3; k++) s += (a[k] + k) + "," + (a[k] * 2) + "," + (a[k] + "x") + "," + (a[k] | 0) + ";";
       return s;
     }
     var bad = 0;
     for (var k = 0; k < 3000; k++) {
       if (reads(k) !== 721.5 + k) bad++;
       if (stores(3) !== "3,6,3x,3;NaN,NaN,undefinedx,0;4,4,2x,2;") bad++;
     }
     throw bad;
