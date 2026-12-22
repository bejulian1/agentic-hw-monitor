#version 300 es
// Agentic HW Monitor, PC-modellen paa PC-visning.
// Bare ASCII, uten apostrofer: noen GLSL-kompilatorer avviser andre tegn.
layout(location=0) in vec3 a_pos;
layout(location=4) in uint a_piece;
#include pieces.glsl
uniform mat4 u_vp;
// 0 bare dybde, 1 masken til konturen, 2 nummeret til plukking, 3 varmen.
uniform int u_mode;
flat out vec4 v_id;
void main() {
  Piece p = u_piece[a_piece];
  vec4 q = vec4(a_pos, 1.0);
  int f = int(p.look.w + 0.5);
  v_id = vec4(0.0, 0.0, 0.0, 1.0);
  if (u_mode == 1) v_id.xy = vec2((f & 64) != 0 ? 1.0 : 0.0, (f & 128) != 0 ? 1.0 : 0.0);
  if (u_mode == 2) v_id.xy = vec2(mod(p.look.z, 256.0), floor(p.look.z / 256.0)) / 255.0;
  if (u_mode == 3) v_id = vec4(pow(p.heat.rgb, vec3(1.0 / 2.2)), 1.0);
  gl_Position = (f & u_want) == 0 ? vec4(2.0, 2.0, 2.0, 1.0) : u_vp * vec4(dot(p.r0, q), dot(p.r1, q), dot(p.r2, q), 1.0);
}
