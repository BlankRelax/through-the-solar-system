// Dots for bodies too small to see, the spacecraft, the dashed ring of a
// hypothetical world and the selection mark: one camera-facing quad per
// marker, sized in pixels. (Points would be clamped to the GPU's largest
// point size, which the ring around a nearby ghost planet exceeds.)

layout(location = 0) in vec3 a_pos;     // relative to the camera
layout(location = 1) in vec4 a_style;   // colour, size in device pixels
layout(location = 2) in float a_shape;  // 0 dot, 1 spacecraft, 2 hypothetical, 3 selection

uniform mat4 u_viewProj;
uniform vec2 u_viewport;  // device pixels

out vec2 v_coord;   // where in the quad, -0.5..0.5
out vec3 v_color;
out float v_shape;
out float v_logz;

void main() {
  vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1)) - 0.5;
  vec4 clip = u_viewProj * vec4(a_pos, 1.0);
  clip.xy += c * a_style.w * 2.0 / u_viewport * clip.w;
  gl_Position = clip;
  v_logz = 1.0 + clip.w;
  v_coord = c;
  v_color = a_style.rgb;
  v_shape = a_shape;
}
