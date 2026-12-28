#version 450

layout(location = 0) in vec4 v_depth;
layout(location = 0) out float outDepth;

void main() {
    // Per pixel: a distance or a depth worked out at the corners is wrong inside a large triangle, and light leaks through.
    outDepth = v_depth.w < 0.5 ? length(v_depth.xyz) : gl_FragCoord.z;
}
