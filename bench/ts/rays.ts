interface Vec { x: number; y: number; z: number }
interface Sphere { center: Vec; radius: number; shine: number }

function hit(s: Sphere, ox: number, oy: number, oz: number, dx: number, dy: number, dz: number): number {
  const c = s.center, px = ox - c.x, py = oy - c.y, pz = oz - c.z;
  const b = px * dx + py * dy + pz * dz;
  const d = b * b - (px * px + py * py + pz * pz - s.radius * s.radius);
  if (d < 0) return -1;
  const t = -b - Math.sqrt(d);
  return t > 0.0001 ? t : -1;
}

function shade(scene: Sphere[], x: number, y: number): number {
  const len = Math.sqrt(x * x + y * y + 1), dx = x / len, dy = y / len, dz = 1 / len;
  let near: number = 1e9, light: number = 0.1;
  for (let i = 0; i < scene.length; i++) {
    const s = scene[i], t = hit(s, 0, 0, -3, dx, dy, dz);
    if (t > 0 && t < near) {
      near = t;
      const nx = (dx * t - s.center.x) / s.radius, ny = (dy * t - s.center.y) / s.radius, nz = (dz * t - 3 - s.center.z) / s.radius;
      const lit = nx * 0.577 + ny * 0.577 - nz * 0.577;
      light = lit > 0 ? 0.1 + lit * s.shine : 0.1;
    }
  }
  return light;
}

function render(scene: Sphere[], size: number): number {
  let sum: number = 0;
  for (let j = 0; j < size; j++) for (let i = 0; i < size; i++) sum += shade(scene, (2 * i) / size - 1, (2 * j) / size - 1);
  return sum;
}

const scene: Sphere[] = [];
for (let k = 0; k < 6; k++) scene.push({ center: { x: k * 0.6 - 1.5, y: (k % 3) * 0.7 - 0.7, z: k * 0.3 }, radius: 0.5 + k * 0.05, shine: 0.9 - k * 0.1 });
print(render(scene, 600));
