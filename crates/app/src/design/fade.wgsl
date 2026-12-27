// The page's wash (see `wash.rs`), and the fades into it. Inside `rect`, what
// is drawn fades into the window's backdrop: from the rect's bottom (kept) to
// its top (gone), or from its left to its right.
// A fade is two draws, so no pass stores an alpha in between: a see-through
// window may keep 2 bits of alpha, and a rounded one would show as a stripe.
// `color` blends the colour alone: what is drawn times `keep`, plus the
// backdrop times `1 - keep`. `alpha` then blends the alpha alone toward the
// clear colour's. The backdrop is the clear colour (`clear`, with
// `window.z` alpha) under the wash.

// One page's wash.
struct Side {
    // Its picture: the middle in the window, half its side, and how far past
    // it the glow reaches, physical px.
    spot: vec4<f32>,
    // The glow's colour by the picture and where it ends, straight. Then how
    // visible this side is, and the glow's strength.
    near: vec4<f32>,
    far: vec4<f32>,
    // x: the blurred cover's opacity.
    cover: vec4<f32>,
    // The page's own colour, straight, and 1 when it has one: it fills the
    // window, under the cover.
    ground: vec4<f32>,
}

struct Uniforms {
    // The fade's rectangle in physical px: x, y, width, height.
    rect: vec4<f32>,
    // The window in physical px, the clear colour's alpha, then how far
    // down from the rect's top everything is gone, physical px.
    window: vec4<f32>,
    // The clear colour, straight; its alpha is `window.z`. Then 1 to fade
    // out to the right instead of the top.
    clear: vec4<f32>,
    // The blurred cover: its top in the window and its height, physical px,
    // and the part of it that is solid.
    cover: vec4<f32>,
    sides: array<Side, 2>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
// Each side's blurred cover.
@group(0) @binding(1) var covers: texture_2d_array<f32>;
@group(0) @binding(2) var covers_sampler: sampler;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn inside(p: vec2<f32>) -> bool {
    return p.x >= u.rect.x && p.x < u.rect.x + u.rect.z && p.y >= u.rect.y && p.y < u.rect.y + u.rect.w;
}

fn keep(p: vec2<f32>) -> f32 {
    if (u.clear.w > 0.5) {
        return 1.0 - smoothstep(0.0, 1.0, (p.x - u.rect.x) / max(u.rect.z, 1.0));
    }
    let solid = u.window.w;
    return smoothstep(0.0, 1.0, (p.y - u.rect.y - solid) / max(u.rect.w - solid, 1.0));
}

// The wash at `p`, premultiplied.
fn wash(p: vec2<f32>) -> vec4<f32> {
    let down = (p.y - u.cover.x) / u.cover.y;
    let mask = 1.0 - clamp((down - u.cover.z) / (1.0 - u.cover.z), 0.0, 1.0);
    // The square cover fills the window's width and this height, centred.
    let side = max(u.window.x, u.cover.y);
    let uv = vec2<f32>(p.x - u.window.x * 0.5, p.y - u.cover.x - u.cover.y * 0.5) / side + 0.5;
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 2; i++) {
        let page = u.sides[i];
        if (page.near.w <= 0.0) {
            continue;
        }
        let under = mask * page.cover.x;
        let picture = textureSampleLevel(covers, covers_sampler, uv, i, 0.0).rgb;
        let away = max(distance(p, page.spot.xy) - page.spot.z, 0.0) / page.spot.w;
        let fall = 1.0 - smoothstep(0.0, 1.0, away);
        let glow = page.far.w * fall * fall;
        let tint = mix(page.near.rgb, page.far.rgb, clamp(away, 0.0, 1.0));
        let top = vec4<f32>(picture * under, under) * (1.0 - glow) + vec4<f32>(tint * glow, glow);
        let both = top + vec4<f32>(page.ground.rgb, 1.0) * page.ground.a * (1.0 - top.a);
        sum += both * page.near.w;
    }
    if (sum.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    // Half a step of noise either way, so the slow change shows no bands.
    let noise = fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    return vec4<f32>(clamp(sum.rgb + noise / 255.0, vec3<f32>(0.0), vec3<f32>(sum.a)), sum.a);
}

@fragment
fn under(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return wash(position.xy);
}

@fragment
fn color(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    if (!inside(position.xy)) {
        discard;
    }
    let k = keep(position.xy);
    // The wash over the clear colour, premultiplied.
    let g = wash(position.xy);
    let backdrop = g.rgb + u.clear.rgb * u.window.z * (1.0 - g.a);
    return vec4<f32>(backdrop * (1.0 - k), k);
}

@fragment
fn alpha(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    if (!inside(position.xy)) {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0 - keep(position.xy));
}
