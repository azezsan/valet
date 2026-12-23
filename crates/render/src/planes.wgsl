// A picture as the video holds it, one plane of brightness and one of
// colour at half the size, drawn as red, green and blue.

@group(0) @binding(0) var brightness: texture_2d<f32>;
@group(0) @binding(1) var colour: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;

struct Numbers {
    // Each colour as a weighted sum of a pixel's brightness, its two
    // colour differences and one.
    red: vec4<f32>,
    green: vec4<f32>,
    blue: vec4<f32>,
    // Where a place in the picture is in its colour: what the place is
    // multiplied by, and what is added.
    place: vec4<f32>,
}
@group(0) @binding(3) var<uniform> numbers: Numbers;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec2<f32>,
}

@vertex
fn whole(@builtin(vertex_index) index: u32) -> Corner {
    let at = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: Corner;
    out.position = vec4<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
    out.at = at;
    return out;
}

@fragment
fn unpack(in: Corner) -> @location(0) vec4<f32> {
    let bright = textureSampleLevel(brightness, smooth_sampler, in.at, 0.0).r;
    let place = in.at * numbers.place.xy + numbers.place.zw;
    let differences = textureSampleLevel(colour, smooth_sampler, place, 0.0).rg;
    let pixel = vec4<f32>(bright, differences, 1.0);
    let made = vec3<f32>(
        dot(numbers.red, pixel),
        dot(numbers.green, pixel),
        dot(numbers.blue, pixel),
    );
    return vec4<f32>(clamp(made, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
