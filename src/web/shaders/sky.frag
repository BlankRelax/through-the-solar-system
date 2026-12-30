// The Milky Way, sampled in galactic coordinates so it lies where it
// really does on the sky. The map is already as bright as the backdrop
// should be (see TEXTURES.md), so its colours are drawn as they are. It
// holds the diffuse glow alone: its stars are drawn as points with the
// background stars (mesh::milky_way_stars), since a texel is a blurred
// blob here, and a streak toward the poles of the map.

in vec2 v_ndc;

uniform mat4 u_invViewProj;
uniform mat3 u_toGalactic;
uniform sampler2D u_tex;

out vec4 o_color;

void main() {
  // The view has no translation, so the unprojected point lies along the
  // ray whatever its w: normalising it needs no division.
  vec4 w = u_invViewProj * vec4(v_ndc, 1.0, 1.0);
  vec3 g = u_toGalactic * normalize(w.xyz);
  float l = atan(g.y, g.x);
  float b = asin(clamp(g.z, -1.0, 1.0));
  // The map is laid out for viewing from inside, galactic centre in the
  // middle and south at the top (the Magellanic Clouds are in its upper
  // half), so longitude runs leftward and latitude downward.
  vec2 uv = vec2(0.5 - l / 6.2831853, 0.5 + b / 3.14159265);
  vec3 c = textureLod(u_tex, uv, 0.0).rgb;
  o_color = vec4(c, 1.0);
}
