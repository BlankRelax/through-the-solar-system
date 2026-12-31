// The glow of an atmosphere seen edge-on, just beyond a planet's limb.
// Drawn on the back faces of a slightly larger copy of the planet's
// spheroid, added to the scene.

in vec3 v_local;
in vec3 v_world;
in vec2 v_uv;
in float v_logz;

uniform vec3 u_center;
uniform vec3 u_normal;       // the pole
uniform float u_flattening;  // the planet's polar radius over its equatorial one
uniform float u_radius;      // the equatorial radius
uniform float u_thick;
uniform vec4 u_atmo;
uniform vec3 u_sun;
uniform float u_logF;

out vec4 o_color;

void main() {
  gl_FragDepth = log2(v_logz) * u_logF;
  // A flattened planet's limb lies nearer its centre at the poles than at
  // the equator, so a glow measured from a sphere of the equatorial radius
  // stood off the poles, a tenth of Saturn's radius of black between its
  // polar limb and the glow. Space is stretched along the pole until the
  // spheroid is a sphere of the equatorial radius, which carries the ray
  // through the fragment to a ray (the camera, at the origin, stays put),
  // and the sphere's test is made there, as ring.frag shadows the rings.
  float k = 1.0 / u_flattening - 1.0;
  vec3 center = u_center + u_normal * (dot(u_center, u_normal) * k);
  vec3 dir = normalize(v_world + u_normal * (dot(v_world, u_normal) * k));
  float t = dot(center, dir);
  vec3 cp = dir * t - center;  // centre to the ray's closest approach
  float b = length(cp);
  float x = (b - u_radius) / u_thick;
  if (t < 0.0 || x < 0.0) discard;
  float density = exp(-x * 4.5) * (1.0 - smoothstep(0.75, 1.0, x));
  // The limb's normal in the planet's own space: a normal comes back
  // through the stretch leaning toward the pole, as a spheroid's does.
  vec3 limb = normalize(cp + u_normal * (dot(cp, u_normal) * k));
  float light = smoothstep(-0.35, 0.3, dot(limb, normalize(u_sun - u_center)));
  o_color = vec4(u_atmo.rgb * density * light * u_atmo.a, 1.0);
}
