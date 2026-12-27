# 0009. tylertoo builds the tiles

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record chose tylertoo by its release 0.8.0.
Release 0.9.0 changed how tylertoo thins the features by default, which made what the record says of it false in part, and the choice of tool stands on 0.9.2.

The features the scope rules admit are built into one PMTiles archive ([0008](0008-one-archive-of-tiles-for-the-whole-area.md)).
The program reads osmium-tool's export and keeps those features before the tiles are built, so it can write them in whatever form the tool reads.

- Two tools build such an archive from features like these:
  - [tippecanoe](https://github.com/felt/tippecanoe) reads GeoJSON, and has written PMTiles since 2.17 (its [CHANGELOG](https://github.com/felt/tippecanoe/blob/main/CHANGELOG.md), read 2026-10-25).
  - [tylertoo](https://github.com/geoparquet-io/tylertoo) reads GeoParquet alone; its first release, 0.1.0, came out on 2026-02-24, and 0.9.2, its latest, on 2026-11-27 (its [CHANGELOG](https://github.com/geoparquet-io/tylertoo/blob/v0.9.2/CHANGELOG.md), read 2026-12-23).
- Of the other tools found that build vector tiles in Rust, neither takes these features as they are (read 2026-10-15):
  - [`freestiler`](https://github.com/walkerke/freestiler/) has its engine in Rust but is used as an R or Python package.
  - [`elivagar`](https://github.com/folknor/elivagar) builds a base map's layers from PBF in the Shortbread schema.
- Both tools built zooms 10 to 16 of one box around Tokyo's mainland, 9,683,164 features of 5,616,809 objects as `osmium export` wrote them with no scope rules, each tagged closed way as a line and as an area, on an Apple M3.
  - tippecanoe 2.79.0 took 608 to 612 seconds, thinning a zoom where a tile went over its size limit (`--drop-densest-as-needed`), without which it failed (2026-10-24).
    - Its zoom 16 lacked 50 areas and 8 lines.
  - tylertoo 0.8.0 took 243 seconds (2026-10-25).
    - Its zoom 16 lacked 15 areas, of 0.0002 to 0.02 m².
- tylertoo 0.9.2 built the 3,378,148 features the scope rules admit in Tokyo's mainland, each closed way once, in 12 to 13 seconds, three runs, thinning those further out as [0011](0011-the-oldest-kept-further-out-and-none-joined.md) decides, and its zoom 16 lacked 12 areas, of 0.0002 to 0.013 m² (2026-12-23).
- 0.9.0 changed what tylertoo does by default, among other things to merge the features of a tile over its size limit and to thin points alone (its CHANGELOG), and 0.9.2 has options that turn these back (`tylertoo tiles --help`, read 2026-12-23).
- A Rust crate writes GeoParquet that tylertoo 0.9.2 reads ([phase 01's A018](../plan/phase-01-local-map.md#assumptions--risks)).

## Decision

The program writes the features the scope rules admit as GeoParquet, and runs tylertoo as a separate program to build them into the archive.

## Rejected alternatives

- **tippecanoe**: it reads the GeoJSON osmium-tool writes, so nothing would write GeoParquet, but it took two and a half times as long over the same box, and its zoom 16 lacked more features.
  - Its options for tiny polygons and a finer grid (`-pt` and `-d16`) kept small squares and short lines in trials near Tokyo Station, but were not run on the box.
- **Tiling in the program itself**: cutting at a tile's edge, thinning, and encoding vector tiles would be the program's own work, which tylertoo already does; calling tylertoo's engine as a library was not tried.

## Consequences

- **Dependencies added**: tylertoo, and a crate that writes GeoParquet.
- **Risks**:
  - tylertoo is young, and a release can change what the tiles hold, as 0.9.0 did.
    - The end-to-end test shows a feature or a vertex that zoom 16 comes to lack, and a merging of features further out.
    - A change in how much is thinned further out shows nowhere.
  - tylertoo has not been installed on CI's Linux runner, which CI would show by failing at install.
  - A release of tylertoo or of the crate that writes GeoParquet can stop tylertoo reading what the program writes, which the end-to-end test would show; DuckDB, whose GeoParquet tylertoo read in the trials, would then run as another program.
  - At zoom 14, where a 5 km view sits, tylertoo 0.8.0 held 39,689 of the 108,074 features of the 5 km square around Tokyo Station where tippecanoe held 74,381, so more of them show only once the map is zoomed in.
