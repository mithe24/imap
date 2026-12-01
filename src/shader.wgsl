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

struct MarkerOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) offset: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: View;

var<private> quad: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
);

@vertex
fn vs_main(
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>
) -> VertexOut {
    var out: VertexOut;
    out.clip = vec4<f32>((position - view.center) * view.scale, 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return in.color;
}

@vertex
fn vs_marker(
    @builtin(vertex_index) index: u32,
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) radius: f32,
) -> MarkerOut {
    let corner = quad[index];
    var out: MarkerOut;
    let center = (position - view.center) * view.scale;
    out.clip = vec4<f32>(center + corner * radius * view.pixel, 0.0, 1.0);
    out.color = color;
    out.offset = corner;
    return out;
}

@fragment
fn fs_marker(in: MarkerOut) -> @location(0) vec4<f32> {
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
    @location(2) color: vec4<f32>,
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
    out.color = color;
    return out;
}
