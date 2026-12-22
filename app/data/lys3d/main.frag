#version 300 es
// Agentic HW Monitor, 3D-kortet paa Lys. Port av web/js/lys3d/gl/renderer.js (WebGL 2),
// uendret bortsett fra at renderer.rs setter inn lys.glsl ved include-linjen.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision highp float;
in vec3 v_w;
in vec3 v_n;
in vec2 v_uv;
in vec3 v_l;
flat in int v_led;
uniform vec3 u_color;
uniform float u_rough;
uniform int u_finish;
uniform float u_metal;
uniform float u_alpha;
uniform sampler2D u_map;
uniform float u_useMap;
uniform float u_alphaTest;
uniform float u_double;
uniform vec4 u_holes[2];
uniform float u_highlight;
uniform vec3 u_accent;
uniform vec3 u_led[56];
uniform vec3 u_zoneGain;
uniform vec3 u_cam;
uniform vec3 u_keyDir;
uniform vec3 u_keyCol;
uniform vec3 u_fillDir;
uniform vec3 u_fillCol;
uniform vec3 u_rimDir;
uniform vec3 u_rimCol;
uniform vec3 u_sky;
uniform vec3 u_ground;
uniform float u_exposure;
uniform float u_ledDiffuse;
uniform float u_env;
// Kretskortet: loddemaske, flate, leder, metall og silketrykk (lineaere farger).
uniform vec3 u_pcb[5];
uniform vec2 u_mapSize;
// Merkede komponenter som bokser i kortets millimeter, og dempingen av resten.
uniform vec3 u_selA[32];
uniform vec3 u_selB[32];
uniform int u_selCount;
uniform float u_dim;
#include lys.glsl
out vec4 o;

vec3 envLight(vec3 R, float r) {
  float y = R.y;
  vec3 c = mix(u_ground, u_sky, smoothstep(-0.3, 0.5, y));
  float w = 0.03 + r * 0.55;
  c += u_keyCol * 0.55 * smoothstep(1.0 - w, 1.0 - w * 0.2, max(dot(R, u_keyDir), 0.0));
  c += u_fillCol * 0.9 * smoothstep(1.0 - w * 1.6, 1.0 - w * 0.3, max(dot(R, u_fillDir), 0.0));
  c += u_rimCol * 0.6 * smoothstep(1.0 - w * 1.6, 1.0 - w * 0.3, max(dot(R, u_rimDir), 0.0));
  float horizon = (y - 0.08) / (0.05 + r * 0.4);
  c += vec3(0.07) * exp(-horizon * horizon);
  float strip = abs(R.x + 0.54 * R.y - 0.14);
  c += vec3(0.38, 0.44, 0.52) * (1.0 - smoothstep(0.04, 0.21 + r * 0.6, strip)) * (1.0 - r);
  return c;
}
vec3 aces(vec3 x) {
  return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}
// Skarpere kanter naar teksturen forstorres: dekningen gjores brattere rundt 0.5.
vec4 crisp(vec4 v, float mag) {
  return clamp((v - 0.5) * mag + 0.5, 0.0, 1.0);
}
float relief(vec2 uv) {
  vec4 t = texture(u_map, uv);
  return t.r * 0.55 + t.g * 0.45 + smoothstep(0.55, 0.95, t.a) * 0.3 - smoothstep(0.45, 0.1, t.a) * 1.1 + t.b * 0.12;
}
vec3 dirLight(vec3 L, vec3 C, vec3 N, vec3 V, vec3 diff, vec3 F0, float shin) {
  float ndl = max(dot(N, L), 0.0);
  vec3 H = normalize(L + V);
  float spec = (shin + 8.0) / 25.0 * pow(max(dot(N, H), 0.0), shin);
  vec3 F = F0 + (1.0 - F0) * pow(1.0 - max(dot(H, V), 0.0), 5.0);
  return C * ndl * (diff + F * spec);
}
void main() {
  for (int i = 0; i < 2; i++) {
    if (u_holes[i].w > 0.5 && distance(v_l.xy, u_holes[i].xy) < u_holes[i].z) discard;
  }
  vec4 tex = u_useMap > 0.5 ? texture(u_map, v_uv) : vec4(1.0);
  if (tex.a < u_alphaTest) discard;
  if (u_finish == 3) {
    float footprint = fwidth(v_uv.x);
    float band = 0.5 + 0.5 * cos(6.2831853 * (v_uv.x - 0.08));
    vec3 filtered = vec3(0.13, 0.15, 0.17) + 0.41 * band * band;
    filtered = mix(filtered, vec3(0.28, 0.30, 0.32), smoothstep(0.26, 0.48, footprint));
    tex.rgb = mix(tex.rgb, filtered, smoothstep(0.09, 0.21, footprint));
  }
  vec3 albedo = u_finish == 1 ? vec3(0.0) : u_color * pow(tex.rgb, vec3(2.2));
  vec3 N = normalize(v_n);
  if (u_double > 0.5 && !gl_FrontFacing) N = -N;
  vec3 V = normalize(u_cam - v_w);
  float rough = clamp(u_rough, 0.05, 1.0);
  float metal = u_metal;
  if (u_finish == 1) {
    vec2 px = max(fwidth(v_uv) * u_mapSize, vec2(1e-3));
    float scale = max(px.x, px.y);
    float mag = clamp(1.0 / scale, 1.0, 7.0);
    vec4 c = crisp(tex, mag);
    c.a = mag > 1.0 ? tex.a : c.a;
    float plane = smoothstep(0.62, 0.88, tex.a);
    float hole = 1.0 - smoothstep(0.08, 0.42, tex.a);
    albedo = mix(u_pcb[0], u_pcb[1], plane);
    albedo = mix(albedo, u_pcb[2], c.r);
    // Glassfiberveven skinner saa vidt gjennom masken paa naert hold.
    float near = smoothstep(0.55, 0.12, scale);
    vec2 weave = sin(v_l.xy * 11.0);
    albedo *= 1.0 + near * 0.05 * weave.x * weave.y;
    float bare = c.g * (1.0 - hole);
    albedo = mix(albedo, u_pcb[3], bare);
    albedo = mix(albedo, u_pcb[4], c.b * 0.92);
    albedo *= 1.0 - hole * 0.94;
    metal = bare * 0.9 * (1.0 - c.b);
    rough = mix(0.36 - 0.06 * c.r, 0.3, bare);
    rough = mix(rough, 0.72, max(c.b, hole));
    vec2 e = 0.75 / u_mapSize;
    float side = v_n.z >= 0.0 ? 1.0 : -1.0;
    vec2 grad = vec2(relief(v_uv + vec2(e.x, 0.0)) - relief(v_uv - vec2(e.x, 0.0)), relief(v_uv + vec2(0.0, e.y)) - relief(v_uv - vec2(0.0, e.y)));
    float strength = 0.85 * smoothstep(1.6, 0.35, scale);
    N = normalize(N - vec3(grad.x * side, grad.y, 0.0) * strength);
  } else if (u_finish == 2) {
    rough += (1.0 - tex.r) * 0.52;
    N = normalize(N + vec3(0.0, (tex.g - 0.97) * 0.32, 0.0));
  }
  float r4 = rough * rough * rough * rough;
  float shin = clamp(2.0 / (r4 + 1e-4) - 2.0, 1.0, 2048.0);
  vec3 F0 = mix(vec3(0.04), albedo, metal);
  vec3 diff = albedo * (1.0 - metal);
  float sh = mix(0.12, 1.0, shadowAt(v_ls, 1.55));
  vec3 col = diff * mix(u_ground, u_sky, N.y * 0.5 + 0.5) * 1.6;
  col += dirLight(u_keyDir, u_keyCol * sh, N, V, diff, F0, shin);
  col += dirLight(u_fillDir, u_fillCol, N, V, diff, F0, shin);
  col += dirLight(u_rimDir, u_rimCol, N, V, diff, F0, shin);
  float ndv = clamp(dot(N, V), 0.0, 1.0);
  vec3 Fe = F0 + (max(vec3(1.0 - rough), F0) - F0) * pow(1.0 - ndv, 5.0);
  col += envLight(reflect(-V, N), rough) * Fe * mix(1.0, 0.6, rough) * mix(0.6, 1.0, sh) * u_env;
  col += ledLights(v_w, N, diff, F0, shin, V);
  if (v_led >= 0) {
    float g = v_led < 20 ? u_zoneGain.x : (v_led < 38 ? u_zoneGain.y : u_zoneGain.z);
    vec3 e = u_led[v_led] * g;
    // Diffusoren: fargen slaar igjennom, med en lysere kjerne naar den er sterk.
    col = col * (1.0 - u_ledDiffuse * 0.66) + e * (1.55 + 0.7 * ndv) + vec3(dot(e, vec3(0.045))) * ndv;
  }
  if (u_dim > 0.0 || u_selCount > 0) {
    float inside = 0.0;
    for (int i = 0; i < u_selCount; i++) {
      vec3 d = max(u_selA[i] - v_l, v_l - u_selB[i]);
      float m = max(d.x, max(d.y, d.z));
      if (m < 0.06) inside = 1.0;
    }
    float quiet = u_dim * (1.0 - inside);
    col = mix(col, vec3(dot(col, vec3(0.3, 0.55, 0.15))) * 0.8, quiet * 0.45) * (1.0 - quiet * 0.5);
    col += inside * u_accent * (u_finish == 1 ? 0.0 : 0.10 + 0.5 * pow(1.0 - ndv, 2.0));
  }
  col += u_highlight * u_accent * (0.14 + 0.65 * pow(1.0 - ndv, 2.0));
  col = aces(col * u_exposure);
  o = vec4(pow(col, vec3(1.0 / 2.2)), u_alpha);
}
