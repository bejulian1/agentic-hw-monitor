#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec3 a_pos;
uniform mat4 u_model;
uniform mat4 u_vp;
void main() {
  gl_Position = u_vp * u_model * vec4(a_pos, 1.0);
}
