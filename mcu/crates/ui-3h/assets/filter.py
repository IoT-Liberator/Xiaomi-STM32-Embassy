"""The filter picture: a pleated cylinder, ray-marched at 4x into 128x96."""
import numpy as np
from PIL import Image

SS = 4


def length(*c):
    return np.sqrt(sum(x * x for x in c))


def cylinder(p, radius, half, edge):
    a = length(p[0], p[2]) - radius + edge
    b = np.abs(p[1]) - half + edge
    return length(np.maximum(a, 0), np.maximum(b, 0)) + np.minimum(np.maximum(a, b), 0) - edge


def at(p, y):
    return [p[0], p[1] - y, p[2]]


def render(parts, az, el, zoom, cx, cy):
    """parts: (signed distance, brightness) pairs; zoom in pixels per unit."""
    w, h = 128 * SS, 96 * SS
    u = ((np.arange(w) + 0.5) / w - 0.5) * 128 / zoom + cx
    v = (0.5 - (np.arange(h) + 0.5) / h) * 96 / zoom
    uu, vv = [a.ravel() for a in np.meshgrid(u, v)]
    a, e = np.radians(az), np.radians(el)
    fwd = np.array([np.sin(a) * np.cos(e), np.sin(e), np.cos(a) * np.cos(e)])
    right = np.array([np.cos(a), 0, -np.sin(a)])
    up = np.cross(fwd, right)

    def dist(p):
        return np.stack([f(p) for f, _ in parts])

    o = [right[i] * uu + up[i] * vv + fwd[i] * 4 + (cy if i == 1 else 0) for i in range(3)]
    t = np.zeros_like(uu)
    for _ in range(110):
        t += np.minimum(dist([o[i] - fwd[i] * t for i in range(3)]).min(0), 0.4) * 0.85
    p = [o[i] - fwd[i] * t for i in range(3)]
    d = dist(p)
    hit = (d.min(0) < 0.01) & (t < 9)
    part = d.argmin(0)
    n = []
    for i in range(3):
        hi, lo = [x.copy() for x in p], [x.copy() for x in p]
        hi[i] += 1e-3
        lo[i] -= 1e-3
        n.append(dist(hi).min(0) - dist(lo).min(0))
    size = length(*n) + 1e-9
    n = [x / size for x in n]
    key = -0.55 * right + 0.62 * up + 0.6 * fwd
    key /= np.linalg.norm(key)
    q = [p[i] + n[i] * 0.02 for i in range(3)]
    shadow, s = np.ones_like(t), np.full_like(t, 0.02)
    for _ in range(28):
        m = dist([q[i] + key[i] * s for i in range(3)]).min(0)
        shadow = np.minimum(shadow, np.clip(9 * m / s, 0, 1))
        s += np.clip(m, 0.015, 0.2)
    ambient = np.clip(dist([p[i] + n[i] * 0.1 for i in range(3)]).min(0) / 0.1, 0.25, 1)
    diffuse = np.clip(sum(n[i] * key[i] for i in range(3)), 0, 1)
    albedo = np.zeros_like(t)
    for i, (_, bright) in enumerate(parts):
        albedo = np.where(part == i, bright(p), albedo)
    c = albedo * (0.2 * ambient + 0.12 * np.clip(n[1], 0, 1) + 0.86 * diffuse * shadow)
    c = np.where(hit, np.clip(c, 0, 1) ** 0.8, 0)
    im = Image.fromarray((c.reshape(h, w) * 255).astype("uint8")).resize((128, 96), Image.BOX)
    im = im.point(lambda x: (x * 15 + 127) // 255 * 17)
    # Lift the middle grays, for a panel in a bright room.
    return im.point(lambda x: round(255 * (x / 255) ** 0.62))


def filter_picture(zoom, cx, cy, pleat, ring):
    radius, half = 0.5, 0.78

    def pleats(p):
        return np.where((np.arctan2(p[0], p[2]) * radius / pleat) % 1 < 0.4, 0.42, 0.9)

    parts = [(lambda p: np.maximum(cylinder(p, radius, half - 0.05, 0.02),
                                   -cylinder(at(p, half), radius * 0.6, 1.3, 0.02)), pleats)]
    for y in (half - 0.05, 0.05 - half):
        parts.append((lambda p, y=y: np.maximum(cylinder(at(p, y), radius * 1.05, ring, 0.02),
                                                -cylinder(at(p, y), radius * 0.6, 0.2, 0.01)),
                      lambda p: np.full_like(p[0], 1.0)))
    return render(parts, -24, 26, zoom, cx, cy)


def big():
    return filter_picture(46, 0.72, 0, 0.055, 0.05)


def small():
    return filter_picture(24, 0, -0.5, 0.11, 0.08)
