#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec2 a_c;
out vec2 v_uv;
void main() {
  v_uv = a_c * 0.5 + 0.5;
  gl_Position = vec4(a_c, 0.0, 1.0);
}
