// The sleep-timer glow (Swift `SleepGlow.metal`): three wavy layers (indigo,
// violet, a touch of teal) hugging the left, top and right edges, joined by a
// smooth minimum so the glow follows the rounded top corners. It fades out
// toward the controls: across the window in landscape, down it in portrait.

struct Uniforms {
    // The glow's rectangle in physical px: x, y, width, height.
    rect: vec4<f32>,
    // The wave clock in s, the strength, the waves' boost, and how far
    // outside the edges it starts, physical px.
    params: vec4<f32>,
    // Physical px per design pt, 1 to draw the waves, 1 in landscape, and the
    // opacity.
    look: vec4<f32>,
    // 1 when the target takes linear colours.
    srgb: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the whole target.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// Height of one wavy edge at position `p` along it.
fn boundary(p: f32, offset: f32, edge: f32, depth: f32, outset: f32, amp: f32, freq: f32,
            time: f32, speed: f32, phase: f32) -> f32 {
    return edge * depth - outset
        + amp * sin(p * freq + time * speed + phase + offset)
        + amp * 0.12 * sin(p * freq * 1.7 - time * speed * 0.6 + phase + offset);
}

@fragment
fn fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    var colors = array<vec3<f32>, 3>(
        vec3<f32>(48.0, 32.0, 165.0), vec3<f32>(112.0, 86.0, 250.0), vec3<f32>(86.0, 196.0, 220.0));
    var alphas = array<f32, 3>(0.95, 0.6, 0.3);
    var depths = array<f32, 3>(185.0, 132.0, 88.0);
    var amplitudes = array<f32, 3>(34.0, 38.0, 26.0);
    var frequencies = array<f32, 3>(0.012, 0.016, 0.02);
    var speeds = array<f32, 3>(0.7, -0.9, 1.1);
    var phases = array<f32, 3>(0.0, 1.7, 3.1);

    let size = u.rect.zw;
    let position = frag.xy - u.rect.xy;
    let time = u.params.x;
    let strength = u.params.y;
    let boost = u.params.z;
    let outset = u.params.w;
    let scale = u.look.x;
    let waves = u.look.y;
    if (strength <= 0.001) {
        discard;
    }

    // The side waves flatten toward the bottom, where the glow fades out.
    let side_waves = 1.0 - smoothstep(size.y * 0.35, size.y * 0.8, position.y);
    let k = 0.016 / scale;
    let skip = log(3.0) / k;
    var acc = vec4<f32>(0.0);
    for (var i = 0; i < 3; i++) {
        let edge = min(1.0, strength * (1.0 + f32(i) * 0.04));
        let depth = depths[i] * scale;
        let fade = depth * edge + 1.0;
        let freq = frequencies[i] / scale;
        let amp = amplitudes[i] * scale * edge * boost * waves;
        let side = amp * side_waves;
        let v1 = position.x - boundary(position.y, 0.0, edge, depth, outset, side, freq, time, speeds[i], phases[i]);
        let v2 = (size.x - position.x) - boundary(position.y, 1.9, edge, depth, outset, side, freq, time, speeds[i], phases[i]);
        let v3 = (position.y - boundary(position.x, 3.8, edge, depth, outset, amp, freq, time, speeds[i], phases[i]) * 0.85) / 0.85;
        if (min(v1, min(v2, v3)) > skip) {
            continue;
        }
        let distance = -log(exp(-k * v1) + exp(-k * v2) + exp(-k * v3)) / k;
        var x = -distance / fade;
        if (x <= 0.0) {
            continue;
        }
        x = min(x, 1.0);
        let a = x * x * (3.0 - 2.0 * x) * alphas[i];
        acc = acc * (1.0 - a) + vec4<f32>(colors[i] * a, a);
    }
    // Swift's mask: solid to 30% (45% in portrait), gone at 60% (85%).
    let landscape = u.look.z > 0.5;
    let along = select(position.y / size.y, position.x / size.x, landscape);
    let mask = 1.0 - smoothstep(select(0.45, 0.3, landscape), select(0.85, 0.6, landscape), along);
    var rgb = acc.rgb / 255.0;
    // Premultiplied: back to straight colour, linearised, multiplied again.
    if (u.srgb.x > 0.5 && acc.a > 0.0) {
        rgb = pow(rgb / acc.a, vec3<f32>(2.2)) * acc.a;
    }
    let shown = mask * u.look.w;
    return vec4<f32>(rgb * shown, acc.a * shown);
}
