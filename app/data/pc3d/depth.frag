#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision mediump float;
uniform vec3 u_id;
out vec4 o;
void main() {
  o = vec4(u_id, 1.0);
}
