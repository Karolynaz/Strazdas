<p align="center">
  <img src="packaging/macos/strazdas/figcraft-256.png" width="128" height="128" alt="Strazdas icon: a black pen nib drawing a thick yellow line">
</p>

<h1 align="center">Strazdas</h1>

<p align="center">
  <b>Design interfaces and edit photos in one Mac app.</b><br>
  Free, open source and works offline.
</p>

Most projects need two apps: one to design the screens and another to fix the pictures in them. Strazdas does both. Draw a layout, select a photo, retouch it right there, and carry on.

### Design

- Frames, auto layout and grids
- Components with variants, shared styles and variables
- Pen tool, vector networks and boolean shapes
- Clickable prototypes with animated transitions
- Whiteboards for early ideas
- Inspect mode with measurements and code
- Export to PNG, JPG, SVG, PDF and more

### Photo editing

- Layers with masks, opacity and blend modes
- Lasso, object, color and brush selections
- One-click background removal
- Spot healing, healing brush, patch and clone stamp
- Brush, eraser, dodge, burn, blur and sharpen
- Levels, curves, color and light adjustments you can change later
- Crop, free transform and perspective

Edited photos keep their layers inside the design file, so you can always come back to them.

## Install

There are no ready-made downloads yet. To build the app on a Mac you need [Rust](https://rustup.rs) and Apple's command line tools (`xcode-select --install`):

```bash
git clone https://github.com/Karolynaz/Strazdas.git
cd Strazdas
packaging/macos/strazdas-local.sh
open target/Strazdas.app
```

To use the bundled fonts, also clone [craft-fonts](https://github.com/storytold/craft-fonts) next to the `Strazdas` folder before building.

Move `Strazdas.app` to Applications to keep it.

### If macOS won't open it

The app isn't registered with Apple, so a copy that was downloaded or sent to you is blocked the first time:

1. Open Strazdas once and close the warning.
2. Go to **System Settings → Privacy & Security** and scroll down to **Security**.
3. Click **Open Anyway** next to Strazdas and confirm.

You only do this once.

## Good to know

- It runs on macOS 11 or newer. A build works on the kind of Mac it was made on: Apple silicon or Intel.
- Your files stay on your Mac. The app asks GitHub for new versions when it starts. Online sharing is off until you enter a server in Preferences.
- The [guide](docs/strazdas-macos.md) covers the photo tools, shortcuts and updates.
- Found a problem? [Open an issue](https://github.com/Karolynaz/Strazdas/issues).

## Credits and license

Strazdas is based on [FigCraft](https://github.com/storytold/figcraft) by the ArtCraft team and its contributors. It is a separate project: the ArtCraft team doesn't make or support it.

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you prefer. See [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md) for the parts made by others.
