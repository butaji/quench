class Body {
  constructor(public x: number, public y: number, public z: number, public vx: number, public vy: number, public vz: number, public mass: number) {}
}

const PI = 3.141592653589793, SOLAR = 4 * PI * PI, YEAR = 365.24;

function system(): Body[] {
  return [
    new Body(0, 0, 0, 0, 0, 0, SOLAR),
    new Body(4.84143144246472090, -1.16032004402742839, -0.103622044471123109, 0.00166007664274403694 * YEAR, 0.00769901118419740425 * YEAR, -0.0000690460016972063023 * YEAR, 0.000954791938424326609 * SOLAR),
    new Body(8.34336671824457987, 4.12479856412430479, -0.403523417114321381, -0.00276742510726241164 * YEAR, 0.00499852801234917238 * YEAR, 0.0000230417297573763929 * YEAR, 0.000285885980666130812 * SOLAR),
    new Body(12.8943695621391310, -15.1111514016986312, -0.223307578892655734, 0.00296460137564761618 * YEAR, 0.00237847173959480950 * YEAR, -0.0000296589568540237556 * YEAR, 0.0000436624404335156298 * SOLAR),
    new Body(15.3796971148509165, -25.9193146099879641, 0.179258772950371181, 0.00268067772490389322 * YEAR, 0.00162824170038242295 * YEAR, -0.0000951592254519715870 * YEAR, 0.0000515138902046611451 * SOLAR),
  ];
}

function advance(bodies: Body[], dt: number): void {
  for (let i = 0; i < bodies.length; i++) {
    const a = bodies[i];
    let vx = a.vx, vy = a.vy, vz = a.vz;
    for (let j = i + 1; j < bodies.length; j++) {
      const b = bodies[j];
      const dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
      const d2 = dx * dx + dy * dy + dz * dz;
      const mag = dt / (d2 * Math.sqrt(d2));
      vx -= dx * b.mass * mag; vy -= dy * b.mass * mag; vz -= dz * b.mass * mag;
      b.vx += dx * a.mass * mag; b.vy += dy * a.mass * mag; b.vz += dz * a.mass * mag;
    }
    a.vx = vx; a.vy = vy; a.vz = vz;
    a.x += dt * vx; a.y += dt * vy; a.z += dt * vz;
  }
}

function energy(bodies: Body[]): number {
  let e: number = 0;
  for (let i = 0; i < bodies.length; i++) {
    const a = bodies[i];
    e += 0.5 * a.mass * (a.vx * a.vx + a.vy * a.vy + a.vz * a.vz);
    for (let j = i + 1; j < bodies.length; j++) {
      const b = bodies[j], dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
      e -= (a.mass * b.mass) / Math.sqrt(dx * dx + dy * dy + dz * dz);
    }
  }
  return e;
}

const bodies = system();
for (let i = 0; i < 120000; i++) advance(bodies, 0.01);
print(energy(bodies));
