// The player's cover: the artwork fills `rect` the way `ContentFit::Cover`
// would. Over the whole window (Swift's landscape Immersive one) it is opaque
// to 60% across and 62% down, clear at the right and bottom edges. The fade
// is the cover's own alpha, so whatever lies under it shows through as it is.
// In the panel it is a rounded square; growing, the fades come in as the
// corners go. A music video goes over the artwork before any of that, so the
// artwork doesn't show through the video's faded edges.

struct Uniforms {
    // The cover's rectangle in physical px: x, y, width, height.
    rect: vec4<f32>,
    // How deep the right and bottom edges fade (0 none, 1 from 60% across and
    // 62% down), the corners' radius in physical px, how opaque the video is,
    // and 1 when its whole picture shows.
    shape: vec4<f32>,
    // 1 for a page's cover, which melts into the page, and how opaque it is.
    page: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var art: texture_2d<f32>;
@group(0) @binding(2) var art_sampler: sampler;
@group(0) @binding(3) var video: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// Where `local` in the cover is in a centred picture of this size, which
// fills the cover, or fits in it.
fn place(local: vec2<f32>, size: vec2<f32>, fits: bool) -> vec2<f32> {
    let scale = u.rect.zw / size;
    let shown = u.rect.zw / select(max(scale.x, scale.y), min(scale.x, scale.y), fits);
    return (local * shown + (size - shown) * 0.5) / size;
}

@fragment
fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let local = (position.xy - u.rect.xy) / u.rect.zw;
    if (any(local < vec2<f32>(0.0)) || any(local >= vec2<f32>(1.0))) {
        discard;
    }
    let art_uv = place(local, vec2<f32>(textureDimensions(art)), false);
    let art_color = textureSampleLevel(art, art_sampler, art_uv, 0.0);
    let video_uv = place(local, vec2<f32>(textureDimensions(video)), u.shape.w > 0.5);
    // Black around a whole picture. A frame's alpha means nothing.
    let inside = all(video_uv >= vec2<f32>(0.0)) && all(video_uv <= vec2<f32>(1.0));
    let frame = textureSampleLevel(video, art_sampler, video_uv, 0.0).rgb;
    let video_color = vec4<f32>(select(vec3<f32>(0.0), frame, inside), 1.0);
    let color = mix(vec4<f32>(art_color.rgb * art_color.a, art_color.a), video_color, u.shape.z);
    if (u.page.x > 0.5) {
        // Gone from 55% to 90% of the way down, as on the phone, and at the
        // sides, which a phone's cover doesn't have.
        let down = 1.0 - smoothstep(0.55, 0.9, local.y);
        let side = smoothstep(0.0, 0.22, min(local.x, 1.0 - local.x));
        return color * (down * side * u.page.y);
    }
    // The fades start further in as `shape.x` grows, from the edges
    // themselves, and always end clear at them.
    let start = mix(vec2<f32>(1.0), vec2<f32>(0.6, 0.62), u.shape.x);
    let edge = clamp((1.0 - local) / max(1.0 - start, vec2<f32>(1e-4)), vec2<f32>(0.0), vec2<f32>(1.0));
    // The corners, antialiased.
    let r = u.shape.y;
    let d = position.xy - u.rect.xy;
    let corner = max(vec2<f32>(r) - d, d - (u.rect.zw - r));
    // Inside, the distance to the nearest edge counts too: without it every
    // pixel read as 0.5 + r and the cover faded as the radius shrank to 0.
    let outside = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - r;
    let rounded = select(1.0, clamp(0.5 - outside, 0.0, 1.0), r > 0.0);
    return color * (edge.x * edge.y * rounded);
}
