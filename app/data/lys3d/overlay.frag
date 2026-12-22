#version 300 es
// Agentic HW Monitor, kretskortet: merking av komponenter og baner.
// v_uv.x er lengden langs banen i mm (negativ for rammer), v_uv.y er -1 til 1 paa tvers.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision highp float;
in vec2 v_uv;
uniform vec3 u_color;
uniform float u_alpha;
uniform float u_reveal;
uniform float u_period;
out vec4 o;
void main() {
  vec3 c = u_color;
  float a = u_alpha;
  if (v_uv.x >= 0.0) {
    if (v_uv.x > u_reveal) discard;
    float s = (v_uv.x - abs(v_uv.y) * u_period * 0.28) / u_period;
    float w = fwidth(s) + 1e-4;
    float f = abs(fract(s) - 0.5);
    c = mix(c * 0.62, mix(c, vec3(1.0), 0.45), 1.0 - smoothstep(0.17 - w, 0.17 + w, f));
    a *= 1.0 - smoothstep(0.86, 1.0, abs(v_uv.y)) * 0.6;
  }
  o = vec4(c, a);
}
