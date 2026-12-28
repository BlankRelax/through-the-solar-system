// Ring brightness from a texture strip (Saturn) or procedural bands, lit
// from whichever side faces the Sun, with the planet's shadow across it.

in vec2 v_xz;
in vec3 v_world;
in float v_logz;

uniform vec2 u_radii;
uniform int u_hasTex;
uniform sampler2D u_ringTex;
uniform vec3 u_color;
uniform float u_opacity;
uniform vec3 u_sun;
uniform vec3 u_center;
uniform float u_planetR;
uniform float u_flattening;  // the planet's polar radius over its equatorial one
uniform vec3 u_normal;
uniform float u_logF;

out vec4 o_color;

void main() {
  gl_FragDepth = log2(v_logz) * u_logF;
  float t = (length(v_xz) - u_radii.x) / (u_radii.y - u_radii.x);
  // Procedural ringlets, and how far their phase turns across a pixel. Below
  // about four pixels a band they fade, and by two, where they would alias
  // into moiré, only their average is left (mipmaps do the same for Saturn's
  // texture). Found before the discard, while every pixel of the quad runs.
  float phase = t * 70.0 + sin(t * 13.0) * 3.0;
  float resolved = 1.0 - smoothstep(1.5, 3.0, fwidth(phase));
  if (t < 0.0 || t > 1.0) discard;
  vec4 c;
  if (u_hasTex == 1) {
    c = texture(u_ringTex, vec2(t, 0.5));
  } else {
    float bands = 0.55 + 0.45 * resolved * sin(phase);
    c = vec4(u_color, bands * smoothstep(0.0, 0.08, t) * smoothstep(1.0, 0.92, t));
  }
  vec3 L = normalize(u_sun - v_world);
  float sunSide = dot(L, u_normal);
  float viewSide = dot(-v_world, u_normal);
  // Ring particles scatter light well even when the Sun is low over the
  // rings; the unlit face glows only where the rings are thin.
  float lit = 0.3 + 0.7 * pow(abs(sunSide), 0.3);
  if (sunSide * viewSide < 0.0) lit *= 0.6 * (1.0 - c.a * 0.55);  // the unlit face
  // The planet's shadow is the flattened planet's: Saturn is a tenth
  // shorter pole to pole than across, and a sphere's shadow reached 8%
  // further along the rings when the Sun stood 27° over them, at a
  // solstice, and was 8% too wide. Space is stretched along the pole
  // until the spheroid is a sphere, which carries rays to rays and the
  // ring plane to itself, and the sphere's test is made there; the
  // fragment's offset from the centre lies in that plane, so it is
  // unchanged, and only the ray's direction stretches.
  vec3 oc = u_center - v_world;
  vec3 Ls = normalize(L + u_normal * (dot(L, u_normal) * (1.0 / u_flattening - 1.0)));
  float s = dot(oc, Ls);
  if (s > 0.0) lit *= mix(0.05, 1.0, smoothstep(u_planetR * 0.97, u_planetR * 1.02, length(oc - Ls * s)));
  o_color = vec4(c.rgb * lit * 1.15, c.a * u_opacity);
}
