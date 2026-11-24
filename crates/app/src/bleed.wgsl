// The full player's Immersive cover (Swift's landscape one): the artwork fills
// `rect` the way `ContentFit::Cover` would, opaque to 60% across and 62% down,
// clear at the right and bottom edges. The fade is the cover's own alpha, so
// whatever lies under it shows through as it is. While the player grows out
// of the panel, the right edge's fade comes in with it and the top corners
// round as the panel's.

struct Uniforms {
    // The cover's rectangle in physical px: x, y, width, height.
    rect: vec4<f32>,
    // The artwork's size in px, then how opaque the whole cover is.
    image: vec4<f32>,
    // How deep the right edge fades (0 none, 1 from 60% across), then the top corners' radius
    // in physical px.
    shape: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var art: texture_2d<f32>;
@group(0) @binding(2) var art_sampler: sampler;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let local = (position.xy - u.rect.xy) / u.rect.zw;
    if (any(local < vec2<f32>(0.0)) || any(local >= vec2<f32>(1.0))) {
        discard;
    }
    // Aspect fill, centred: the part of the artwork the rect's shape shows.
    let size = u.image.xy;
    let shown = u.rect.zw / max(u.rect.z / size.x, u.rect.w / size.y);
    let uv = (local * shown + (size - shown) * 0.5) / size;
    let color = textureSampleLevel(art, art_sampler, uv, 0.0);
    // The fade starts further in as `shape.x` grows, from the edge itself to
    // 60% across, and always ends clear at the edge.
    let start = mix(1.0, 0.6, u.shape.x);
    let across = clamp((1.0 - local.x) / max(1.0 - start, 1e-4), 0.0, 1.0);
    let down = clamp((1.0 - local.y) / 0.38, 0.0, 1.0);
    // The top corners, antialiased.
    let r = u.shape.y;
    let d = position.xy - u.rect.xy;
    let corner = vec2<f32>(max(r - d.x, d.x - (u.rect.z - r)), r - d.y);
    // Inside, the distance to the nearest edge counts too: without it every
    // pixel read as 0.5 + r and the cover faded as the radius shrank to 0.
    let outside = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - r;
    let rounded = select(1.0, clamp(0.5 - outside, 0.0, 1.0), r > 0.0);
    let alpha = color.a * across * down * rounded * u.image.z;
    return vec4<f32>(color.rgb * alpha, alpha);
}
