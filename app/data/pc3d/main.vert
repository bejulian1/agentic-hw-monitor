#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec3 a_pos;
layout(location=1) in vec4 a_nrm;
layout(location=2) in vec2 a_uv;
layout(location=3) in uint a_mat;
layout(location=4) in uint a_piece;
#include pieces.glsl
uniform mat4 u_vp;
uniform mat4 u_lvp;
out vec3 v_w;
out vec3 v_n;
out vec2 v_uv;
out vec3 v_l;
out vec3 v_ln;
out vec4 v_ls;
flat out int v_m;
flat out vec2 v_look;
flat out vec4 v_heat;
void main() {
  Piece p = u_piece[a_piece];
  vec4 q = vec4(a_pos, 1.0);
  vec4 w = vec4(dot(p.r0, q), dot(p.r1, q), dot(p.r2, q), 1.0);
  // Kofaktormatrisen er den inverse transponerte, skalert: normalene normeres.
  vec3 a = vec3(p.r0.x, p.r1.x, p.r2.x);
  vec3 b = vec3(p.r0.y, p.r1.y, p.r2.y);
  vec3 c = vec3(p.r0.z, p.r1.z, p.r2.z);
  v_n = cross(b, c) * a_nrm.x + cross(c, a) * a_nrm.y + cross(a, b) * a_nrm.z;
  v_w = w.xyz;
  v_uv = a_uv;
  v_l = a_pos;
  v_ln = a_nrm.xyz;
  v_ls = u_lvp * w;
  v_m = int(a_mat);
  v_look = p.look.xy;
  v_heat = p.heat;
  gl_Position = (int(p.look.w + 0.5) & u_want) == 0 ? vec4(2.0, 2.0, 2.0, 1.0) : u_vp * w;
}
