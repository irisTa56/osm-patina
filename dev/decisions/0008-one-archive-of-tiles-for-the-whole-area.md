# 0008. The features are built once into one archive of vector tiles for the whole area

- Status: Proposed
- Date: 2026-12-27

## Context

Supersedes [0005](0005-features-as-vector-tiles-tylertoo-builds.md).
That record held four choices, and tylertoo's releases since changed what it says of the tool, so each choice now has a record of its own.
This one's choice stands, and building the archive again, taken to cost about five minutes, takes about one (below).

osmium-tool cuts the area out of the extract and writes its features as GeoJSON ([0002](0002-osmium-tool-selects-and-assembles.md)), and walkers draws them as a layer of tiles ([0004](0004-map-drawn-in-rust-in-a-native-window.md)).

- Every area is cut by reading the whole extract and exported, about 50 seconds for a prefecture's worth of the Kanto extract ([phase 01's A007](../plan/phase-01-local-map.md#assumptions--risks)).
  - A wait of several seconds each time the map is moved to another place is too long while the map is in use, a preference.
- A mapper looks at about 5 km in one sitting, zooming in for the smaller features (the maintainer's own use, confirmed 2026-10-24), and the map is to hold up to about a prefecture, growing by the municipalities added ([roadmap's scope](../ROADMAP.md#scope)).
- A trial program read a PMTiles archive that tippecanoe had built, with zoom 14 as its closest, of the 108,074 features in a 5 km square around Tokyo Station, with the [`pmtiles`](https://docs.rs/pmtiles/0.24.1) crate 0.24.1 and [`mvt-reader`](https://docs.rs/mvt-reader/2.5.0) 2.5.0, and drew them with walkers 0.61.0 over OpenFreeMap's tiles on an Apple M3, two runs (2026-10-15).
  - Its first frame came 127 to 377 ms after it started, and the 30 tiles it needed were read in 115 ms.
  - While the map zoomed and moved by itself, the 95th percentile between frames was 17.7 ms.
- The same program read an archive of a box around Tokyo's mainland, 9,683,164 features, over a tour around Tokyo Station at zooms 13.6 to 17, two runs, on a machine with about three quarters of its CPU idle (2026-10-25).
  - The 95th percentile between frames was 18.4 and 18.6 ms, over tiles tylertoo 0.8.0 built.
- Building the 3,378,148 features the scope rules admit in Tokyo's mainland took 47 seconds to cut, export and write them, and 12 to 13 seconds for tylertoo 0.9.2 to make the tiles, thinned as [0011](0011-the-oldest-kept-further-out-and-none-joined.md) decides, on an Apple M3 (2026-12-23).
- tylertoo's `merge` joins only archives that hold disjoint tiles (`tylertoo merge --help`, 0.9.2, read 2026-12-27), and tippecanoe's `tile-join` joins two that cover the same zooms and may share tiles (the example of replacing a county's tracts in [its README](https://github.com/felt/tippecanoe/blob/main/README.md), read 2026-12-27).

## Decision

One command builds the features of all the municipalities given, the union of their boundaries in the extract, into one PMTiles archive, in one run.
The window reads from that archive only the tiles in view, and more as the map moves.
A municipality added or a newer extract builds the whole archive again.

## Rejected alternatives

- **osmium-tool's export kept as it is, and read whole by the window**: it needs no tool beyond osmium-tool, but every opening reads every feature the export holds, which grows with the area.
- **A rectangle of up to 5 km around a chosen point, built and opened one at a time**: each build is quick, but the map holds one rectangle, and moving past its edge waits for another cut of the whole extract.
- **Building each municipality's archive alone and joining them**, with `tile-join`: adding a municipality would build only that one, but a feature crossing a boundary is in both cuts, so each feature would need a rule for which municipality owns it; the thinning further out would differ on either side of a boundary; and a newer extract rebuilds every municipality anyway to bring the dates up.

## Consequences

- **Dependencies added**: the `pmtiles` and `mvt-reader` crates.
- **Risks**:
  - Every municipality added or every newer extract takes the whole build again, about a minute for Tokyo's mainland before the archive is read back to find what it lacks, which the scale check times.
  - An archive is as old as the extract it was built from, which the window shows by the data's date.
