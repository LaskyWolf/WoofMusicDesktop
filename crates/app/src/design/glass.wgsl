// Liquid Glass: refracts the content drawn behind a rounded rectangle.
// glass.rs copies that content into `backdrop` before this pass runs.

struct Uniforms {
    rect: vec4<f32>,   // glass rect in the window, physical px: x, y, width, height
    region: vec4<f32>, // where `backdrop` was copied from, physical px: x, y, width, height
    params: vec4<f32>, // window width, window height, corner radius (px), scale factor
    tint: vec4<f32>,   // tint colour, alpha = strength
    flags: vec4<f32>,  // x: 1 when `backdrop` holds the content behind, 0 when it could not be copied; y: blur (logical px); z: rim brightness; w: 0 for glass, else how far a lens has lifted off, up to 1
    glow: vec4<f32>,   // a press's light: x, y (physical px), strength 0 to 1, how far it has spread (px)
    mood: vec4<f32>,   // x: how much of the colour under the glass the veil keeps, 0 to 1; y: 1 when thin, as see-through as the window under it; z: how much of it shows, 0 to 1; w: 0 for glass, up to 1 for a frosted sheet, which bends and shines less
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    let px = u.rect.xy + corners[i] * u.rect.zw;
    return vec4(px.x / u.params.x * 2.0 - 1.0, 1.0 - px.y / u.params.y * 2.0, 0.0, 1.0);
}

// Signed distance to a rounded rectangle centred at the origin (negative inside).
fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half_size + r;
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// The window's colour there, its alpha multiplied in: where the window is
// see-through (over the desktop's blur), its alpha is below 1.
fn sample_at(px: vec2<f32>) -> vec4<f32> {
    let uv = clamp((px - u.region.xy) / u.region.zw, vec2(0.0), vec2(1.0));
    return textureSampleLevel(backdrop, backdrop_sampler, uv, 0.0);
}

// Disk blur: frosts the glass. Wider blurs take more taps so they stay smooth.
fn frosted(px: vec2<f32>, radius: f32) -> vec4<f32> {
    var sum = sample_at(px);
    let taps = i32(clamp(radius / u.params.w * 1.7, 12.0, 48.0));
    for (var i = 0; i < taps; i++) {
        let a = f32(i) * 2.39996; // golden angle spiral
        let r = radius * sqrt((f32(i) + 0.5) / f32(taps));
        sum += sample_at(px + vec2(cos(a), sin(a)) * r);
    }
    return sum / f32(taps + 1);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let px = pos.xy;
    let scale = u.params.w;
    let half_size = u.rect.zw * 0.5;
    let local = px - (u.rect.xy + half_size);
    let r = min(u.params.z, min(half_size.x, half_size.y));
    let d = sd_round_rect(local, half_size, r);
    let coverage = clamp(0.5 - d, 0.0, 1.0); // antialiased edge
    if coverage <= 0.0 {
        discard;
    }

    // Outward surface normal from the distance field.
    let e = vec2(1.0, 0.0);
    let n = normalize(vec2(
        sd_round_rect(local + e.xy, half_size, r) - sd_round_rect(local - e.xy, half_size, r),
        sd_round_rect(local + e.yx, half_size, r) - sd_round_rect(local - e.yx, half_size, r),
    ) + 1e-5);

    // 0 at the edge, 1 once `bevel` px inside: the curved rim of the glass.
    // As on iOS 26: about 0.54 × the corner radius.
    let bevel = min(0.54 * r, 18.0 * scale);
    let depth = clamp(-d / bevel, 0.0, 1.0);
    // Convex profile: steepest at the edge, easing flat inside, with no kink.
    let flat = 1.0 - depth;
    let curve = flat * flat * flat;

    var col: vec3<f32>;
    var alpha = 1.0;
    // Where the glass shows its light from: bent as what's under it is.
    var lit_from = px;
    if u.flags.x > 0.5 {
        // Refraction: convex glass bends light toward its middle. Measured off
        // iOS 26: the bend is 1.3 × bevel at the edge and eases as (1 − x)³,
        // so the outer ~60% of the rim folds into a mirrored band of what's
        // just inside it, and lines crossing the glass curve to hug its edge.
        // The colour split grows with the bend.
        // A lens also enlarges what's under its middle 1.16 times, as iOS's does
        // <https://github.com/sdegenaar/liquid_glass_widgets/pull/541>, and leaves
        // its colours alone.
        let lens = u.flags.w;
        let is_lens = lens > 0.0;
        let bend = curve * 1.3 * bevel * select(1.0 - 0.85 * u.mood.w, lens, is_lens);
        let base = px - n * bend - local * 0.14 * lens * depth;
        let blur = u.flags.y * scale;
        let middle = frosted(base, blur);
        col = vec3(
            frosted(base + n * bend * 0.06, blur).r,
            middle.g,
            frosted(base - n * bend * 0.06, blur).b,
        );
        // How much of the window under the glass is drawn: the rest is the
        // desktop, which the compositor shows through.
        let drawn = middle.a;
        let luma = dot(col, vec3(0.2126, 0.7152, 0.0722));
        col = mix(vec3(luma), col, select(1.25, 1.0, is_lens)); // slight saturation lift
        lit_from = base;
        if is_lens {
            col = mix(col, u.tint.rgb, u.tint.a);
            // It also reaches past the dock, over the see-through window.
            alpha = sample_at(base).a;
        } else if u.mood.x > 0.0 {
            // As iOS 26's glass: the veil evens out the brightness of what's
            // under it (half way to its grey, on the bar) and keeps its
            // colour, so the glass over a green page is a lighter green, not
            // grey. Thin glass is as see-through as the window under it: the
            // desktop's colour shows through it as it does through the page.
            // Thick glass is solid: its own colour stands in for the desktop.
            let straight = col / max(drawn, 1e-4);
            let luma = dot(straight, vec3(0.2126, 0.7152, 0.0722));
            let veil = dot(u.tint.rgb, vec3(0.2126, 0.7152, 0.0722));
            let even = mix(luma, veil, u.tint.a);
            let colour = (straight - vec3(luma)) * mix(1.0 - u.tint.a, 1.0, u.mood.x);
            let seen = max(vec3(even) + colour, vec3(0.0)) * drawn;
            if u.mood.y > 0.0 {
                // Light glass turns into a white sheet as it frosts. Dark glass
                // doesn't fill in: over the desktop, its grey is another colour.
                let white = smoothstep(0.0, 0.7, u.mood.w) * step(0.5, veil);
                col = seen + u.tint.rgb * white * (1.0 - drawn);
                alpha = mix(drawn, 1.0, white);
            } else {
                // Solid: through anything less, the page's sharp text shows
                // beside its blurred copy.
                col = seen / max(drawn, 1e-4);
                alpha = 1.0;
            }
        } else {
            // The veil lies over what's under it like tinted glass: where the
            // window is see-through, the desktop still shows through both.
            col = col * (1.0 - u.tint.a) + u.tint.rgb * u.tint.a;
            alpha = drawn * (1.0 - u.tint.a) + u.tint.a;
        }
    } else {
        // No backdrop on this GPU: a translucent tint, still with the rim.
        col = u.tint.rgb;
        alpha = 0.82;
    }


    // A press lights the glass from under the pointer, as on iOS 26: +0.19
    // (a light button went from 189 to 237), spreading out from the press to
    // the glass's borders, softer toward its edge. It sits under the glass,
    // so the rim bends it as it bends the page.
    let reach = max(u.glow.w, 1.0);
    let near = 1.0 - smoothstep(0.2 * reach, reach, distance(lit_from, u.glow.xy));
    col += vec3(0.19 * u.glow.z * near);

    // Rim light, measured off iOS 26: the top and bottom edges brighten
    // alike, +0.2 over the outer ~1.6 pt with a faint glow further in; the
    // sides hardly at all.
    let rim = smoothstep(1.6 * scale, 0.0, -d);
    let ny2 = n.y * n.y;
    col += vec3(1.0) * (rim * 0.2 + curve * 0.035) * ny2 * ny2 * u.flags.z * (1.0 - 0.7 * u.mood.w);

    let a = alpha * coverage;
    if u.flags.x > 0.5 && u.mood.y > 0.0 {
        // It takes the place of what it copied, alpha too: with the window's
        // own, the page's sharp text would show in it. glass.rs blends
        // nothing here, so the edge blends with the copy.
        let glass = vec4(clamp(col, vec3(0.0), vec3(1.0)), alpha);
        return mix(sample_at(px), glass, coverage * u.mood.z);
    }
    if u.flags.x > 0.5 {
        // What it copied already has its alpha multiplied in.
        return vec4(clamp(col, vec3(0.0), vec3(1.0)) * coverage, a) * u.mood.z;
    }
    return vec4(clamp(col, vec3(0.0), vec3(1.0)) * a, a) * u.mood.z;
}
