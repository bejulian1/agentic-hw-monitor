#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision highp float;
in vec4 v_d;
in float v_edge;
uniform float u_half;
uniform float u_phase;
uniform float u_gap;
uniform float u_alpha;
uniform vec3 u_air[3];
out vec4 o;
void main() {
  float x = abs(v_d.x);
  float px = max(fwidth(v_d.x), 1e-4);
  float core = 1.0 - smoothstep(max(0.7, px * 0.8) - px * 0.5, max(0.7, px * 0.8) + px * 0.5, x);
  // Pilene: spissen gaar foran, og armene faller bakover.
  float s = v_d.y + x * 1.15 - u_phase;
  float aa = max(fwidth(s), 1e-4);
  float d = mod(s, u_gap);
  float t = max(3.0, aa * 1.6);
  float arrow = smoothstep(0.0, aa, d) * (1.0 - smoothstep(t, t + aa, d)) * (1.0 - smoothstep(u_half - 1.0 - px, u_half - 1.0, x));
  float ends = smoothstep(0.0, 26.0, v_d.y) * smoothstep(0.0, 26.0, v_d.z);
  float a = max(core * 0.62, arrow) * ends * v_edge * u_alpha;
  float w = clamp(v_d.w, 0.0, 1.0) * 2.0;
  vec3 c = w < 1.0 ? mix(u_air[0], u_air[1], w) : mix(u_air[1], u_air[2], w - 1.0);
  // En svak moerk kant skiller linjen fra lyse deler bak.
  float rim = (1.0 - smoothstep(0.8, 3.0, x)) * 0.34 * ends * v_edge * u_alpha;
  o = vec4(c * a, max(a, rim));
}
