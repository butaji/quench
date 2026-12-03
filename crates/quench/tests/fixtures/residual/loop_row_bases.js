// navier-stokes' lin_solve inner loop: each row base is stepped with the counter (`++currentRow`, `++lastRow`).
function lin_solve(x, x0, a, invC, width, height, rowSize, iterations) {
    for (var k = 0; k < iterations; k++) {
        for (var j = 1; j <= height; j++) {
            var lastRow = (j - 1) * rowSize;
            var currentRow = j * rowSize;
            var nextRow = (j + 1) * rowSize;
            var lastX = x[currentRow];
            ++currentRow;
            for (var i = 1; i <= width; i++)
                lastX = x[currentRow] = (x0[currentRow] + a * (lastX + x[++currentRow] + x[++lastRow] + x[++nextRow])) * invC;
        }
    }
}
var n = 34;
var x = new Array(n * n), x0 = new Array(n * n);
for (var q = 0; q < n * n; q++) { x[q] = 0; x0[q] = 1; }
lin_solve(x, x0, 0.1, 0.5, 32, 32, 34, 2);
console.log(x[35]);
