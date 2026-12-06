function Field(n) {
    var cells = new Array(n);
    for (var i = 0; i < n; i++) cells[i] = i - 2;
    function scale(a, c) {
        var inv = 1 / c;
        var total = 0;
        for (var i = 0; i < n; i++) total += a * (cells[i] * 0.5) * inv;
        if (a === 0 && c === 1) return -1;
        return total;
    }
    function signs(a) {
        var zero = 0;
        for (var i = 0; i < n; i++) zero = a * (cells[2] * -1);
        var nan = a * (cells[2] / cells[2]);
        return 1 / zero + (nan !== nan ? 1 : 0);
    }
    this.run = function (k) {
        console.log(scale(1, 4));
        console.log(scale(0, 1));
        console.log(scale(k, 2));
        console.log(signs(1));
        console.log(signs(k));
    };
}
var field = new Field(process.argv.length > 2 ? 9 : 8);
field.run(3);
field.run(-1);
