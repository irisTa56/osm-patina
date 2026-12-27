# 0010. The archive holds zooms 10 to 16, and every feature at zoom 16

- Status: Superseded by [0012](0012-zooms-10-to-16-on-a-grid-finer-than-osm.md)
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record turned down keeping every feature at zoom 16 because tylertoo 0.8.0 offered no finer grid for a tile; 0.9.2 offers one, and it is turned down here for another reason.

The map holds up to about a prefecture, and a mapper looks at about 5 km in one sitting, zooming in for the smaller features ([0008](0008-one-archive-of-tiles-for-the-whole-area.md)).
Each zoom an archive holds adds to its size and to the time it takes to build, and a tile of a further zoom covers more ground, so it cannot hold every feature there.
Which zooms does the archive hold, and at which of them is every feature there?

## Decision

The archive holds zooms 10 to 16.
At zoom 10 a prefecture's worth nearly fits one view, by a preference for seeing the whole area in one view, and on the judgment, not checked against any source, that a mapper seldom looks for old features further out than that.

Zoom 16 holds every feature, with no line or area simplified, as finely as the tile's grid can draw it, in steps of about 12 cm at Tokyo's latitude.
For closer views, the program enlarges pieces of zoom 16's tiles.

## Rejected alternatives

- **Every feature at zoom 14**, with the tool's limits lifted: the whole of a 5 km view would show every feature at once, but a tile there grows with the area's density, and thinning suits a map that is zoomed in on for the smaller features.
- **A furthest zoom closer than 10, such as 12**: the archive would build faster and smaller, and its opening view would be lighter, but a prefecture's worth would no longer nearly fit one view.
- **A closest zoom closer than 16**: each zoom added halves what is too narrow to draw, at the cost of about three times as many tiles, for what is far narrower than a pixel at zoom 16; everything else, enlarging zoom 16's tiles shows already.
- **Zoom 15 as the closest**: in the trial no tile closer than zoom 12 went over the size limit, so it might serve, but the grid's steps there are twice as long, so areas up to about twice as wide could go missing, and no build has tried it.
- **A finer grid**: with steps of under a centimetre the trial's zoom 16 lacked no feature, and what can go missing below would be that much finer, but the archive was a quarter larger and held up to 16% fewer features at zooms 10 to 12, for what is far narrower than a pixel at zoom 16, though the map can be zoomed in far enough to show it.

## Consequences

- **Dependencies added**: none.
- **Limit accepted**: at zoom 16 an area, or a part of one, narrower than about a step of the grid can go missing, since its sides can fall on the same points of the grid.
  - An area narrow all along, or tiny, is then missing whole, which the build reports by its id; the trial lost 12 of about 3.4 million features so.
  - A part, such as a thin spike, a slit or a small hole, goes unreported, since the area itself is there; in the trial fewer than ten areas were drawn more than a pixel short of a point they were written with.
- **Risks**:
  - A denser area, or one with finer features, can lose more at zoom 16 than the trial did, of which the build's report shows only the features missing whole.
  - The opening view at zoom 10, whose tiles are among the largest, has not been drawn in a window, so whether it opens and moves within the plan's R008 is unknown until the scale check, as is how full it looks.

## Sources

- What each zoom holds, and the finer grid: tylertoo 0.9.2 with the settings and the input of the trial in [0011](0011-the-oldest-kept-further-out-and-none-joined.md), and again with `--extent 65536` in place of the default 4,096, 2026-12-23.
- Tiles for each zoom added: `tylertoo stats` on zooms 15 and 16 of the archive tylertoo 0.8.0 built for [0009](0009-tylertoo-builds-the-tiles.md), 2026-10-25.
- What fits one view: a window of 1,280 points, and the ground a zoom covers at Tokyo's latitude, computed.
- What is narrower than the grid's step: the areas of zoom 16 in the trial of [0011](0011-the-oldest-kept-further-out-and-none-joined.md) compared with its input, and hand-written strips and spikes 0 to 10 cm wide and small holes, 2026-12-27.
- How far the map zooms in: to 26, `src/zoom.rs` of walkers 0.65.0, 2026-12-27.
- Enlarging a further zoom's tiles: the trial program of [0008](0008-one-archive-of-tiles-for-the-whole-area.md), over an archive whose closest zoom was 14, 2026-10-15.
