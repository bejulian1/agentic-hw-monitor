#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision highp float;
precision highp int;
in vec3 v_w;
in vec3 v_n;
in vec2 v_uv;
in vec3 v_l;
in vec3 v_ln;
in vec4 v_ls;
flat in int v_m;
// Utheving og synlighet, og fargen til en maalt temperatur (a: 1 er maalt).
flat in vec2 v_look;
flat in vec4 v_heat;
// Materialene: farge og ruhet; metall, monster, glod og tekstur.
uniform vec4 u_mA[68];
uniform vec4 u_mB[68];
uniform sampler2D u_board;
uniform sampler2D u_atlas;
uniform sampler2D u_lcd;
uniform sampler2D u_tags;
uniform highp sampler2DShadow u_shadow;
uniform float u_shadowTexel;
uniform float u_pass;
// 1 naar delene farges etter maalt temperatur, ellers 0.
uniform float u_heat;
uniform vec3 u_accent;
uniform vec3 u_led;
uniform int u_ledN;
uniform vec4 u_ledPos[8];
uniform vec3 u_cam;
uniform vec3 u_keyDir;
uniform vec3 u_keyCol;
uniform vec3 u_fillDir;
uniform vec3 u_fillCol;
uniform vec3 u_rimDir;
uniform vec3 u_rimCol;
uniform vec3 u_sky;
uniform vec3 u_ground;
out vec4 o;

float hash(vec2 p) {
  p = fract(p * vec2(123.34, 345.45));
  p += dot(p, p + 34.345);
  return fract(p.x * p.y);
}
float shadowAt(float soft) {
  vec3 p = v_ls.xyz / v_ls.w * 0.5 + 0.5;
  if (p.x < 0.0 || p.x > 1.0 || p.y < 0.0 || p.y > 1.0 || p.z > 1.0) return 1.0;
  float s = 0.0;
  float t = u_shadowTexel * soft;
  for (int i = -1; i <= 1; i++)
    for (int j = -1; j <= 1; j++)
      s += texture(u_shadow, vec3(p.xy + vec2(float(i), float(j)) * t, p.z - 0.0008));
  return s / 9.0;
}
vec3 envLight(vec3 R, float r) {
  float y = R.y;
  vec3 c = mix(u_ground, u_sky, smoothstep(-0.3, 0.5, y));
  float w = 0.03 + r * 0.55;
  c += u_keyCol * 0.5 * smoothstep(1.0 - w, 1.0 - w * 0.2, max(dot(R, u_keyDir), 0.0));
  c += u_fillCol * 0.9 * smoothstep(1.0 - w * 1.6, 1.0 - w * 0.3, max(dot(R, u_fillDir), 0.0));
  c += u_rimCol * 0.6 * smoothstep(1.0 - w * 1.6, 1.0 - w * 0.3, max(dot(R, u_rimDir), 0.0));
  c += vec3(0.07) * exp(-pow((y - 0.08) / (0.05 + r * 0.4), 2.0));
  return c;
}
vec3 aces(vec3 x) {
  return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}
vec3 dirLight(vec3 L, vec3 C, vec3 N, vec3 V, vec3 diff, vec3 F0, float shin) {
  float ndl = max(dot(N, L), 0.0);
  vec3 H = normalize(L + V);
  float spec = (shin + 8.0) / 25.0 * pow(max(dot(N, H), 0.0), shin);
  vec3 F = F0 + (1.0 - F0) * pow(1.0 - max(dot(H, V), 0.0), 5.0);
  return C * ndl * (diff + F * spec);
}
// Avstanden til naermeste hull i et trekantmonster.
float hexDist(vec2 p, float pitch) {
  vec2 s = vec2(1.0, 1.7320508) * pitch;
  vec2 a = mod(p, s) - s * 0.5;
  vec2 b = mod(p - s * 0.5, s) - s * 0.5;
  return sqrt(min(dot(a, a), dot(b, b)));
}
void main() {
  float highlight = v_look.x;
  float fade = v_look.y;
  vec4 A = u_mA[v_m];
  vec4 B = u_mB[v_m];
  vec3 albedo = pow(A.rgb, vec3(2.2));
  float rough = A.a;
  float metal = B.x;
  int kind = int(B.y + 0.5);
  vec3 groove = vec3(0.0);
  float alpha = 1.0;
  int tex = int(B.w + 0.5);
  // Teksturene leses alltid, saa de deriverte er gyldige.
  vec3 tb = texture(u_board, v_uv).rgb;
  vec3 ta = texture(u_atlas, v_uv).rgb;
  vec3 tl = texture(u_lcd, v_uv).rgb;
  vec3 tg = texture(u_tags, v_uv).rgb;
  if (tex == 1) albedo *= pow(tb, vec3(2.2));
  if (tex == 2) albedo *= pow(ta, vec3(2.2));
  if (tex == 3) albedo *= pow(tl, vec3(2.2));
  if (tex == 4) albedo *= pow(tg, vec3(2.2));

  // Planet monsteret ligger i, i millimeter.
  vec3 an = abs(v_ln);
  vec2 q = an.z >= an.x && an.z >= an.y ? v_l.xy : (an.x >= an.y ? v_l.zy : v_l.xz);
  vec2 fw = fwidth(q);
  float px = max(max(fw.x, fw.y), 1e-4);
  if (tex == 1) {
    // Kobber og tinn blenker litt mer enn loddemasken.
    float lum = dot(tb, vec3(0.333));
    rough = mix(0.46, 0.3, smoothstep(0.25, 0.7, lum));
    metal = 0.35 * smoothstep(0.55, 0.8, lum);
  }
  if (kind == 1) {
    float pitch = 5.0;
    float r = 1.95;
    float d = hexDist(q, pitch);
    float near = 1.0 - smoothstep(pitch * 0.22, pitch * 0.5, px);
    float hole = clamp((r - d) / px + 0.5, 0.0, 1.0);
    alpha = mix(0.45, 1.0 - hole, near);
    albedo *= mix(0.8, 1.0, near);
  } else if (kind == 2) {
    vec2 g = abs(fract(q / 1.6) - 0.5);
    float near = 1.0 - smoothstep(0.3, 0.9, px);
    float hole = smoothstep(0.36, 0.28, max(g.x, g.y));
    alpha = mix(0.62, mix(0.95, 0.28, hole), near);
  } else if (kind == 3) {
    float across = mod(q.y, 9.0);
    float rail = smoothstep(1.7 + px, 1.7, across);
    float saw = abs(fract(q.x / 2.4) * 2.0 - 1.0);
    float k = (across - 1.7) / 7.3;
    float d = abs(saw - k) * 1.2;
    float line = 1.0 - smoothstep(0.16, 0.16 + max(px, 0.12), d);
    float near = 1.0 - smoothstep(0.5, 1.3, px);
    float fins = mix(0.42, line, near);
    albedo *= mix(mix(0.16, 1.5, fins), 1.0, rail);
    rough = mix(0.6, 0.4, rail);
  } else if (kind == 4) {
    vec2 s = an.y > 0.7 ? q.yx : q;
    float n = hash(vec2(floor(s.y * 7.0), 3.0)) * 0.6 + hash(vec2(floor(s.y * 19.0), 7.0)) * 0.4;
    float near = 1.0 - smoothstep(0.08, 0.4, px);
    albedo *= 1.0 + (n - 0.5) * 0.16 * near;
    rough = clamp(rough + (n - 0.5) * 0.12 * near, 0.08, 1.0);
  } else if (kind == 5) {
    float f = abs(fract(q.x / 2.2) - 0.5) * 2.0;
    float line = smoothstep(0.55, 0.75, f);
    float near = 1.0 - smoothstep(0.4, 1.1, px);
    albedo *= mix(0.3, mix(0.1, 1.0, line), near);
  } else if (kind == 6) {
    vec2 u = vec2(v_uv.x * 14.0, v_uv.y * 0.72);
    float w = max(fwidth(v_uv.y) * 0.72, 1e-4);
    float a = sin((u.x + u.y) * 3.14159) * sin((u.x - u.y) * 3.14159);
    float near = 1.0 - smoothstep(0.35, 0.8, w);
    albedo *= 1.0 + 0.55 * a * near;
  } else if (kind == 7) {
    float n = hash(floor(q * 1.7) + floor(v_l.z));
    float near = 1.0 - smoothstep(0.15, 0.6, px);
    albedo *= 1.0 + (n - 0.5) * 0.1 * near;
  } else if (kind == 8) {
    vec2 c = floor(q / 2.54);
    float d = length(fract(q / 2.54) - 0.5) * 2.54;
    float on = step(0.8, hash(c + 11.0));
    float dot1 = on * smoothstep(0.5 + px, 0.5, d) * (1.0 - smoothstep(0.9, 2.2, px));
    float tr = step(0.5, hash(vec2(floor(q.y / 0.9), floor(q.x / 34.0)))) * (1.0 - smoothstep(0.25, 0.7, px));
    albedo = mix(albedo * (1.0 + 0.35 * tr), albedo * 0.6 + vec3(0.2), dot1);
    metal = mix(metal, 0.7, dot1);
    rough = mix(rough, 0.3, dot1);
  } else if (kind == 11) {
    // Karbonvev: to over, to under, med lys og skygge over hver bunt.
    vec2 g = q / 1.5;
    vec2 c = floor(g);
    vec2 f = fract(g) - 0.5;
    float warp = step(2.0, mod(c.x + c.y, 4.0));
    float bow = 1.0 - 2.6 * mix(f.x * f.x, f.y * f.y, warp);
    float strand = 0.88 + 0.12 * sin(mix(f.x, f.y, warp) * 32.0);
    float near = 1.0 - smoothstep(0.4, 1.3, px);
    albedo *= mix(0.8, mix(0.42, 1.55, warp) * bow * strand, near);
    rough = mix(0.34, mix(0.24, 0.46, warp), near);
  } else if (kind == 12) {
    // Silisium: felter med ulik struktur og en svak regnbueglans.
    vec2 b = floor(q / vec2(1.7, 1.25));
    float n = hash(b + 3.0);
    vec2 e = abs(fract(q / vec2(1.7, 1.25)) - 0.5);
    float lane = smoothstep(0.5, 0.45, max(e.x, e.y));
    vec3 tint = 0.5 + 0.5 * cos(6.2831 * (n * 0.16 + dot(normalize(u_cam - v_w), vec3(0.5, 0.3, 0.8)) * 0.9 + vec3(0.0, 0.33, 0.67)));
    float near = 1.0 - smoothstep(0.5, 1.6, px);
    albedo *= mix(0.9, (0.86 + 0.22 * n) * mix(0.72, 1.0, lane), near) * mix(vec3(1.0), tint * 1.25, 0.26);
  } else if (kind == 14) {
    // Magnetplaten er et speil med spor rundt: lyset samler seg i to kiler.
    vec2 du = dFdx(v_uv);
    vec2 dv = dFdy(v_uv);
    float det = du.x * dv.y - du.y * dv.x;
    vec3 U = (dFdx(v_w) * dv.y - dFdy(v_w) * du.y) * sign(det);
    vec3 W = (dFdy(v_w) * du.x - dFdx(v_w) * dv.x) * sign(det);
    vec3 out1 = normalize(normalize(U) * v_uv.x + normalize(W) * v_uv.y + vec3(1e-5));
    vec3 T = normalize(cross(normalize(v_n), out1));
    vec3 V0 = normalize(u_cam - v_w);
    float a = dot(T, normalize(u_keyDir + V0));
    float b = dot(T, normalize(u_fillDir + V0));
    float c = dot(T, normalize(u_rimDir + V0));
    groove = u_keyCol * pow(max(1.0 - a * a, 0.0), 90.0) * 0.34 + u_fillCol * pow(max(1.0 - b * b, 0.0), 60.0) * 0.5 + u_rimCol * pow(max(1.0 - c * c, 0.0), 120.0) * 0.5;
  } else if (kind == 15) {
    // Underlaget i en brikke: tette ledere, ingen loddepunkter.
    float tr = step(0.45, hash(vec2(floor(q.y / 0.42), floor(q.x / 7.0)))) * (1.0 - smoothstep(0.12, 0.4, px));
    albedo *= 1.0 + 0.22 * tr;
  }

  if (u_heat > 0.0) {
    // Fargen byttes, men lyst, moerkt, moenster og skrift staar igjen.
    float y = sqrt(max(dot(albedo, vec3(0.2126, 0.7152, 0.0722)), 0.0));
    vec3 grey = vec3(0.022 + 0.15 * y * y + 0.03 * y);
    vec3 warm = v_heat.rgb * (0.3 + 0.7 * min(y * 2.2, 1.0));
    warm = mix(warm, vec3(0.85), smoothstep(0.68, 1.0, y) * 0.75);
    albedo = mix(albedo, mix(grey, warm, v_heat.a), u_heat);
    metal *= 1.0 - 0.85 * u_heat;
    rough = mix(rough, max(rough, 0.5), u_heat);
    groove *= 1.0 - 0.8 * u_heat;
    tl = mix(tl, vec3(dot(tl, vec3(0.333)) * 0.6), u_heat);
  }

  vec3 N = normalize(v_n);
  vec3 V = normalize(u_cam - v_w);
  if (dot(N, V) < 0.0 && !gl_FrontFacing) N = -N;
  float ndv = max(dot(N, V), 0.0);
  float r4 = rough * rough * rough * rough;
  float shin = clamp(2.0 / (r4 + 1e-4) - 2.0, 1.0, 2048.0);
  vec3 F0 = mix(vec3(0.04), albedo, metal);
  vec3 diff = albedo * (1.0 - metal);
  vec3 R = reflect(-V, N);

  if (u_pass > 1.5) {
    // Herdet glass: nesten klart rett paa, blankt i skraa vinkel.
    float fr = 0.03 + 0.97 * pow(1.0 - ndv, 5.0);
    vec3 c = envLight(R, 0.04) * (0.22 + fr * 1.8);
    float sheen = smoothstep(0.02, 0.0, abs(fract((v_l.x * 0.7 + v_l.y) / 560.0) - 0.36) - 0.055);
    c += vec3(0.012) * sheen;
    float a = clamp(0.05 + fr * 0.5, 0.0, 0.6);
    vec3 g = aces(c);
    if (highlight > 0.0) { g += u_accent * 0.10 * highlight; a += 0.05 * highlight; }
    o = vec4(pow(g, vec3(1.0 / 2.2)) * clamp(0.26 + fr * 1.6, 0.0, 0.8), a) * fade;
    return;
  }

  float sh = shadowAt(1.4);
  vec3 col = diff * mix(u_ground, u_sky, N.y * 0.5 + 0.5) * 1.7;
  col += dirLight(u_keyDir, u_keyCol * sh, N, V, diff, F0, shin);
  col += dirLight(u_fillDir, u_fillCol * mix(0.55, 1.0, sh), N, V, diff, F0, shin);
  col += dirLight(u_rimDir, u_rimCol * mix(0.4, 1.0, sh), N, V, diff, F0, shin);
  vec3 Fe = F0 + (max(vec3(1.0 - rough), F0) - F0) * pow(1.0 - ndv, 5.0);
  col += envLight(R, rough) * Fe * mix(1.0, 0.6, rough) * mix(0.55, 1.0, sh) * 2.0;
  for (int i = 0; i < u_ledN; i++) {
    vec3 d = u_ledPos[i].xyz - v_w;
    float r = u_ledPos[i].w;
    float dist2 = dot(d, d);
    float att = 1.0 / (1.0 + dist2 * 6.0 / (r * r)) * (1.0 - smoothstep(r * r, r * r * 4.0, dist2));
    col += u_led * att * (diff + F0 * 0.4) * (0.35 + 0.65 * max(dot(N, normalize(d)), 0.0)) * 1.5;
  }
  if (kind == 9) {
    float e = max(max(u_led.r, u_led.g), u_led.b);
    col = col * mix(0.8, 0.35, e) + u_led * 1.9 + vec3(dot(u_led, vec3(0.333))) * 0.35;
  }
  if (kind == 13) col += albedo * 1.4;
  col += groove * mix(0.35, 1.0, sh);
  if (tex == 3) col = col * 0.5 + pow(tl, vec3(2.2)) * 1.5;
  col += v_heat.rgb * (v_heat.a * u_heat * 0.16);
  col += highlight * u_accent * (0.10 + 0.5 * pow(1.0 - ndv, 2.0));
  col = aces(col);
  if (u_pass > 0.5) {
    o = vec4(pow(col, vec3(1.0 / 2.2)) * alpha, alpha) * fade;
    return;
  }
  alpha *= fade;
  if (alpha < 0.12) discard;
  o = vec4(pow(col, vec3(1.0 / 2.2)), alpha);
}
