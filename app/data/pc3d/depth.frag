#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
precision highp float;
precision highp int;
flat in vec4 v_id;
uniform float u_alpha;
out vec4 o;
void main() {
  o = v_id * u_alpha;
}
