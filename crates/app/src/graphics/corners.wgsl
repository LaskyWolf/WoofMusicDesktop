// Window corners: the window's pixels fade out past a rounded rectangle.
// The blend multiplies what is already drawn by this pass's alpha.

struct Uniforms {
    // Window size in physical px, then the radius.
    size_radius: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the whole target.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = u.size_radius.xy;
    let radius = u.size_radius.z;
    // Distance outside the rounded rectangle; negative inside.
    let half = size * 0.5;
    let q = abs(position.xy - half) - (half - vec2<f32>(radius));
    let outside = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    if (outside < -1.0) {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, clamp(0.5 - outside, 0.0, 1.0));
}
