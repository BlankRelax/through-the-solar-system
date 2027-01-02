# Texture credits

The maps in `web/textures/` are from [Solar System Scope](https://www.solarsystemscope.com/textures/),
licensed under [Creative Commons Attribution 4.0 International](https://creativecommons.org/licenses/by/4.0/).
They are based on NASA mission data (and, for Earth, NASA's Blue Marble and Black Marble imagery).

They were downloaded at 2048 × 1024 (the ring strip, a single row of the rings from their inner edge
to their outer, is 2048 × 125) and re-encoded as WebP; the Venus, Uranus, Neptune and Milky Way maps,
which carry little fine detail, were reduced to 1024 × 512, and the Earth cloud map was converted to
greyscale.

The Milky Way map is so dark (the band itself is a few percent grey) that its first, lossy encoding
left it in visible 8-pixel blocks, which the game, drawing it brightened as a backdrop, magnified. It
has since been reworked from that encoding: its diffuse glow (what a 7-pixel median filter leaves)
smoothed with a Gaussian blur of 3 pixels, its stars (the peaks the median removed, 1,941 of them)
repainted as points of their own colour and brightness where they were, the whole brightened two and
a half times, so the game no longer has to, and encoded losslessly.

The stars have since been taken out of the map altogether, and the game draws them as points instead
(`src/milky_way_stars.rs`, listed brightest first; `mesh::milky_way_stars` reads it): painted into an
equirectangular map, a star is a texel, which the backdrop shows as a blurred blob eight pixels across
on a screen 1,280 pixels wide and, toward the galactic poles, where a texel narrows as the map's
columns converge, draws out into a streak. Every texel standing more than 3 levels (of 255) above the
7-pixel median of its surroundings was set to that median, which leaves the glow alone, and the local
peaks among those texels, 1,770 of them, were recorded by the galactic longitude and latitude of the
texel's centre (0.35° across) and their colour above the glow. They are real stars — the map is a
photograph of the sky — and Sirius, Canopus, Arcturus and the rest of the brightest are within a texel
of their catalogued places, which the tests check. No other changes were made.

| File | Source map |
| --- | --- |
| `sun.webp` | 2k_sun |
| `mercury.webp` | 2k_mercury |
| `venus_atmosphere.webp` | 2k_venus_atmosphere |
| `earth_daymap.webp` | 2k_earth_daymap |
| `earth_nightmap.webp` | 2k_earth_nightmap |
| `earth_clouds.webp` | 2k_earth_clouds |
| `moon.webp` | 2k_moon |
| `mars.webp` | 2k_mars |
| `jupiter.webp` | 2k_jupiter |
| `saturn.webp` | 2k_saturn |
| `saturn_ring_alpha.webp` | 2k_saturn_ring_alpha |
| `uranus.webp` | 2k_uranus |
| `neptune.webp` | 2k_neptune |
| `stars_milky_way.webp` | 2k_stars_milky_way |

All other surfaces (the moons of the giant planets, Pluto and Charon, dwarf planets, asteroids and
comets) are generated procedurally in `src/web/shaders/planet.frag` as approximations of their
known appearance.
