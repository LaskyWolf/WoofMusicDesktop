// The fade under a page's title: inside `rect`, what is drawn fades into the
// window's backdrop from the rect's bottom (kept) to its top (gone).
// Two draws, so no pass stores an alpha in between: a see-through window
// may keep 2 bits of alpha, and a rounded one would show as a stripe.
// `color` blends the colour alone: what is drawn times `keep`, plus the
// backdrop times `1 - keep`. `alpha` then blends the alpha alone toward the
// clear colour's. The backdrop is the clear colour (`clear`, with
// `window.z` alpha) under `ui::wash`, whose gradient this repeats.

struct Uniforms {
    // The fade's rectangle in physical px: x, y, width, height.
    rect: vec4<f32>,
    // The window in physical px, the clear colour's alpha, then how far
    // down from the rect's top everything is gone, physical px.
    window: vec4<f32>,
    // `ui::wash` stops 0 and 0.55, linear and straight (not premultiplied).
    from_: vec4<f32>,
    to_: vec4<f32>,
    // The clear colour, straight; its alpha is `window.z`.
    clear: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn inside(p: vec2<f32>) -> bool {
    return p.x >= u.rect.x && p.x < u.rect.x + u.rect.z && p.y >= u.rect.y && p.y < u.rect.y + u.rect.w;
}

fn keep(p: vec2<f32>) -> f32 {
    let solid = u.window.w;
    return smoothstep(0.0, 1.0, (p.y - u.rect.y - solid) / max(u.rect.w - solid, 1.0));
}

// iced's `Linear::new(Radians(2.4))` across the window.
fn wash(p: vec2<f32>) -> vec4<f32> {
    let angle = 2.4 - 1.5707964;
    let r = vec2<f32>(cos(angle), sin(angle));
    let size = u.window.xy;
    let reach = max(abs(r.x * size.x * 0.5), abs(r.y * size.y * 0.5));
    let start = size * 0.5 - r * reach;
    let span = 2.0 * r * reach;
    let t = dot(normalize(span), p - start) / length(span);
    if (t <= 0.55) {
        return mix(u.from_, u.to_, smoothstep(0.0, 0.55, t));
    }
    return mix(u.to_, vec4<f32>(0.0), smoothstep(0.55, 1.0, t));
}

@fragment
fn color(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    if (!inside(position.xy)) {
        discard;
    }
    let k = keep(position.xy);
    // The wash over the clear colour, premultiplied.
    let g = wash(position.xy);
    let backdrop = g.rgb * g.a + u.clear.rgb * u.window.z * (1.0 - g.a);
    return vec4<f32>(backdrop * (1.0 - k), k);
}

@fragment
fn alpha(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    if (!inside(position.xy)) {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0 - keep(position.xy));
}
