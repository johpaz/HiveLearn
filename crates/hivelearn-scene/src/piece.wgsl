// Materiales de las piezas (un caso por clase, elegido al crear el pipeline). Los datos de cada pieza están en
// `items`, en la posición que indica su etiqueta; la 0 guarda los del fotograma.
#import bevy_pbr::{
    mesh_functions,
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings::view,
    pbr_functions,
    pbr_types,
    view_transformations::position_world_to_clip,
}

struct Item {
    color: vec4<f32>,
    p0: vec4<f32>,
    p1: vec4<f32>,
};
@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<storage, read> items: array<Item>;

// Fotograma: color de la niebla; tiempo, densidad de píxeles y distancias de la niebla.
fn now() -> f32 { return items[0].p0.x; }

struct VIn {
    @builtin(instance_index) instance: u32,
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(5) col: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec4<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) col: vec4<f32>,
    @location(3) local: vec3<f32>,
    @location(4) @interpolate(flat) tag: u32,
};

const PI: f32 = 3.14159265;

// smoothstep que admite bordes invertidos.
fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn hash1(n: f32) -> f32 {
    return fract(sin(n) * 43758.5453123);
}

@vertex
fn vertex(v: VIn) -> VOut {
    let tag = mesh_functions::get_tag(v.instance);
    let model = mesh_functions::get_world_from_local(v.instance);
    var pos = v.pos;
#ifdef HOLOGRAM
    let t = now();
    let glitch = items[tag].p0.y;
    if (glitch > 0.01) {
        let row = floor(pos.y * 14.0 + t * 18.0);
        let slice = step(0.94, hash1(row));
        pos.x = pos.x + slice * glitch * (hash1(t * 43.0) - 0.5) * 0.45;
        pos.z = pos.z + slice * glitch * (hash1(t * 71.0) - 0.5) * 0.2;
    }
#endif
    var o: VOut;
    o.world = model * vec4<f32>(pos, 1.0);
    o.clip = position_world_to_clip(o.world.xyz);
#ifdef SPRITE
    // Mira siempre a la cámara. Tamaño en píxeles (p0.x) atenuado con la distancia (p0.y).
    let p0 = items[tag].p0;
    var c = position_world_to_clip(model[3].xyz);
    let size = p0.x * items[0].p0.y * (p0.y / max(c.w, 0.1));
    c = vec4<f32>(c.xy + v.pos.xy * size * 2.0 / view.viewport.zw * c.w, c.z, c.w);
    o.clip = c;
#endif
    o.nrm = mesh_functions::mesh_normal_local_to_world(v.nrm, v.instance);
    o.col = v.col;
    o.local = v.pos;
    o.tag = tag;
    return o;
}

fn fogged(col: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let f = items[0];
    return mix(col, f.color.rgb, ss(f.p0.z, f.p0.w, length(view.world_position - world)));
}

// Teselado hexagonal: x = distancia al borde de la placa (0 en la junta), yz = centro de la placa.
fn hexp(p: vec2<f32>) -> vec3<f32> {
    let s = vec2<f32>(1.0, 1.7320508);
    let a = p - s * floor(p / s) - s * 0.5;
    let pb = p - s * 0.5;
    let b = pb - s * floor(pb / s) - s * 0.5;
    var gv = a;
    if (dot(a, a) > dot(b, b)) { gv = b; }
    let q = abs(gv);
    return vec3<f32>(0.5 - max(dot(q, vec2<f32>(0.5, 0.8660254)), q.x), p - gv);
}

// Material físico de Bevy, con sus luces y sombras. `p0`: emisivo; `p1`: metal, rugosidad y chapa.
fn solid(i: VOut, it: Item) -> vec4<f32> {
    let v = pbr_functions::calculate_view(i.world, false);
    var n = normalize(i.nrm);
#ifdef SOLID_ALPHA
    if (dot(n, v) < 0.0) { n = -n; }
#endif
    var albedo = it.color.rgb * i.col.rgb;
    var glow = 1.0;
    if (it.p1.z > 0.5) {
        // Chapa de estación: placas hexagonales con juntas encima y franjas en los costados. El emisivo solo
        // enciende las juntas y alguna placa suelta.
        if (n.y > 0.7) {
            let h = hexp(i.world.xz * 0.62);
            let seam = ss(0.05, 0.0, h.x);
            let id = round(h.yz * 4.0);
            let vary = hash1(id.x * 12.9898 + id.y * 78.233);
            albedo = albedo * (0.75 + 0.5 * vary) * (1.0 - 0.55 * seam);
            glow = seam * 0.38 + ss(0.9, 1.0, vary) * ss(0.02, 0.12, h.x) * 0.22;
        } else {
            let band = fract(i.world.y * 2.6);
            albedo = albedo * (0.7 + 0.3 * step(0.5, band));
            glow = ss(0.08, 0.0, abs(band - 0.5)) * 0.8;
        }
    }
    var pbr = pbr_types::pbr_input_new();
    pbr.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT;
    pbr.material.base_color = vec4<f32>(albedo, it.color.a);
    pbr.material.metallic = it.p1.x;
    // El juego da la rugosidad del microrrelieve; Bevy la eleva al cuadrado.
    pbr.material.perceptual_roughness = sqrt(clamp(it.p1.y, 0.05, 1.0));
    pbr.frag_coord = i.clip;
    pbr.world_position = i.world;
    pbr.world_normal = n;
    pbr.N = n;
    pbr.V = v;
    let lit = pbr_functions::apply_pbr_lighting(pbr).rgb;
    let own = it.p0.rgb * it.p0.w + i.col.rgb * i.col.a;
    return vec4<f32>(fogged(lit + own * glow, i.world.xyz), it.color.a);
}

fn modf1(x: f32, y: f32) -> f32 { return x - y * floor(x / y); }

fn hex_edge(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    p.x = p.x * 0.57735 * 2.0;
    p.y = p.y + modf1(floor(p.x), 2.0) * 0.5;
    p = abs(fract(p) - vec2<f32>(0.5));
    return abs(max(p.x * 1.5 + p.y, p.y * 2.0) - 1.0);
}

fn grid(i: VOut, it: Item) -> vec4<f32> {
    let uv = i.world.xz;
    let dist = length(uv);
    let lines = ss(0.065, 0.0, hex_edge(uv * 0.55)) * 0.8 + ss(0.035, 0.0, hex_edge(uv * 2.2)) * 0.035;
    let fade = ss(46.0, 14.0, dist);
    let centre = exp(-dist * 0.11) * 0.12;
    return vec4<f32>(it.color.rgb * (lines + centre), clamp((lines * 0.3 + centre) * fade, 0.0, 0.34));
}

fn beam(i: VOut, it: Item) -> vec4<f32> {
    // El cilindro unitario va de y = -0.5 a 0.5: 0 en el origen del rayo, 1 en su destino.
    let y = i.local.y + 0.5;
    let t = now() * it.p0.x;
    let flow = fract(y * 3.0 - t);
    let packet = ss(0.0, 0.12, flow) * ss(0.42, 0.12, flow);
    let flow2 = fract(y * 7.0 - t * 1.7);
    let packet2 = ss(0.0, 0.06, flow2) * ss(0.2, 0.06, flow2);
    let ends = ss(0.0, 0.05, y) * ss(1.0, 0.95, y);
    let glow = (0.3 + packet * 1.6 + packet2 * 0.9) * it.p0.y;
    return vec4<f32>(it.color.rgb * glow, clamp(glow * 0.6 * ends, 0.0, 1.0));
}

fn hologram(i: VOut, it: Item) -> vec4<f32> {
    let t = now();
    let glitch = it.p0.y;
    let v = normalize(view.world_position - i.world.xyz);
    let fresnel = pow(1.0 - abs(dot(normalize(i.nrm), v)), 2.2);
    let scan = 0.82 + 0.18 * sin(i.world.y * 90.0 - t * 6.0);
    var flicker = 0.93 + 0.07 * sin(t * 37.0 + i.world.x * 10.0);
    var col = it.color.rgb;
    if (glitch > 0.01) {
        col = mix(col, vec3<f32>(1.0, 0.28, 0.2), glitch * 0.65);
        flicker = flicker * (0.75 + 0.25 * step(0.5, fract(t * 24.0)));
    }
    let alpha = (0.16 + fresnel * 0.95) * scan * flicker * it.color.a;
    return vec4<f32>(col * (it.p0.x * (0.45 + fresnel * 1.7)), alpha);
}

fn h3(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2<f32>(0.0, 1.0);
    let a = mix(mix(h3(i), h3(i + e.yxx), u.x), mix(h3(i + e.xyx), h3(i + e.yyx), u.x), u.y);
    let b = mix(mix(h3(i + e.xxy), h3(i + e.yxy), u.x), mix(h3(i + e.xyy), h3(i + e.yyy), u.x), u.y);
    return mix(a, b, u.z);
}

fn fbm(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var a = 0.5;
    var s = 0.0;
    for (var k = 0; k < 5; k = k + 1) {
        s = s + a * vnoise(p);
        p = p * 2.03 + vec3<f32>(17.0, 5.0, 9.0);
        a = a * 0.5;
    }
    return s;
}

// Nebulosa violeta y turquesa con vetas ámbar, por debajo del umbral del resplandor para no competir con la interfaz.
fn sky(i: VOut, it: Item) -> vec4<f32> {
    let d = normalize(i.world.xyz - view.world_position);
    let n = fbm(d * 2.4 + vec3<f32>(3.1, 0.0, 1.7));
    let n2 = fbm(d * 5.2 + vec3<f32>(11.0, 4.0, 2.0));
    let wave = d.y - 0.22 - 0.28 * sin(d.x * 2.1 + d.z * 1.3);
    let band = exp(-wave * wave * 5.5);
    let cloud = ss(0.38, 0.8, n) * (0.25 + 0.75 * band);
    var col = mix(vec3<f32>(0.30, 0.10, 0.70), vec3<f32>(0.04, 0.42, 0.62), n2) * cloud * 0.20;
    col = col + vec3<f32>(0.9, 0.45, 0.12) * ss(0.30, 0.55, n * n2 * 1.9) * band * 0.10;
    col = col + vec3<f32>(0.012, 0.024, 0.06) * (1.0 - abs(d.y));
    return vec4<f32>(col * it.color.rgb, it.color.a);
}

@fragment
fn fragment(i: VOut) -> @location(0) vec4<f32> {
    let it = items[i.tag];
#ifdef SOLID
    return solid(i, it);
#endif
#ifdef SOLID_ALPHA
    return solid(i, it);
#endif
#ifdef BASIC
    return vec4<f32>(fogged(it.color.rgb, i.world.xyz), 1.0);
#endif
#ifdef BASIC_ADD
    return it.color;
#endif
#ifdef FLOOR
    return grid(i, it);
#endif
#ifdef HOLOGRAM
    return hologram(i, it);
#endif
#ifdef BEAM
    return beam(i, it);
#endif
#ifdef SPRITE
    // Un disco con el borde suave.
    return vec4<f32>(it.color.rgb, it.color.a * ss(0.5, 0.05, length(i.local.xy)));
#endif
#ifdef SKY
    return sky(i, it);
#endif
}
