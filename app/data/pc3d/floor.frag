#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision highp float;
in vec3 v_w;
in vec4 v_ls;
uniform vec3 u_center;
uniform float u_size;
uniform float u_alpha;
uniform float u_light;
uniform highp sampler2DShadow u_shadow;
uniform float u_shadowTexel;
out vec4 o;
float shadowAt(float soft) {
  vec3 p = v_ls.xyz / v_ls.w * 0.5 + 0.5;
  if (p.x < 0.0 || p.x > 1.0 || p.y < 0.0 || p.y > 1.0 || p.z > 1.0) return 1.0;
  float s = 0.0;
  float t = u_shadowTexel * soft;
  for (int i = -2; i <= 2; i++)
    for (int j = -2; j <= 2; j++)
      s += texture(u_shadow, vec3(p.xy + vec2(float(i), float(j)) * t, p.z - 0.0008));
  return s / 25.0;
}
void main() {
  float r = length(v_w.xz - u_center.xz) / u_size;
  float fade = (1.0 - smoothstep(0.12, 0.9, r)) * u_alpha;
  // Et svakt rutenett paa 50 mm gir maalestokk, som paa en arbeidstegning.
  vec2 g = v_w.xz / 50.0;
  vec2 w = fwidth(g);
  vec2 l = 1.0 - smoothstep(vec2(0.0), w * 1.4, abs(fract(g - 0.5) - 0.5));
  float grid = max(l.x, l.y) * (1.0 - smoothstep(0.15, 0.6, max(w.x, w.y)));
  float dark = (1.0 - shadowAt(3.0)) * 0.5 * fade;
  float a = grid * 0.055 * fade * u_light;
  o = vec4(vec3(a), dark);
}
