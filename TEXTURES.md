# Texture credits

The maps in `web/textures/` are from [Solar System Scope](https://www.solarsystemscope.com/textures/),
licensed under [Creative Commons Attribution 4.0 International](https://creativecommons.org/licenses/by/4.0/).
They are based on NASA mission data (and, for Earth, NASA's Blue Marble and Black Marble imagery).

They were downloaded at 2048 × 1024 and re-encoded as WebP; the Venus, Uranus, Neptune and Milky Way
maps, which carry little fine detail, were reduced to 1024 × 512, and the Earth cloud map was
converted to greyscale.

The Milky Way map is so dark (the band itself is a few percent grey) that its first, lossy encoding
left it in visible 8-pixel blocks, which the game, drawing it brightened as a backdrop, magnified. It
has since been reworked from that encoding: its diffuse glow (what a 7-pixel median filter leaves)
smoothed with a Gaussian blur of 3 pixels, its stars (the peaks the median removed, 1,941 of them)
repainted as points of their own colour and brightness where they were, the whole brightened two and
a half times, so the game no longer has to, and encoded losslessly. No other changes were made.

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
