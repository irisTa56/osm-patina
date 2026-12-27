# 0009. tylertoo builds the tiles

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record chose tylertoo by its release 0.8.0, and 0.9.0 changed how it thins the features by default, which made what the record says of the tool false in part; the choice of tool stands on 0.9.2.

The features the scope rules admit are built into one archive of vector tiles for the whole area, built again whenever a municipality is added ([0008](0008-one-archive-of-tiles-for-the-whole-area.md)).
The program keeps those features out of osmium-tool's export before the tiles are built, so it can write them in whatever form a tool reads.
Which tool builds the tiles, quickly enough to build them all again, and losing as few features as it can at the closest zoom?

## Decision

The program writes the features the scope rules admit as GeoParquet, the one form tylertoo reads, and runs tylertoo as a separate program to build them into the archive.

It built the same box around Tokyo's mainland in well under half the time tippecanoe took, and lost fewer features at the closest zoom.
Of the tools found that build vector tiles in Rust, it is the one that takes these features as they are.

## Rejected alternatives

- **tippecanoe**: it reads the GeoJSON osmium-tool writes, so nothing would write GeoParquet, but it is the slower of the two and lost more small areas, and short lines as well.
  - It has options that kept more of them in small trials, which were not run on the box.
- **Tiling in the program itself**: cutting at a tile's edge, thinning, and encoding vector tiles would be the program's own work, which tylertoo already does; calling tylertoo's engine as a library was not tried.

## Consequences

- **Dependencies added**: tylertoo, and a crate that writes GeoParquet.
- **Risks**:
  - tylertoo's first release came out in February 2026, and a release can change what the tiles hold, as 0.9.0 did.
    - The end-to-end test shows a feature or a vertex that zoom 16 comes to lack, and, further out, a merging of features or a newer one kept over an older.
    - A change in how much is thinned further out shows nowhere.
  - tylertoo has not been installed on CI's Linux runner, which CI would show by failing at install.
  - A release of tylertoo or of the crate that writes GeoParquet can stop tylertoo reading what the program writes, which the end-to-end test would show; DuckDB, whose GeoParquet tylertoo read in the trials, would then run as another program.

## Sources

- The two tools compared: tippecanoe 2.79.0 with `-Z10 -z16 -pS --drop-densest-as-needed`, 2026-10-24, and tylertoo 0.8.0 with `--min-zoom 10 --max-zoom 16 --no-coalesce-lines`, reading GeoParquet that DuckDB wrote, 2026-10-25.
  - Both on an Apple M3, over a box around Tokyo's mainland out of Geofabrik's Kanto extract of 2026-10-03, as `osmium export` wrote it with no config and no scope rules, about 9.7 million features.
- tippecanoe's options for small shapes: `-pt` and `-d16`, over hand-written squares and short lines near Tokyo Station, 2026-10-25.
- tylertoo's releases and what 0.9.0 changed: its [CHANGELOG](https://github.com/geoparquet-io/tylertoo/blob/v0.9.2/CHANGELOG.md), 2026-12-23.
- What 0.9.2 does with the features the scope rules admit: the trial in [0013](0013-the-oldest-kept-further-out-whatever-a-tile-weighs.md), 2026-12-27.
- The other tools in Rust: [`freestiler`](https://github.com/walkerke/freestiler/), used from R or Python, and [`elivagar`](https://github.com/folknor/elivagar), which builds a base map's layers from PBF, 2026-10-15.
- A Rust crate that writes what tylertoo reads: [phase 01's A018](../plan/phase-01-local-map.md#assumptions--risks), 2026-12-21.
