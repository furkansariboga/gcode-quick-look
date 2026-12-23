#!/usr/bin/env python3
"""Writes AppIcon.svg, and AppIcon-small.svg for the images of 16 and 32 pixels.

scripts/make-icon.sh runs this and makes the other icon files from them.
"""
import math
from pathlib import Path

YELLOW = "#ffd23c"
FLAT = math.tan(math.radians(30))  # an isometric view


def polygon(points):
    return "M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in points) + "Z"


def tile():
    """A superellipse with exponent 5."""
    def axis(value):
        return 512 + 412 * math.copysign(abs(value) ** 0.4, value)
    angles = [2 * math.pi * i / 200 for i in range(200)]
    return polygon([(axis(math.cos(t)), axis(math.sin(t))) for t in angles])


def layer(y, half, height):
    """A printed layer: a flat box with round edges. `y` is the middle of its top."""
    flat = half * FLAT
    left, front, right, back = (512 - half, y), (512, y + flat), (512 + half, y), (512, y - flat)
    down = [(x, v + height) for x, v in (left, front, right)]
    faces = [("#c9f2e4", [left, front, down[1], down[0]]), ("#7fd6bd", [front, right, down[2], down[1]]),
             ("#ffffff", [left, back, right, front])]
    return "".join(f'<path d="{polygon(points)}" fill="{color}" stroke="{color}" stroke-width="22" stroke-linejoin="round"/>'
                   for color, points in faces)


def tool_path(y, half, rows, stroke):
    """Goes to and fro on the top layer. Returns the drawing and
    where it ends, which is the corner at the back."""
    def place(u, v):  # both from -1 to 1
        return 512 + (u - v) * half / 2, y + (u + v) * half * FLAT / 2
    points = []
    for i in range(rows):
        v = 1 - 2 * i / (rows - 1)
        points += [place(1, v), place(-1, v)] if i % 2 == 0 else [place(-1, v), place(1, v)]
    d = "M" + "L".join(f"{a:.2f},{b:.2f}" for a, b in points)
    return (f'<path d="{d}" fill="none" stroke="{YELLOW}" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/>',
            points[-1])


def nozzle(x, y, size):
    """Its tip is at (x, y)."""
    def at(points):
        return polygon([(x + a * size, y + b * size) for a, b in points])
    cone = [(-14, 0), (14, 0), (62, -74), (-62, -74)]
    block = [(-86, -88), (86, -88), (86, -196), (-86, -196)]
    shade = [(26, -88), (86, -88), (86, -196), (26, -196)]
    line = f'stroke-width="{20 * size}" stroke-linejoin="round"'
    return (f'<path d="{at(cone)}" fill="{YELLOW}" stroke="{YELLOW}" {line}/>'
            f'<path d="{at(block)}" fill="#ffffff" stroke="#ffffff" {line}/>'
            f'<path d="{at(shade)}" fill="#c9f2e4" stroke="#c9f2e4" {line}/>')


def icon(small):
    if small:
        half, height, gap, count, top, rows, stroke, size = 290, 76, 30, 2, 500, 3, 62, 1.3
    else:
        half, height, gap, count, top, rows, stroke, size = 250, 38, 22, 4, 508, 5, 30, 1.15
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">',
        "<defs>",
        f'<path id="tile" d="{tile()}"/>',
        '<clipPath id="in-tile"><use href="#tile"/></clipPath>',
        '<linearGradient id="green" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#22c3a0"/><stop offset="1" stop-color="#04695f"/></linearGradient>',
        '<linearGradient id="shine" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".55"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient>',
        '<filter id="blur-12" x="-20%" y="-20%" width="140%" height="140%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="12"/></filter>',
        '<filter id="blur-16" x="-50%" y="-150%" width="200%" height="400%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="16"/></filter>',
        "</defs>",
        '<use href="#tile" y="12" fill="#000" fill-opacity=".28" filter="url(#blur-12)"/>',
        '<use href="#tile" fill="url(#green)"/>',
        '<g clip-path="url(#in-tile)">',
    ]
    if not small:
        parts.append('<ellipse cx="512" cy="776" rx="262" ry="84" fill="#00332e" fill-opacity=".5" filter="url(#blur-16)"/>')
    for i in reversed(range(count)):
        parts.append(layer(top + i * (height + gap), half, height))
    path, end = tool_path(top, half * 0.74, rows, stroke)
    parts += [path, nozzle(*end, size)]
    parts += ["</g>", '<use href="#tile" fill="none" stroke="url(#shine)" stroke-width="4"/>', "</svg>"]
    return "\n".join(parts) + "\n"


folder = Path(__file__).parent
(folder / "AppIcon.svg").write_text(icon(small=False))
(folder / "AppIcon-small.svg").write_text(icon(small=True))
