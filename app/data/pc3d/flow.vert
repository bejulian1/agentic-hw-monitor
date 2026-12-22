#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec3 a_pos;
layout(location=1) in vec3 a_tan;
// Side, avstand fra starten, avstand til enden og varme.
layout(location=2) in vec4 a_d;
uniform mat4 u_vp;
uniform vec3 u_cam;
uniform float u_half;
uniform float u_px;
out vec4 v_d;
out float v_edge;
void main() {
  vec3 c = u_cam - a_pos;
  float dist = length(c);
  vec3 s = cross(a_tan, c / dist);
  float l = length(s);
  // Smale baand paa lang avstand blir aldri smalere enn noen faa piksler.
  float h = max(u_half, u_px * dist * 5.0);
  v_d = vec4(a_d.x * h, a_d.yzw);
  v_edge = smoothstep(0.06, 0.3, l);
  gl_Position = u_vp * vec4(a_pos + s / max(l, 1e-4) * a_d.x * h, 1.0);
}
