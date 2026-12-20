# 0007. The municipalities' boundaries are merged into one area before the cut

- Status: Proposed
- Date: 2026-12-20

## Context

The area is the union of the boundaries of the municipalities given, and osmium-tool cuts it out of the extract ([0005](0005-features-as-vector-tiles-tylertoo-builds.md)).
[`osmium extract`](https://docs.osmcode.org/osmium/latest/osmium-extract.html) takes several polygons as one area only where they do not overlap.
0005 says that distinct municipalities' boundaries do not, which is false, and its decision holds without it.

These are runs on Geofabrik's Kanto extract, with osmium 1.19.1 on an Apple M3 (2026-12-20).

- Of the 318 municipalities (`admin_level=7`) whose boundaries osmium could assemble, two pairs of neighbours overlap, one by about 13,000 m² and the other by about 1,000 m².
- Polygons that overlap, handed to `osmium extract` in one file, lose objects without an error:
  - 2 and 5 objects for those two pairs;
  - 178,064 of 2,233,634 for a city given with one of its own wards;
  - all but 9,623 of the same 2,233,634 for that city given twice.
- Merged first by `unary_union` of the [`geo`](https://docs.rs/geo/0.34.0/geo/) crate 0.34.0, the same boundaries lose none.
  - Each of the two pairs, and two municipalities apart from each other, came out with the objects of the two cut one at a time, and the city with its ward, or given twice, with those of the city alone.
  - The 49 municipalities of Tokyo's mainland, none of which overlap, came out with the objects they have when given unmerged.
  - Merging those 49 took 4 ms, and cutting them 6 seconds.

## Decision

The program merges the boundaries osmium-tool assembles into one area with `geo`, and gives `osmium extract` that area.
Municipalities may then overlap, as a city and one of its own wards do, and one may be listed twice.
osmium-tool goes on assembling the geometry, as [0002](0002-osmium-tool-selects-and-assembles.md) says; the program only merges polygons that are already whole.

## Rejected alternatives

- **Refusing municipalities that overlap**: the two pairs of neighbours above could not be put on one map, and the developer who lists them can do nothing about it but edit OSM.
- **Refusing only an overlap larger than some limit**: the neighbours would pass, but the objects where they overlap would still be lost without an error, and the limit would have no source to take it from.
- **Cutting each municipality alone and joining the cuts with `osmium merge`**: it loses nothing and adds no crate, but cutting Tokyo's mainland that way in one run of `osmium extract` took 197 seconds and 4.7 GB of memory.

## Consequences

- **Dependencies added**: the `geo` crate.
- **Risks**:
  - The merge could move a point of the outer edge, so that an object there falls on the other side of it, which would show as a difference between the objects cut and those of the municipalities cut one at a time; the runs above showed none.
