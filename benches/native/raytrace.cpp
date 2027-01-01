/*
 * Copyright 2013 the V8 project authors. All rights reserved.
 * Original ray tracer by Adam Burmister, from the V8 7.0.276.38 RayTrace
 * benchmark. The JavaScript suite carries the V8 BSD license and the
 * Prototype 1.5.0 MIT-style notice; this file is a C++ workload adaptation.
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions are
 * met:
 *
 *     * Redistributions of source code must retain the above copyright
 *       notice, this list of conditions and the following disclaimer.
 *     * Redistributions in binary form must reproduce the above copyright
 *       notice, this list of conditions and the following disclaimer in the
 *       documentation and/or other materials provided with the distribution.
 *     * Neither the name of Google Inc. nor the names of its contributors may
 *       be used to endorse or promote products derived from this software
 *       without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
 * "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
 * TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
 * PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR
 * CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
 * EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
 * PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS;
 * OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
 * WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR
 * OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
 * ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
 */
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

namespace {
struct Vec {
    double x, y, z;
    Vec add(const Vec &w) const { return {w.x + x, w.y + y, w.z + z}; }
    Vec sub(const Vec &w) const { return {x - w.x, y - w.y, z - w.z}; }
    Vec scale(double k) const { return {x * k, y * k, z * k}; }
    double dot(const Vec &w) const { return x * w.x + y * w.y + z * w.z; }
    Vec cross(const Vec &w) const { return {-z * w.y + y * w.z, z * w.x - x * w.z, -y * w.x + x * w.y}; }
    Vec normalize() const {
        const double m = std::sqrt(x * x + y * y + z * z);
        return {x / m, y / m, z / m};
    }
};

struct Color {
    double r, g, b;
    Color add(const Color &c) const { return {r + c.r, g + c.g, b + c.b}; }
    Color add_scalar(double n) const { return {r + n, g + n, b + n}; }
    Color mul(const Color &c) const { return {r * c.r, g * c.g, b * c.b}; }
    Color scale(double n) const { return {r * n, g * n, b * n}; }
    void limit() {
        r = r > 0 ? (r > 1 ? 1 : r) : 0;
        g = g > 0 ? (g > 1 ? 1 : g) : 0;
        b = b > 0 ? (b > 1 ? 1 : b) : 0;
    }
    int brightness() const {
        const int red = static_cast<int>(std::floor(r * 255));
        const int green = static_cast<int>(std::floor(g * 255));
        const int blue = static_cast<int>(std::floor(b * 255));
        return (red * 77 + green * 150 + blue * 29) >> 8;
    }
};

struct Material {
    Color even{}, odd{};
    double reflection = 0, transparency = 0, gloss = 0, density = 0;
    bool checker = false;
    Color get_color(double u, double v) const {
        if (!checker) return even;
        auto wrap = [](double t) {
            t = std::fmod(t, 2.0);
            if (t < -1) t += 2;
            if (t >= 1) t -= 2;
            return t;
        };
        return wrap(u * density) * wrap(v * density) < 0 ? even : odd;
    }
};

struct Ray { Vec position, direction; };
struct Shape {
    enum Kind { Sphere, Plane } kind;
    Vec position;
    double radius_or_d;
    Material material;
};
struct Hit {
    bool is_hit = false;
    const Shape *shape = nullptr;
    Vec position{}, normal{};
    Color color{};
    double distance = 0;
};
struct Light { Vec position; Color color; };

struct Scene {
    Vec camera_position{0, 0, -15};
    Vec look_at{-0.2, 0, 5};
    Vec up{0, 1, 0};
    Vec equator{}, screen{};
    Color background{0.5, 0.5, 0.5};
    double ambience = 0.4;
    std::vector<Shape> shapes;
    std::vector<Light> lights;
    Scene() {
        equator = look_at.normalize().cross(up);
        screen = camera_position.add(look_at);
        Material solid0{{0, 0.5, 0.5}, {}, 0.3, 0, 2.0, 0, false};
        Material solid1{{0.9, 0.9, 0.9}, {}, 0.1, 0, 1.5, 0, false};
        Material chess{{1, 1, 1}, {0, 0, 0}, 0.2, 0, 1.0, 0.7, true};
        // Shape and light order matches renderScene in raytrace.js.
        shapes.push_back({Shape::Plane, Vec{0.1, 0.9, -0.5}.normalize(), 1.2, chess});
        shapes.push_back({Shape::Sphere, {-1.5, 1.5, 2}, 1.5, solid0});
        shapes.push_back({Shape::Sphere, {1, 0.25, 1}, 0.5, solid1});
        lights.push_back({{5, 10, -1}, {0.8, 0.8, 0.8}});
        lights.push_back({{-3, 5, -15}, {0.8, 0.8, 0.8}});
    }
    Ray get_ray(double vx, double vy) const {
        Vec pos = screen.sub(equator.scale(vx).sub(up.scale(vy)));
        pos.y = pos.y * -1;
        const Vec dir = pos.sub(camera_position).normalize();
        return {pos, dir};
    }
};

Hit intersect(const Shape &shape, const Ray &ray) {
    Hit info;
    if (shape.kind == Shape::Sphere) {
        const Vec dst = ray.position.sub(shape.position);
        const double b = dst.dot(ray.direction);
        const double c = dst.dot(dst) - shape.radius_or_d * shape.radius_or_d;
        const double discriminant = b * b - c;
        if (discriminant > 0) {
            info.is_hit = true;
            info.shape = &shape;
            info.distance = -b - std::sqrt(discriminant);
            info.position = ray.position.add(ray.direction.scale(info.distance));
            info.normal = info.position.sub(shape.position).normalize();
            info.color = shape.material.get_color(0, 0);
        }
    } else {
        const double vd = shape.position.dot(ray.direction);
        if (vd == 0) return info;
        const double t = -(shape.position.dot(ray.position) + shape.radius_or_d) / vd;
        if (t <= 0) return info;
        info.shape = &shape;
        info.is_hit = true;
        info.position = ray.position.add(ray.direction.scale(t));
        info.normal = shape.position;
        info.distance = t;
        const Vec vu{shape.position.y, shape.position.z, -shape.position.x};
        const Vec vv = vu.cross(shape.position);
        info.color = shape.material.get_color(info.position.dot(vu), info.position.dot(vv));
    }
    return info;
}

Hit test_intersection(const Ray &ray, const Scene &scene, const Shape *exclude) {
    Hit best;
    best.distance = 2000;
    int hits = 0;
    for (const Shape &shape : scene.shapes) {
        if (&shape != exclude) {
            Hit info = intersect(shape, ray);
            if (info.is_hit && info.distance >= 0 && info.distance < best.distance) {
                best = info;
                ++hits;
            }
        }
    }
    (void)hits;
    return best;
}

Ray reflection_ray(const Vec &p, const Vec &n, const Vec &v) {
    const double c1 = -n.dot(v);
    const Vec r1 = n.scale(2 * c1).add(v);
    return {p, r1};
}

Color ray_trace(const Hit &info, const Ray &ray, const Scene &scene, int depth) {
    Color color = info.color.scale(scene.ambience);
    const double shininess = std::pow(10, info.shape->material.gloss + 1);
    for (const Light &light : scene.lights) {
        const Vec v = light.position.sub(info.position).normalize();
        const double l = v.dot(info.normal);
        if (l > 0) color = color.add(info.color.mul(light.color.scale(l)));
        if (depth <= 2 && info.shape->material.reflection > 0) {
            const Ray reflected = reflection_ray(info.position, info.normal, ray.direction);
            Hit refl = test_intersection(reflected, scene, info.shape);
            Color refl_color = (refl.is_hit && refl.distance > 0)
                ? ray_trace(refl, reflected, scene, depth + 1) : scene.background;
            color = color.scale(1 - info.shape->material.reflection).add(
                refl_color.scale(info.shape->material.reflection));
        }
        Hit shadow_info;
        const Ray shadow_ray{info.position, v};
        shadow_info = test_intersection(shadow_ray, scene, info.shape);
        if (shadow_info.is_hit && shadow_info.shape != info.shape) {
            const Color va = color.scale(0.5);
            const double db = 0.5 * std::pow(shadow_info.shape->material.transparency, 0.5);
            color = va.add_scalar(db);
        }
        if (!shadow_info.is_hit && info.shape->material.gloss > 0) {
            const Vec lv = info.shape->position.sub(light.position).normalize();
            const Vec e = scene.camera_position.sub(info.shape->position).normalize();
            const Vec h = e.sub(lv).normalize();
            const double gloss_weight = std::pow(std::max(info.normal.dot(h), 0.0), shininess);
            color = light.color.scale(gloss_weight).add(color);
        }
    }
    color.limit();
    return color;
}

Color get_pixel_color(const Ray &ray, const Scene &scene) {
    const Hit info = test_intersection(ray, scene, nullptr);
    return info.is_hit ? ray_trace(info, ray, scene, 0) : scene.background;
}

int render_scene() {
    const Scene scene;
    int check_number = 0;
    for (int y = 0; y < 20; ++y) {
        for (int x = 0; x < 20; ++x) {
            const double yp = y * 1.0 / 20 * 2 - 1;
            const double xp = x * 1.0 / 20 * 2 - 1;
            const Color color = get_pixel_color(scene.get_ray(xp, yp), scene);
            // The browser benchmark computes every pixel even though only the
            // diagonal brightness enters its checkNumber. Keep those values
            // observable to the native compiler too.
            asm volatile("" : : "g"(color.r), "g"(color.g), "g"(color.b) : "memory");
            if (x == y) check_number += color.brightness();
        }
    }
    return check_number;
}
} // namespace

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    if (std::strcmp(argv[1], "0") == 0) return 0;
    if (std::strcmp(argv[1], "1") == 0) {
        if (render_scene() != 2321) {
            std::fputs("RayTrace checksum mismatch\n", stderr);
            return 1;
        }
        std::puts("RayTrace 1");
        return 0;
    }
    return 2;
}
