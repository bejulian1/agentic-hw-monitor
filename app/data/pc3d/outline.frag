#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision mediump float;
in vec2 v_uv;
uniform sampler2D u_mask;
uniform vec2 u_px;
uniform vec3 u_col;
out vec4 o;
void main() {
  // Roed kanal: valgt. Groenn: under pekeren. Kanten utenfor flaten tegnes.
  vec2 c = texture(u_mask, v_uv).rg;
  vec2 m = vec2(0.0);
  vec2 s = vec2(0.0);
  for (int i = 0; i < 16; i++) {
    float a = float(i) * 0.3926991;
    vec2 d = vec2(cos(a), sin(a));
    m = max(m, texture(u_mask, v_uv + d * u_px * 1.8).rg);
    s += texture(u_mask, v_uv + d * u_px * 4.5).rg / 16.0;
  }
  float e = max((1.0 - c.r) * max(m.r, s.r * 0.55), (1.0 - c.g) * m.g * 0.6);
  o = vec4(u_col * e, e);
}
