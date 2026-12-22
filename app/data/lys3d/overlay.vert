#version 300 es
// Agentic HW Monitor, kretskortet: merking av komponenter og baner.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec3 a_pos;
layout(location=2) in vec2 a_uv;
uniform mat4 u_model;
uniform mat4 u_vp;
out vec2 v_uv;
void main() {
  v_uv = a_uv;
  gl_Position = u_vp * u_model * vec4(a_pos, 1.0);
}
