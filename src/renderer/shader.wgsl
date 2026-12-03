struct View {
    center: vec2<f32>,
    scale: vec2<f32>,
    pixel: vec2<f32>,
    pad: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

struct MaterialOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(3) symbol_uv: vec2<f32>,
    @location(1) meters: vec2<f32>,
    @location(2) @interpolate(flat) slot: u32,
};

struct MarkerOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) @interpolate(flat) slot: u32,
};

@group(0) @binding(0) var<uniform> view: View;

@group(0) @binding(1) var<uniform> palette: array<vec4<f32>, 19>;

var<private> quad: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
);

@vertex
fn vs_main(
    @location(0) position: vec2<f32>,
    @location(1) slot: u32,
    @location(2) symbol_uv: vec2<f32>,
) -> MaterialOut {
    var out: MaterialOut;
    out.symbol_uv = symbol_uv;
    out.meters = position;
    out.slot = slot;
    out.clip = vec4<f32>((position - view.center) * view.scale, 0.0, 1.0);
    out.color = palette[slot];
    return out;
}

fn seam(distance: f32, width: f32, pixel: f32) -> f32 {
    return 1.0 - smoothstep(width, width + pixel, distance);
}

fn tile_edges(p: vec2<f32>, size: vec2<f32>, stagger: f32) -> vec2<f32> {
    let row = floor(p.y / size.y);
    let uv = p / size + vec2<f32>(row * stagger, 0.0);
    return (0.5 - abs(fract(uv) - 0.5)) * size;
}

fn stroke(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let v = b - a;
    return length(p - a - v * clamp(dot(p - a, v) / dot(v, v), 0.0, 1.0));
}

fn facility_symbol(slot: u32, p: vec2<f32>) -> f32 {
    switch slot {
        case 8u: {
            let door = abs(p) - vec2<f32>(0.68, 0.85);
            return min(
                abs(max(door.x, door.y)),
                stroke(p, vec2<f32>(0, -0.85), vec2<f32>(0, 0.85))
            );
        }
        case 9u: {
            let tread = clamp(round((p.x + p.y) * 1.25), -1.0, 1.0) * 0.4;
            let q = p - vec2<f32>(tread);
            let step = min(
                stroke(q, vec2<f32>(-0.2), vec2<f32>(0.2, -0.2)),
                stroke(q, vec2<f32>(0.2, -0.2), vec2<f32>(0.2))
            );
            return min(
                step,
                stroke(p, vec2<f32>(-0.7, -0.27), vec2<f32>(0.46, 0.89))
            );
        }
        case 10u: {
            let w = vec2<f32>(abs(p.x + 0.46), p.y);
            let left = min(
                stroke(w, vec2<f32>(0, 0.05), vec2<f32>(0.21, -0.42)),
                stroke(w, vec2<f32>(0.21, -0.42), vec2<f32>(0.4, 0.44))
            );
            let c = p - vec2<f32>(0.51, 0);
            let arc = abs(length(c) - 0.41);
            return min(left, max(arc, c.x - 1.3 * abs(c.y)));
        }
        default: { return 10000.0; }
    }
}

@fragment
fn fs_material(in: MaterialOut) -> @location(0) vec4<f32> {
    let p = in.meters;
    let pixel = max(fwidth(p.x), fwidth(p.y));
    let symbol_pixel = max(fwidth(in.symbol_uv.x), fwidth(in.symbol_uv.y));
    var ink = 0.0;
    var spacing = 1.0;
    switch in.slot {
        case 5u, 6u, 10u: { // Room planks, walkway slabs, restroom tiles.
            var size = vec2<f32>(2.4, 0.38);
            var stagger = 0.37;
            if in.slot == 6u { size = vec2<f32>(1.8, 1.2); stagger = 0.5; }
            if in.slot == 10u { size = vec2<f32>(0.55); stagger = 0.0; }
            let edges = tile_edges(p, size, stagger);
            spacing = size.y;
            ink = seam(min(edges.x, edges.y), 0.015, pixel);
        }
        case 7u: { // Stair nosings.
            spacing = 0.32;
            let tread = fract(p.y / spacing) * spacing;
            ink = seam(min(tread, spacing - tread), 0.025, pixel);
        }
        case 8u: { // Brushed lift doors.
            spacing = 1.2;
            ink = seam(tile_edges(p, vec2<f32>(spacing), 0.0).x, 0.035, pixel);
        }
        case 9u: { // Escalator grooves crossed by tread edges.
            spacing = 0.32;
            let edges = tile_edges(p, vec2<f32>(0.16, spacing), 0.0);
            ink = max(
                0.55 * seam(edges.x, 0.008, pixel),
                seam(edges.y, 0.02, pixel)
            );
        }
        case 11u: {
            spacing = 0.7;
            let dot = length((fract(p / spacing) - 0.5) * spacing);
            ink = seam(dot, 0.045, pixel);
        }
        default: { return in.color; }
    }
    let detail = 1.0 - smoothstep(spacing / 7.0, spacing / 3.0, pixel);
    let tint = select(
        vec3<f32>(0.0),
        vec3<f32>(1.0),
        dot(in.color.rgb, vec3<f32>(0.21, 0.72, 0.07)) < 0.35
    );
    let symbol =
        seam(
            facility_symbol(in.slot, in.symbol_uv),
            0.06,
            max(symbol_pixel, 0.001)
        ) * (1.0 - smoothstep(0.09, 0.21, symbol_pixel));
    return vec4<f32>(
        mix(in.color.rgb, tint, max(0.32 * ink * detail, 0.88 * symbol)),
        1.0
    );
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return in.color;
}

@vertex
fn vs_marker(
    @builtin(vertex_index) index: u32,
    @location(0) position: vec2<f32>,
    @location(1) slot: u32,
    @location(2) radius: f32,
) -> MarkerOut {
    let corner = quad[index];
    var out: MarkerOut;
    let center = (position - view.center) * view.scale;
    out.clip = vec4<f32>(center + corner * radius * view.pixel, 0.0, 1.0);
    out.color = palette[slot];
    out.offset = corner;
    out.slot = slot;
    return out;
}

@fragment
fn fs_marker(in: MarkerOut) -> @location(0) vec4<f32> {
    let p = in.offset;
    if in.slot >= 16u {
        var edge = length(p);
        if in.slot == 17u { edge = abs(p.x) + abs(p.y); }
        if in.slot == 18u { edge = max(-p.y, 2.0 * abs(p.x) + p.y); }
        if edge > 1.0 { discard; }
        let ink = select(
            1.0,
            0.05,
            dot(in.color.rgb, vec3<f32>(0.21, 0.72, 0.07)) > 0.52
        );
        let y = p.y + select(0.0, 0.25, in.slot == 18u);
        let stem = abs(p.x) < 0.09 && y > -0.15 && y < 0.45;
        let dot = length(vec2<f32>(p.x, y + 0.38)) < 0.11;
        if stem || dot || edge > 0.91 {
            return vec4<f32>(vec3<f32>(ink), 1.0);
        }
        return in.color;
    }
    let distance = length(in.offset);
    if distance > 1.0 {
        discard;
    }
    if distance > 0.7 {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    return in.color;
}

@vertex
fn vs_segment(
    @builtin(vertex_index) index: u32,
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) slot: u32,
    @location(3) width: f32,
) -> VertexOut {
    let corner = quad[index];
    let pixels_per_meter = view.scale.x / view.pixel.x;
    let span = (b - a) * pixels_per_meter;
    let length_px = length(span);
    let direction = select(
        vec2<f32>(1.0, 0.0),
        span / max(length_px, 0.000001),
        length_px > 0.000001
    );
    let normal = vec2<f32>(-direction.y, direction.x);

    let along = corner.x * 0.5 + 0.5;
    let point = mix(a, b, along);
    let shift = (normal * corner.y + direction * corner.x) * width * 0.5;

    var out: VertexOut;
    out.clip = vec4<f32>(
        (point - view.center) * view.scale + shift * view.pixel,
        0.0,
        1.0
    );
    out.color = palette[slot];
    return out;
}
