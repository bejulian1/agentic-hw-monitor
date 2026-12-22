// Bitene: tre rader av matrisen, utseendet og den maalte varmen.
// look: utheving, synlighet, nummer (plukking) og flagg.
struct Piece {
  vec4 r0;
  vec4 r1;
  vec4 r2;
  vec4 look;
  vec4 heat;
};
layout(std140) uniform Pieces {
  Piece u_piece[200];
};
// Flaggene dette passet tegner. Andre biter faar alle hjornene i ett punkt.
uniform int u_want;
