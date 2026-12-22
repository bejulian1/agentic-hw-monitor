#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec3 a_pos;
layout(location=1) in vec3 a_nrm;
layout(location=2) in vec2 a_uv;
layout(location=3) in float a_mat;
uniform mat4 u_model;
uniform mat3 u_nmat;
uniform mat4 u_vp;
uniform mat4 u_lvp;
out vec3 v_w;
out vec3 v_n;
out vec2 v_uv;
out vec3 v_l;
out vec3 v_ln;
out vec4 v_ls;
flat out int v_m;
void main() {
  vec4 w = u_model * vec4(a_pos, 1.0);
  v_w = w.xyz;
  v_n = u_nmat * a_nrm;
  v_uv = a_uv;
  v_l = a_pos;
  v_ln = a_nrm;
  v_ls = u_lvp * w;
  v_m = int(a_mat + 0.5);
  gl_Position = u_vp * w;
}
