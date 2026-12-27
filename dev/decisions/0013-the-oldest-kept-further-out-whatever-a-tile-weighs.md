# 0013. Further out, the features longest without an edit are kept, whatever a tile comes to weigh, and none is joined with another

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0011](0011-the-oldest-kept-further-out-and-none-joined.md).
That record left tylertoo's limit on a tile's size in place, and accepted that a tile over it loses features whatever their age.
Over Tokyo's mainland every build meets that limit, in the tiles that hold the most, so the limit is lifted here.

The archive's zooms further out than 16 cannot hold every feature ([0012](0012-zooms-10-to-16-on-a-grid-finer-than-osm.md)).
The map is for finding the features that have gone longest without an edit, and it colours each by its own date.
Which features show further out, and may one shape there stand for several?

## Decision

Further out than zoom 16, points, lines and areas are all thinned, dense places before sparse ones, and of the features that compete for a place the one longest without an edit is kept.
A feature with no date, not known to be old, is kept last.
A line or an area under about half a pixel across at a zoom is too small to see and is not drawn there, however old it is.
The oldest then stand out: at zoom 13 the trial kept about 40% of the quarter of the features longest without an edit, and about 5% of the quarter edited last.

No limit is set on a tile's size, so nothing else takes a feature out.
Such a limit keeps a tile quick to fetch over a network, and the window reads the archive from disk.

Each feature drawn at any zoom is one object, coloured by its own date, since a shape that stood for several would show one date for all of them.
Lines are not joined, and areas are not merged or stood for by another shape.

## Rejected alternatives

- **The limit on a tile's size tylertoo sets unless told otherwise**: the largest tile of the trial was a third the size, but at zoom 10 about half of the features chosen by age were then dropped whatever their age, and the densest part of the map showed as a paler rectangle, as if it held fewer old features than the places around it.
  - The trial program drew the opening view no more smoothly with it.
- **That limit, with the features thinned harder so that no tile meets it**: the tiles are lighter, but the largest came to 97% of the limit, so a denser area would meet it again, and at zoom 14, where a 5 km view sits, the oldest quarter fell from about 60% to 50%.
- **Keeping the largest of the features that compete**, as tylertoo does when given nothing to rank them by: the map zoomed out would keep its roads and larger areas, but an older feature could be hidden there behind a newer, larger one, which is what the map is for showing.
- **Thinning sparse and dense places alike**: a sparse place would lose features it has few of, where thinning dense places first takes them from where many remain.
- **The thinning tylertoo has by default since 0.9.0**, which thins points alone toward a count, has no areas compete, and draws a small square in place of areas too small to show: nearly every line and area would show at zoom 14, where a 5 km view sits, but fewer than half as many points, and at zoom 13 the oldest quarter was kept no more often than the newest.

## Consequences

- **Dependencies added**: none.
- **Risks**:
  - A tile's size is bounded by nothing, so an area denser than Tokyo's mainland, or a slower machine, could make the further zooms slow to read or draw, which the scale check shows; thinning harder makes them lighter and still keeps the oldest first.
  - At zoom 10 nearly every area and most lines are too small to be drawn, and most areas still are at zoom 12, so a place whose old features are all small, such as houses, shows none of them until about zoom 13.
  - At zoom 14 only about a third of the features show, so the rest are seen only once the map is zoomed in.
  - What is thinned can keep a small old feature in place of a road or a larger area, and an old feature can still be missing while a newer one elsewhere stays.

## Sources

- The settings decided on, and the two with a limit: tylertoo 0.9.2, on an Apple M3, 2026-12-27.
  - Input: the 3,378,148 features the scope rules admit in the municipalities of Tokyo's mainland, out of Geofabrik's Kanto extract of 2026-10-03, with the age of the last edit as a column.
  - Settings decided on: `--min-zoom 10 --max-zoom 16 --sort-key <age> --no-coalesce-lines --max-zoom-simplify-factor 0 --no-collapse --polygon-thinning 1 --drop-lines --drop-polygons --drop-rate 1.65 --max-tile-size 0 --max-compressed-tile-size 0`, compared with the limit on the default grid, and the same features chosen with the grid of [0012](0012-zooms-10-to-16-on-a-grid-finer-than-osm.md).
  - With the limit: `--size-valve drop` in place of the last two, and again with `--drop-rate 2.0`.
- The thinning tylertoo has by default: the same input with `--min-zoom 10 --max-zoom 16 --sort-key <age> --no-coalesce-lines --size-valve drop` alone, 2026-12-23.
- Drawing with the limit and without: the trial program of [0008](0008-one-archive-of-tiles-for-the-whole-area.md), over the whole of Tokyo's mainland at zoom 10 to 12, 2026-12-27.
- tylertoo's defaults: its [CHANGELOG](https://github.com/geoparquet-io/tylertoo/blob/v0.9.2/CHANGELOG.md) and `tylertoo tiles --help` of 0.9.2, 2026-12-23, and [its documentation](https://github.com/geoparquet-io/tylertoo/blob/a49932ba3fbce1233db2f0bee38d9b6bdca9aae8/docs/OVERVIEW_TUNING.md) on ranking, 2026-10-25.
- Lines and areas too small to be drawn: `--line-visibility` and `--polygon-visibility` in `tylertoo tiles --help` of 0.9.2, left at their defaults, and the sizes of the features in the input above, 2026-12-27.
- What a tile over the limit loses: `select_kept_members` in 0.9.2's `crates/core/src/overview/export/valve.rs`, 2026-12-23.
