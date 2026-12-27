# 0011. Further out, the features longest without an edit are kept, and none is joined with another

- Status: Superseded by [0013](0013-the-oldest-kept-further-out-whatever-a-tile-weighs.md)
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record took tylertoo's thinning as its release 0.8.0 did it by default, which 0.9.0 changed, so the choice is stated here as what the map keeps, whichever release builds it.

The archive's zooms further out than 16 cannot hold every feature ([0010](0010-zooms-10-to-16-with-every-feature-at-16.md)).
The map is for finding the features that have gone longest without an edit, and it colours each by its own date.
Which features show further out, and may one shape there stand for several?

## Decision

Further out than zoom 16, points, lines and areas are all thinned, dense places before sparse ones, and of the features that compete for a place the one longest without an edit is kept.
A feature with no date, not known to be old, is kept last.
A line or an area under about half a pixel across at a zoom is too small to see and is not drawn there, however old it is.
The oldest then stand out: at zoom 13 the trial kept about 40% of the quarter of the features longest without an edit, and about 5% of the quarter edited last.

Each feature drawn at any zoom is one object, coloured by its own date, since a shape that stood for several would show one date for all of them.
Lines are not joined, areas are not merged or stood for by another shape, and a tile over the size limit loses features instead.

## Rejected alternatives

- **Keeping the largest of the features that compete**, as tylertoo does when given nothing to rank them by: the map zoomed out would keep its roads and larger areas, but an older feature could be hidden there behind a newer, larger one, which is what the map is for showing.
- **Thinning sparse and dense places alike**: a sparse place would lose features it has few of, where thinning dense places first takes them from where many remain.
- **The thinning tylertoo has by default since 0.9.0**, which thins points alone toward a count, has no areas compete, and draws a small square in place of areas too small to show: nearly every line and area would show at zoom 14, where a 5 km view sits, but fewer than half as many points, and at zoom 13 the oldest quarter was kept no more often than the newest.

## Consequences

- **Dependencies added**: none.
- **Risks**:
  - At zoom 10 nearly every area and most lines are too small to be drawn, and most areas still are at zoom 12, so a place whose old features are all small, such as houses, shows none of them until about zoom 13.
  - At zoom 14 only about a third of the features show, so the rest are seen only once the map is zoomed in.
  - The preference for the oldest does not hold in a tile over the size limit, which some at zooms 10 to 12 were in the trial; the end-to-end test looks for the preference only outside such a tile.
  - How the map looks further out has not been seen: it can keep a small old feature in place of a road or a larger area, and wherever a zoom is thinned, an old feature can still be missing while a newer one elsewhere stays.

## Sources

- What each way of thinning keeps: tylertoo 0.9.2, on an Apple M3, 2026-12-23.
  - Input: the 3,378,148 features the scope rules admit in the municipalities of Tokyo's mainland, out of Geofabrik's Kanto extract of 2026-10-03, with the age of the last edit as a column.
  - Settings of both: `--min-zoom 10 --max-zoom 16 --sort-key <age> --no-coalesce-lines --size-valve drop`.
  - Added for the thinning decided on: `--max-zoom-simplify-factor 0 --no-collapse --polygon-thinning 1 --drop-lines --drop-polygons --drop-rate 1.65`.
- tylertoo's defaults: its [CHANGELOG](https://github.com/geoparquet-io/tylertoo/blob/v0.9.2/CHANGELOG.md) and `tylertoo tiles --help` of 0.9.2, 2026-12-23, and [its documentation](https://github.com/geoparquet-io/tylertoo/blob/a49932ba3fbce1233db2f0bee38d9b6bdca9aae8/docs/OVERVIEW_TUNING.md) on ranking, 2026-10-25.
- Lines and areas too small to be drawn: `--line-visibility` and `--polygon-visibility` in `tylertoo tiles --help` of 0.9.2, left at their defaults, and the sizes of the features in the input above, 2026-12-27.
- A tile over the size limit: `select_kept_members` in 0.9.2's `crates/core/src/overview/export/valve.rs`, 2026-12-23.
