#version 450

// Empties one cascade's tile of the shadow atlas (nothing in the way = 1) while the other tiles keep what they hold.
layout(location = 0) out float outDepth;

void main() { outDepth = 1.0; }
