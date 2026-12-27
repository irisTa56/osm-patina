# 0012. The archive holds zooms 10 to 16, and every feature at zoom 16, on a grid finer than OSM's coordinates

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0010](0010-zooms-10-to-16-with-every-feature-at-16.md).
That record turned down a finer grid for the tiles, since for what is far narrower than a pixel at zoom 16 it made the archive a quarter larger and held fewer features at zooms 10 to 12.
The fewer features came of tylertoo's limit on a tile's size, which [0013](0013-the-oldest-kept-further-out-whatever-a-tile-weighs.md) lifts, and the finer grid is chosen here by a preference for every feature being at zoom 16 over a smaller archive.

The map holds up to about a prefecture, and a mapper looks at about 5 km in one sitting, zooming in for the smaller features ([0008](0008-one-archive-of-tiles-for-the-whole-area.md)).
Each zoom an archive holds adds to its size and to the time it takes to build, and a tile of a further zoom covers more ground, so it cannot hold every feature there.
A tile places every point on a grid, and a shape narrower than the grid's step can vanish from it.
Which zooms does the archive hold, at which of them is every feature there, and how fine is the grid?

## Decision

The archive holds zooms 10 to 16.
At zoom 10 a prefecture's worth nearly fits one view, by a preference for seeing the whole area in one view, and on the judgment, not checked against any source, that a mapper seldom looks for old features further out than that.

Zoom 16 holds every feature, with no line or area simplified.
For closer views, the program enlarges pieces of zoom 16's tiles.

Each tile's grid has 65,536 steps to a side, which at zoom 16 are under a centimetre, finer than the 7 decimal places of a degree OSM keeps a coordinate to.
Two points OSM tells apart then stay apart, so an area is lost only where it is a sliver between them.

## Rejected alternatives

- **The grid of 4,096 steps tylertoo uses unless told otherwise**: the trial's archive was a fifth smaller, but a step is about 12 cm at Tokyo's latitude, zoom 16 lacked 12 of about 3.4 million features, and more areas lost a narrow part.
  - The build took no longer with the finer grid, and the trial program's frame interval hardly differed.
- **Zoom 14 as the closest, with every feature there**: the whole of a 5 km view would show every feature at once, and the trial's archive was a quarter smaller, but what that view would gain is more of the newest features than of the oldest: thinned as [0013](0013-the-oldest-kept-further-out-whatever-a-tile-weighs.md) decides, zoom 14 already kept about 61% of the quarter longest without an edit, and 18% of the quarter edited last.
  - The grid's steps would be about 3 cm, coarser than OSM's coordinates, and the largest tile was about four times the size at zoom 14 and nearly twice at zoom 10.
- **A furthest zoom closer than 10, such as 12**: the archive would build faster and smaller, and its opening view would be lighter, but a prefecture's worth would no longer nearly fit one view.
- **A closest zoom closer than 16**: each zoom added halves how narrow a sliver can go missing, but adds about three times as many tiles, for slivers already under a centimetre wide.
  - tylertoo thins every zoom but the closest, and harder the further out, so with 17 as the closest zoom 16 held only about 60% of the features, and zoom 14 showed fewer too.
- **Zoom 15 as the closest**: the trial's archive was an eighth smaller, but the grid's steps would be coarser than OSM's coordinates, and its largest tile at every zoom was more than half as large again, since each zoom is one step less thinned.

## Consequences

- **Dependencies added**: none.
- **Limit accepted**: at zoom 16 an area, or a part of one, narrower than about a step of the grid can go missing, since its sides can fall on the same points of the grid.
  - An area that is such a sliver all along is then missing whole, which the build reports by its id; the trial lost none.
  - A part, such as a thin spike, goes unreported, since the area itself is there; in the trial one area was drawn more than a pixel short of a point it was written with.
- **Costs accepted**:
  - The archive is about a quarter larger than on tylertoo's own grid.
  - walkers' own reader of vector tiles takes only a grid of 4,096, so the features cannot be handed to it, and the program goes on reading the tiles itself ([0004](0004-map-drawn-in-rust-in-a-native-window.md)).
- **Risks**:
  - A denser area, or one with finer features, can lose more at zoom 16 than the trial did, of which the build's report shows only the features missing whole.
  - The opening view at zoom 10, whose tiles are the largest, kept to the frame interval of the plan's R008 in a trial program on an Apple M3, but a slower machine, or the program's own work on top, could miss it, which the scale check shows.

## Sources

- The two grids and the closest zooms compared: tylertoo 0.9.2 with the settings and the input of the trial in [0013](0013-the-oldest-kept-further-out-whatever-a-tile-weighs.md), with `--extent 65536`, with the default 4,096, and with `--extent 65536` and `--max-zoom` 14, 15 and 17, on an Apple M3, 2026-12-27.
- Drawing: the trial program of [0008](0008-one-archive-of-tiles-for-the-whole-area.md) over those archives, around Tokyo Station at zoom 13.6 to 17 with each grid, and over the whole of Tokyo's mainland at zoom 10 to 12 with the finer one, 2026-12-27.
- The grid walkers reads: `ONLY_SUPPORTED_EXTENT` in `src/mvt.rs` of walkers 0.61.0, 2026-12-27.
- OSM's coordinates: [the wiki on a node's coordinate precision](https://wiki.openstreetmap.org/wiki/Node#Coordinate_precision), 2026-12-27.
- Tiles for each zoom added: `tylertoo stats` on zooms 15 and 16 of the archive tylertoo 0.8.0 built for [0009](0009-tylertoo-builds-the-tiles.md), 2026-10-25.
- What fits one view, and the grid's steps on the ground: a window of 1,280 points, and the ground a zoom covers at Tokyo's latitude, computed.
- What is narrower than the grid's step: zoom 16 of the archives above compared with their input, and hand-written squares of 1 to 11 cm, strips and slivers with their corners on OSM's coordinates, each at 60 places, 2026-12-27.
- Enlarging a further zoom's tiles: the trial program of [0008](0008-one-archive-of-tiles-for-the-whole-area.md), over an archive whose closest zoom was 14, 2026-10-15.
