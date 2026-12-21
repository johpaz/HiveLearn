struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) dir: vec3<f32>,
  @location(1) color: vec4<f32>,
};

@vertex fn vs(v: VIn) -> VOut {
  let w = model_of(v) * vec4<f32>(v.pos, 1.0);
  var o: VOut;
  o.clip = g.vp * w;
  o.dir = w.xyz - g.eye.xyz;
  o.color = v.color;
  return o;
}

fn h3(p: vec3<f32>) -> f32 {
  return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn vnoise(p: vec3<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  let a = mix(mix(h3(i), h3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x), mix(h3(i + vec3<f32>(0.0, 1.0, 0.0)), h3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y);
  let b = mix(mix(h3(i + vec3<f32>(0.0, 0.0, 1.0)), h3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x), mix(h3(i + vec3<f32>(0.0, 1.0, 1.0)), h3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y);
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

// Cielo: una banda de nebulosa violeta y turquesa con vetas ámbar sobre un degradado tenue. Aditivo y por debajo
// del umbral del resplandor, para que no compita con la interfaz.
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
  let d = normalize(i.dir);
  let n = fbm(d * 2.4 + vec3<f32>(3.1, 0.0, 1.7));
  let n2 = fbm(d * 5.2 + vec3<f32>(11.0, 4.0, 2.0));
  let wave = d.y - 0.22 - 0.28 * sin(d.x * 2.1 + d.z * 1.3);
  let band = exp(-wave * wave * 5.5);
  let cloud = ss(0.38, 0.8, n) * (0.25 + 0.75 * band);
  var col = mix(vec3<f32>(0.30, 0.10, 0.70), vec3<f32>(0.04, 0.42, 0.62), n2) * cloud * 0.20;
  col = col + vec3<f32>(0.9, 0.45, 0.12) * ss(0.30, 0.55, n * n2 * 1.9) * band * 0.10;
  col = col + vec3<f32>(0.012, 0.024, 0.06) * (1.0 - abs(d.y));
  return vec4<f32>(col * i.color.rgb, i.color.a);
}
