# HexaCAD

HexaCAD is a 3D modelling program for Windows and the browser, written in Rust with egui/eframe.
It is one of the Hexa apps, which look and work alike. `README.md` says what it can do.

## Code
- `model.rs`: the document, parameters and a list of features; building it gives the bodies. `expr.rs`: sizes that are
  calculated, in mm and degrees. `geom.rs`: closed triangle meshes. `io.rs`: `.hexacad`, STL, OBJ, 3MF.
- `view.rs`: drawing on the graphics card. `ui/app.rs`: state and commands. `ui/viewport.rs`: the 3D view.
- `desktop.rs` starts it on a computer, `ui/web.rs` with `web/bridge.js` in the browser.

## Checks
- Run `cargo test` before every commit and, after touching `#[cfg]` lines or web code, build the website.
- `tests/ui.rs` uses the real interface off-screen.
- Website: `web/build.sh` writes `dist/web`.

## Rules
- Bodies must stay closed meshes: exports for 3D printing depend on it.
- Its files end in `.hexacad`.
- The look comes from `vendor/hexa-ui`, a copy of the shared `Software\Shared\hexa-ui`. Never edit the copy: change the
  shared one and run `Software\Shared\sync.ps1`. Without that folder, leave the shared look as it is and say so.
- For colours use `hexa_ui::Palette` or this app's own theme constants. Dark is the default and greys stay neutral.
- It must work on phones: below 620 points (`hexa_ui::narrow`) nothing may stick out, everything works by touch, and the
  `phone` test stays green.
- The Android app is its website in a small shell (`Software\Shared\android`); `release.ps1 -For android` makes it.
- Releases and the website are made only with `Software\release.ps1`. Raise the version in `Cargo.toml` first.
- Commit every finished change once its tests pass. Push and publish only when asked.
- The `target` folder holds only build output.
- The code is public, under 0BSD (`LICENSE`): commit no private data, addresses or keys. After changing a library or font, run
  `python -X utf8 Shared/licence/make.py <App>` in the `Software` folder, which renews `THIRD-PARTY.txt`.
- On the web, the program draws with wgpu where there is WebGPU, and with `glow` (WebGL) otherwise. Never use wgpu's own WebGL: it stays empty in Safari on the iPhone simulator. `view_gl.rs` must draw the same as `view.rs`.
