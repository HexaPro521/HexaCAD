# HexaCAD

A 3D modelling program for Windows and the browser, written in Rust. Models are built from features whose sizes
can be changed at any time.

## Build and run

    cargo run --release
    cargo run --release -- "C:\path\to\part.hexacad"

The program is `target/release/hexacad.exe`. The website is built with `web/build.sh` into `dist/web`.

## What it does

- **Solids**: box, cylinder, cone, sphere, ring.
- **Screw threads**: metric, from M3 to M36 or in your own size, on rods and in holes, with a gap for 3D printing.
- **Sketches**: rectangles, circles, polygons, slots and lines with rounded corners, on a plane or on a flat face.
  Extrude them, also through everything, or revolve them. A shape drawn inside another one becomes a hole.
- **Text**: letters raised on a flat face, cut into it, or as a body of their own, in two weights.
- **Changes**: holes for screws (plain, cylinder head, countersunk), fillets, chamfers, shells, rows, circles, mirrors.
- **Bodies**: join, cut, keep the overlap, or start a new body with its own colour. Move, turn and scale whole bodies.
- **Parameters**: give a size a name and use it in any field, such as `width / 2 - 3`. Units: mm, cm, m, in.
- **History**: every feature stays in the list and can be edited, switched off, moved or deleted. Holes, sketches and
  fillets follow their face or edge when sizes change.
- **Section**: *View > Section* cuts the picture open along X, Y or Z to look inside; the model stays whole.
- **Files**: its own `.hexacad`. Imports closed STL, OBJ, 3MF, PLY and OFF meshes, and SVG drawings such as logos as a sketch. Exports STL, 3MF and OBJ.
- **Measuring**: click a face or an edge for its size; two of them (Shift) show their distance and angle.
- **Search**: Ctrl+K finds every command by its name or by what it does, also features of the model.
- **Safety**: undo for 300 steps, unsaved work is stored every 30 seconds and offered after a crash.

Press F1 for the mouse and keys.

## Limits

- Curves are made of short straight pieces, at most 0.02 mm away from the true curve for usual sizes (circles have at
  most 256 pieces).
- No STEP or IGES files, no drawings, no assemblies with joints.
- Sketches use sizes and positions, not constraints such as "parallel" or "touching".
- Where fillets meet at a corner, they form a sharp line there and not a ball.

## Tests

    cargo test

The UI tests leave pictures in `target\tmp\shots`.

## Credits

Solids are combined with [boolmesh](https://crates.io/crates/boolmesh), used unchanged under the Mozilla Public License 2.0.

## Phones

It works by touch on Android (the `.apk` of a release) and on iPhones and iPads (open the website and choose
**Share > Add to Home Screen**).

## Licence

HexaCAD is free and open source under the [BSD Zero Clause License](LICENSE): use it, change it, share it or sell it, for any
purpose. Naming the author is welcome, but not needed. Libraries and fonts by other people keep their own licences, which are
in [THIRD-PARTY.txt](THIRD-PARTY.txt); pass that file on with the app.
