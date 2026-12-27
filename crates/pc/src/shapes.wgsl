// Draws the game's shapes at any resolution. Video memory keeps the original's layout: 16-bit words, 1024 x 512,
// with 4- and 8-bit pictures that look their colours up in a palette row, and word 0 for see-through.
struct Target { size: vec2f, margin: f32, smooth_pictures: u32 }
@group(0) @binding(0) var<uniform> target_: Target;
@group(0) @binding(1) var memory: texture_2d<u32>;

struct In {
  // Place in the original's pixels, and depth (1 for flat things).
  @location(0) at: vec3f,
  @location(1) colour: vec4f,
  @location(2) uv: vec2f,
  // Least and greatest texture place.
  @location(3) limits: vec4u,
  // Texture page and flags, palette, texture window.
  @location(4) info: vec3u,
}
struct Out {
  @builtin(position) at: vec4f,
  @location(0) @interpolate(linear) colour: vec4f,
  @location(1) uv: vec2f,
  @location(2) @interpolate(flat) limits: vec4u,
  @location(3) @interpolate(flat) info: vec3u,
}
const TEXTURED = 0x10000u;
const RAW = 0x20000u;
/// Texture places are places in video memory, and word 0 is black.
const DIRECT = 0x40000u;
const WORLD = 0x80000u;

@vertex fn corner(i: In) -> Out {
  let p = vec2f((i.at.x + target_.margin) / target_.size.x * 2.0 - 1.0, 1.0 - i.at.y / target_.size.y * 2.0);
  return Out(vec4f(p * i.at.z, 0.5 * i.at.z, i.at.z), i.colour, i.uv, i.limits, i.info);
}
fn word(x: u32, y: u32) -> u32 { return textureLoad(memory, vec2u(x & 1023u, y & 511u), 0).r; }
fn texel(p: vec2i, limits: vec4u, info: vec3u) -> u32 {
  if (info.x & DIRECT) != 0u { return word(u32(p.x), u32(p.y)); }
  var q = vec2u(clamp(p, vec2i(limits.xy), vec2i(limits.zw))) & vec2u(255u);
  let mask = vec2u(info.z & 31u, info.z >> 5u & 31u) * 8u;
  q = (q & ~mask) | (vec2u(info.z >> 10u & 31u, info.z >> 15u & 31u) * 8u & mask);
  let page = info.x;
  let base = vec2u((page & 15u) * 64u, (page >> 4u & 1u) * 256u);
  let colours = vec2u((info.y & 0x3fu) * 16u, info.y >> 6u & 511u);
  switch page >> 7u & 3u {
    case 0u: { return word(colours.x + (word(base.x + q.x / 4u, base.y + q.y) >> (q.x % 4u * 4u) & 15u), colours.y); }
    case 1u: { return word(colours.x + (word(base.x + q.x / 2u, base.y + q.y) >> (q.x % 2u * 8u) & 255u), colours.y); }
    default: { return word(base.x + q.x, base.y + q.y); }
  }
}
fn rgb(t: u32) -> vec3f { return vec3f(vec3u(t, t >> 5u, t >> 10u) & vec3u(31u)); }

/// 0 all of it, 1 only the solid parts of a see-through shape, 2 only its see-through parts.
override PART: u32 = 0u;
override ALPHA: f32 = 1.0;
@fragment fn paint(i: Out) -> @location(0) vec4f {
  var c = i.colour.rgb;
  if (i.info.x & TEXTURED) != 0u {
    let near = texel(vec2i(floor(i.uv)), i.limits, i.info);
    var t = rgb(near);
    if (i.info.x & DIRECT) == 0u {
      if target_.smooth_pictures != 0u && (i.info.x & WORLD) != 0u {
        // Blend four neighbours; see-through ones do not count.
        let p = i.uv - 0.5;
        let f = fract(p);
        var sum = vec4f(0.0);
        for (var k = 0; k < 4; k++) {
          let o = vec2i(k & 1, k >> 1u);
          let q = texel(vec2i(floor(p)) + o, i.limits, i.info);
          let w = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y));
          if q != 0u { sum += vec4f(rgb(q), 1.0) * w; }
        }
        if sum.a < 0.5 { discard; }
        t = sum.rgb / sum.a;
      } else if near == 0u { discard; }
      let see_through = (near & 0x8000u) != 0u;
      if PART == 1u && see_through { discard; }
      if PART == 2u && !see_through { discard; }
    }
    c = select(t * (c * 255.0) / (16.0 * 248.0), t / 31.0, (i.info.x & RAW) != 0u);
  }
  return vec4f(min(c, vec3f(1.0)), ALPHA);
}

// The finished picture on the window.
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var filter_: sampler;
struct Shown { @builtin(position) at: vec4f, @location(0) uv: vec2f }
@vertex fn whole(@builtin(vertex_index) k: u32) -> Shown {
  let p = vec2f(f32(k & 1u), f32(k >> 1u));
  return Shown(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), p);
}
// A menu of the PC over it, in whole pixels of the original.
@fragment fn over(i: Shown) -> @location(0) vec4f { return textureLoad(picture, vec2u(i.uv * vec2f(textureDimensions(picture))), 0); }
// The original picture enlarged: square pixels, blended only where one meets the next.
@fragment fn crisp(i: Shown) -> @location(0) vec4f {
  let size = vec2f(textureDimensions(picture));
  let p = i.uv * size;
  let seam = floor(p + 0.5);
  let q = seam + clamp((p - seam) / fwidth(p), vec2f(-0.5), vec2f(0.5));
  return vec4f(textureSampleLevel(picture, filter_, q / size, 0.0).rgb, 1.0);
}
@fragment fn show(i: Shown) -> @location(0) vec4f { return vec4f(textureSampleLevel(picture, filter_, i.uv, 0.0).rgb, 1.0); }
