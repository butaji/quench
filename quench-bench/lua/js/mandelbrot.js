function mandelbrot(N) {
  let sum = 0;
  const inv = 2.0 / N;
  for (let y = 0; y < N; y++) {
    const ci = y * inv - 1.0;
    let bits = 0;
    let bitnum = 0;
    for (let x = 0; x < N; x++) {
      const cr = x * inv - 1.5;
      let zr = 0.0, zi = 0.0;
      let tr = 0.0, ti = 0.0;
      let iter = 0;
      while (iter < 50 && tr + ti <= 4.0) {
        zi = 2.0 * zr * zi + ci;
        zr = tr - ti + cr;
        tr = zr * zr;
        ti = zi * zi;
        iter++;
      }
      bits = bits * 2;
      if (tr + ti <= 4.0) bits += 1;
      bitnum++;
      if (bitnum === 8) {
        sum += bits;
        bits = 0;
        bitnum = 0;
      } else if (x === N - 1) {
        bits = bits * (1 << (8 - bitnum));
        sum += bits;
        bits = 0;
        bitnum = 0;
      }
    }
  }
  return sum;
}

console.log(mandelbrot(250));
