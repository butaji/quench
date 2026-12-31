// One round is a row-major Gauss-Seidel sweep over 32 x 32 interior cells.
// A changing left boundary keeps the pressure field moving after warmup.
function grid(rounds) {
    var stride = 34, size = stride * stride;
    var pressure = new Array(size), source = new Array(size);
    var seed = rounds % 251;
    for (var i = 0; i < size; ++i) {
        pressure[i] = ((17 * i + seed) & 255) / 256;
        source[i] = ((31 * i + seed) & 255) / 32768;
    }
    for (var step = 0; step < rounds; ++step) {
        for (var y = 1; y < stride - 1; ++y) {
            var row = y * stride;
            var left = ((step ^ y) & 255) / 256;
            pressure[row] = left;
            for (var k = row + 1; k < row + stride - 1; ++k) {
                var neighbors = left + pressure[k + 1] + pressure[k - stride] + pressure[k + stride];
                left = (source[k] + neighbors) * 0.25;
                pressure[k] = left;
            }
        }
    }
    var sum = 0;
    for (i = 0; i < size; ++i) sum += pressure[i];
    return Math.floor(sum * 65536);
}
console.log(grid(+scriptArgs[1]));
