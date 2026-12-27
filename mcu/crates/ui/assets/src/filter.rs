//! Ray-march the hollow, pleated filter and its two end caps. Both screen
//! sizes share the geometry. The small view needs coarser folds and rims.
use crate::image::{HEIGHT, Image, WIDTH, gray4};

const SAMPLES: usize = 4;
const HALF_HEIGHT: f64 = 0.78;
const RADIUS: f64 = 0.5;
type Point = [f64; 3];

fn offset(p: Point, dir: Point, t: f64) -> Point {
    std::array::from_fn(|i| p[i] + dir[i] * t)
}

fn unit(v: Point) -> Point {
    let length = dot(v, v).sqrt().max(1e-9);
    v.map(|c| c / length)
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// Signed distance to a rounded cylinder in radial and axial coordinates.
fn cylinder(r: f64, y: f64, radius: f64, half: f64, edge: f64) -> f64 {
    let a = r - radius + edge;
    let b = y.abs() - half + edge;
    (a.max(0.).powi(2) + b.max(0.).powi(2)).sqrt() + a.max(b).min(0.) - edge
}

struct Filter {
    pitch: f64,
    rim: f64,
}

impl Filter {
    fn distances(&self, [x, y, z]: Point) -> (f64, f64) {
        let r = (x * x + z * z).sqrt();
        let body = cylinder(r, y, RADIUS, HALF_HEIGHT - 0.05, 0.02).max(-cylinder(
            r,
            y - HALF_HEIGHT,
            RADIUS * 0.6,
            1.3,
            0.02,
        ));
        let end = y.abs() - (HALF_HEIGHT - 0.05);
        let rim = cylinder(r, end, RADIUS * 1.05, self.rim, 0.02).max(-cylinder(
            r,
            end,
            RADIUS * 0.6,
            0.2,
            0.01,
        ));
        (body, rim)
    }

    fn distance(&self, p: Point) -> f64 {
        let (body, rim) = self.distances(p);
        body.min(rim)
    }

    fn normal(&self, p: Point) -> Point {
        let gradient = std::array::from_fn(|i| {
            let mut hi = p;
            let mut lo = p;
            hi[i] += 0.001;
            lo[i] -= 0.001;
            self.distance(hi) - self.distance(lo)
        });
        unit(gradient)
    }

    fn shade(&self, p: Point, light: Point) -> u8 {
        let normal = self.normal(p);
        let start = offset(p, normal, 0.02);
        let mut shadow = 1f64;
        let mut travel = 0.02;
        for _ in 0..28 {
            let d = self.distance(offset(start, light, travel));
            shadow = shadow.min((9. * d / travel).clamp(0., 1.));
            travel += d.clamp(0.015, 0.2);
        }
        let ambient = (self.distance(offset(p, normal, 0.1)) / 0.1).clamp(0.25, 1.);
        let diffuse = dot(normal, light).clamp(0., 1.);
        let (body, rim) = self.distances(p);
        let pleat = (p[0].atan2(p[2]) * RADIUS / self.pitch).rem_euclid(1.);
        let albedo = if rim < body {
            1.
        } else if pleat < 0.4 {
            0.42
        } else {
            0.9
        };
        let brightness =
            albedo * (0.2 * ambient + 0.12 * normal[1].clamp(0., 1.) + 0.86 * diffuse * shadow);
        (brightness.clamp(0., 1.).powf(0.8) * 255.) as u8
    }

    fn render(self, zoom: f64, cx: f64, cy: f64) -> Image {
        let (sa, ca) = (-24f64).to_radians().sin_cos();
        let (se, ce) = 26f64.to_radians().sin_cos();
        let forward = [sa * ce, se, ca * ce];
        let right = [ca, 0., -sa];
        let up = [-sa * se, ce, -ca * se];
        let light = unit(std::array::from_fn(|i| {
            -0.55 * right[i] + 0.62 * up[i] + 0.6 * forward[i]
        }));
        let w = WIDTH * SAMPLES;
        let h = HEIGHT * SAMPLES;
        let frame = Image::from_fn(w, h, |x, y| {
            let u = ((x as f64 + 0.5) / w as f64 - 0.5) * WIDTH as f64 / zoom + cx;
            let v = (0.5 - (y as f64 + 0.5) / h as f64) * HEIGHT as f64 / zoom;
            let mut origin = std::array::from_fn(|i| right[i] * u + up[i] * v + forward[i] * 4.);
            origin[1] += cy;
            let mut t = 0.;
            for _ in 0..110 {
                t += self.distance(offset(origin, forward, -t)).min(0.4) * 0.85;
                if t >= 9. {
                    return 0;
                }
            }
            let p = offset(origin, forward, -t);
            if self.distance(p) < 0.01 {
                self.shade(p, light)
            } else {
                0
            }
        });
        // Raise midtones so the pleats remain visible in a bright room.
        let mut image = frame.reduce(SAMPLES);
        image.map(|v| (255. * (f64::from(gray4(v)) / 15.).powf(0.62)).round_ties_even() as u8);
        image
    }
}

pub fn large() -> Image {
    Filter {
        pitch: 0.055,
        rim: 0.05,
    }
    .render(46., 0.72, 0.)
}
pub fn small() -> Image {
    Filter {
        pitch: 0.11,
        rim: 0.08,
    }
    .render(24., 0., -0.5)
}
