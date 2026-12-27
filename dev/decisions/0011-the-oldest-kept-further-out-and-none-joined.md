# 0011. Further out, the features longest without an edit are kept, and none is joined with another

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record took tylertoo's thinning as its release 0.8.0 did it by default.
Release 0.9.0 changed that default, and the new one no longer keeps the oldest features over the newest (below), so the choice is stated here as what the map keeps, whichever release builds it.

The archive's zooms further out than 16 cannot hold every feature ([0010](0010-zooms-10-to-16-with-every-feature-at-16.md)), so something chooses which of them show there.
The map is for finding the features that have gone longest without an edit, and it colours each by its own date.

- tylertoo takes a column of the input to rank features by (`--sort-key`), and otherwise keeps the largest ([its documentation](https://github.com/geoparquet-io/tylertoo/blob/a49932ba3fbce1233db2f0bee38d9b6bdca9aae8/docs/OVERVIEW_TUNING.md), read 2026-10-25).
- By default 0.9.2 lets only points compete for a place, draws a small square for areas too small to show, and merges lines and areas in a tile over its size limit, and it joins touching lines (its [CHANGELOG](https://github.com/geoparquet-io/tylertoo/blob/v0.9.2/CHANGELOG.md) and `tylertoo tiles --help`, read 2026-12-23).
  - It has options that have lines and areas compete as well and that turn off the rest.
- Both ways of thinning were tried with 0.9.2 on the 3,378,148 features the scope rules admit in Tokyo's mainland, ranked by the age of the last edit, neither joining lines nor merging features (2026-12-23).
  - Where all kinds competed, no square was drawn, and each zoom out kept 1/1.65 of the budget of the next closer one rather than the default 1/2.5, which would have left fewer than half as many features at zoom 14.
  - Where points alone competed, zoom 13 kept 58.7% of the quarter of the features longest without an edit and 59.4% of the quarter edited last, and zoom 14 kept 92.5% and 97.6%.
  - Where all kinds did, zoom 13 kept 41.7% and 5.2%, and zoom 14 60.9% and 17.8%.
  - Zoom 14 held 94% of the lines, 99% of the areas and 16% of the points where points alone competed, and 52%, 33% and 38% where all kinds did.
- In a tile over the size limit, tylertoo drops features without regard to that column (`select_kept_members` in 0.9.2's `crates/core/src/overview/export/valve.rs`, read 2026-12-23).
  - 10 tiles went over it where all kinds competed, all at zooms 10 to 12.

## Decision

Further out than zoom 16, points, lines and areas are all thinned, dense places before sparse ones, and of the features that compete for a place the one longest without an edit is kept.
A feature with no date, not known to be old, is kept last.
Each feature drawn at any zoom is one object, coloured by its own date: lines are not joined, areas are not merged or stood for by another shape, and a tile over the size limit loses features instead.

## Rejected alternatives

- **Keeping the largest of the features that compete, tylertoo's default**: the map zoomed out would keep its roads and larger areas, but an older feature could be hidden there behind a newer, larger one, which is what the map is for showing.
- **Thinning sparse and dense places alike**, as tippecanoe's `--drop-fraction-as-needed` or tylertoo's `--drop-gamma 1` does: a sparse place would lose features it has few of, where thinning dense places first takes them from where many remain.
- **The thinning tylertoo has by default since 0.9.0**: nearly every line and area would show at zoom 14, where a 5 km view sits, but fewer than half as many points, the oldest would no longer stand out at zoom 13, and one shape could stand for several objects.

## Consequences

- **Dependencies added**: none.
- **Risks**:
  - The preference for the oldest does not hold in a tile over the size limit, and no check of the phase looks for it.
  - How the map looks further out has not been seen: it can keep a small old feature in place of a road or a larger area, and wherever a zoom is thinned, an old feature can still be missing while a newer one elsewhere stays.
