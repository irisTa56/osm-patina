# 0010. The archive holds zooms 10 to 16, and every feature at zoom 16

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record turned down keeping every feature at zoom 16 because tylertoo 0.8.0 offered no finer grid for a tile.
0.9.2 offers one, which was tried, and it is turned down for another reason (below).

The map holds up to about a prefecture, and a mapper looks at about 5 km in one sitting, zooming in for the smaller features ([0008](0008-one-archive-of-tiles-for-the-whole-area.md)).
Each zoom an archive holds adds to its size and the time it takes to build, and the tiles of the further zooms cover more ground, so they cannot hold every feature.

- At zoom 10 a window of 1,280 points spans about 160 km at Tokyo's latitude, so a prefecture's worth nearly fits one view.
- tylertoo 0.9.2 built zooms 10 to 16 of the 3,378,148 features the scope rules admit in Tokyo's mainland on an Apple M3, thinning those further out as [0011](0011-the-oldest-kept-further-out-and-none-joined.md) decides (2026-12-23).
  - Tiles went over its size limit at zooms 10 to 12, and at none closer.
  - Zoom 16 lacked 12 areas, of 0.0002 to 0.013 m², too small for the grid of 4,096 units a tile's coordinates are written on.
  - With a grid of 65,536 units (`--extent`), zoom 16 lacked none, in an archive of 263 MB against 209 MB, whose zooms 10 to 12 held 7% to 16% fewer features, one run.
- In tylertoo 0.8.0's archive of a box around Tokyo's mainland, zoom 16 took 21,990 tiles and zoom 15 6,922 (`tylertoo stats`, 2026-10-25).
- A pixel of a 256-pixel tile at zoom 16 spans about 1.9 m at Tokyo's latitude.
- walkers lets the map zoom in to 26 (`src/zoom.rs` of 0.65.0, read 2026-12-27), and the program can hand it a piece of a further zoom's tile for a closer view, as a trial program did with an archive whose closest zoom was 14 (2026-10-15).

## Decision

The archive holds zooms 10 to 16, by a preference for seeing the whole area in one view, and on the judgment, not checked against any source, that a mapper seldom looks for old features further out than that.
Zoom 16 holds every feature, with no line or area simplified, but for an area too small for the tile's grid, which is then missing there whole.
For closer views, the program enlarges pieces of zoom 16's tiles.

## Rejected alternatives

- **Every feature at zoom 14**, with the tool's limits lifted: the whole of a 5 km view would show every feature at once, but a tile there grows with the area's density, and thinning suits a map that is zoomed in on for the smaller features.
- **A furthest zoom closer than 10, such as 12**: the archive would build faster and smaller, and its opening view would be lighter, but a prefecture's worth would no longer nearly fit one view.
- **A closest zoom closer than 16**: it would hold the same features in about three times as many tiles for each zoom added, where enlarging zoom 16's tiles shows them already.
- **Zoom 15 as the closest**: no tile there went over the size limit either, so it might serve, but no build has tried it.
- **A finer grid, so that zoom 16 lacks nothing**: a mapper zoomed in would never miss a feature, but the archive was a quarter larger and held fewer features at zooms 10 to 12, for areas of 0.02 m² or less, far under a pixel at zoom 16; the build names each one missing instead.

## Consequences

- **Dependencies added**: none.
- **Risks**:
  - A denser area, or one with finer features, can lose more at zoom 16 than the trials did, which the build's report shows.
  - The opening view at zoom 10, whose tiles are among the largest, has not been drawn in a window, so whether it opens and moves within the plan's R008 is unknown until the scale check, as is how full it looks.
