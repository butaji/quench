const PI = 3.141592653589793;
const SOLAR_MASS = 4 * PI * PI;
const DAYS_PER_YEAR = 365.24;

function Body(x, y, z, vx, vy, vz, mass) {
  this.x = x;
  this.y = y;
  this.z = z;
  this.vx = vx;
  this.vy = vy;
  this.vz = vz;
  this.mass = mass;
}

const bodies = [
  new Body(0, 0, 0, 0, 0, 0, SOLAR_MASS),
  new Body(
    4.84143144246472090e+00, -1.16032004402742839e+00, -1.03622044471123109e-01,
    1.66007664274403694e-03 * DAYS_PER_YEAR, 7.69901118419740425e-03 * DAYS_PER_YEAR,
    -6.90460016972063023e-05 * DAYS_PER_YEAR, 9.54791938424326609e-04 * SOLAR_MASS
  ),
  new Body(
    8.34336671824457987e+00, 4.12479856412430479e+00, -4.03523417114321381e-01,
    -2.76742510726862411e-03 * DAYS_PER_YEAR, 4.99852801234917238e-03 * DAYS_PER_YEAR,
    2.30417297573763929e-05 * DAYS_PER_YEAR, 2.85885980666130812e-04 * SOLAR_MASS
  ),
  new Body(
    1.28943695621391310e+01, -1.51111514016986312e+01, -2.23307578892655734e-01,
    2.96460137564761618e-03 * DAYS_PER_YEAR, 2.37847173959480950e-03 * DAYS_PER_YEAR,
    -2.96589568540237556e-05 * DAYS_PER_YEAR, 4.36624404335156298e-05 * SOLAR_MASS
  ),
  new Body(
    1.53796971148509165e+01, -2.59193146099879641e+01, 1.79258772950371181e-01,
    2.68067772490389322e-03 * DAYS_PER_YEAR, 1.62824170038242295e-03 * DAYS_PER_YEAR,
    -9.51592254519715870e-05 * DAYS_PER_YEAR, 5.15138902046611451e-05 * SOLAR_MASS
  ),
];

function offsetMomentum(bodies) {
  let px = 0, py = 0, pz = 0;
  for (let i = 0; i < bodies.length; i++) {
    const b = bodies[i];
    px += b.vx * b.mass;
    py += b.vy * b.mass;
    pz += b.vz * b.mass;
  }
  const sun = bodies[0];
  sun.vx = -px / SOLAR_MASS;
  sun.vy = -py / SOLAR_MASS;
  sun.vz = -pz / SOLAR_MASS;
}

function energy(bodies) {
  let e = 0;
  const n = bodies.length;
  for (let i = 0; i < n; i++) {
    const bi = bodies[i];
    e += 0.5 * bi.mass * (bi.vx * bi.vx + bi.vy * bi.vy + bi.vz * bi.vz);
    for (let j = i + 1; j < n; j++) {
      const bj = bodies[j];
      const dx = bi.x - bj.x;
      const dy = bi.y - bj.y;
      const dz = bi.z - bj.z;
      const dist = Math.sqrt(dx * dx + dy * dy + dz * dz);
      e -= (bi.mass * bj.mass) / dist;
    }
  }
  return e;
}

function advance(bodies, n, dt) {
  const len = bodies.length;
  for (let step = 0; step < n; step++) {
    for (let i = 0; i < len; i++) {
      const bi = bodies[i];
      const bix = bi.x, biy = bi.y, biz = bi.z, bim = bi.mass;
      let vx = bi.vx, vy = bi.vy, vz = bi.vz;
      for (let j = i + 1; j < len; j++) {
        const bj = bodies[j];
        const dx = bix - bj.x;
        const dy = biy - bj.y;
        const dz = biz - bj.z;
        const d2 = dx * dx + dy * dy + dz * dz;
        const mag = dt / (d2 * Math.sqrt(d2));
        const bjm = bj.mass * mag;
        vx -= dx * bjm;
        vy -= dy * bjm;
        vz -= dz * bjm;
        const bimMag = bim * mag;
        bj.vx += dx * bimMag;
        bj.vy += dy * bimMag;
        bj.vz += dz * bimMag;
      }
      bi.vx = vx;
      bi.vy = vy;
      bi.vz = vz;
    }
    for (let i = 0; i < len; i++) {
      const bi = bodies[i];
      bi.x += dt * bi.vx;
      bi.y += dt * bi.vy;
      bi.z += dt * bi.vz;
    }
  }
}

offsetMomentum(bodies);
console.log(energy(bodies).toFixed(9));
advance(bodies, 200000, 0.01);
console.log(energy(bodies).toFixed(9));
