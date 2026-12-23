interface Spring { stiffness: number; damping: number; mass: number; rest: number }

function settle(s: Spring, start: number, dt: number, steps: number): number {
  let x = start, v: number = 0, work: number = 0;
  for (let i = 0; i < steps; i++) {
    const ax = (-s.stiffness * (x - s.rest) - s.damping * v) / s.mass;
    const mx = x + 0.5 * dt * v, mv = v + 0.5 * dt * ax;
    const am = (-s.stiffness * (mx - s.rest) - s.damping * mv) / s.mass;
    x += dt * mv;
    v += dt * am;
    work += s.damping * v * v * dt;
  }
  return x + v + work;
}

let total = 0;
for (let k = 1; k <= 60; k++) total += settle({ stiffness: 40 + k, damping: 0.4, mass: 1.5, rest: 0.25 }, 2, 0.001, 50000);
print(total);
