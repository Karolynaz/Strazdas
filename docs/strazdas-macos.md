# Strazdas on macOS

Run `packaging/macos/strazdas-local.sh` from a Rust development shell to build a locally signed Apple silicon or Intel app for the current Mac in `target/Strazdas.app`. This development build uses the machine’s system fonts if the optional Craft font checkout is absent.

## Appearance

The Preferences window has six categories. Choose General for startup, saving and language, Appearance for theme, interface size, density and motion, Editing for tools and clipboard settings, Canvas for zoom and board grids, Workspace for layer display and agent settings, and Sharing for profile and server settings. Use Left and Right when a category has focus. In smaller windows, hover over a category icon for its name.

Keep **Preferences → Appearance → Accent color → macOS** selected to use the macOS control accent. Choose **System** for the theme to follow light and dark mode. System changes appear when the window redraws. The app icon, a black pen nib drawing a yellow line on a white tile, keeps its own colors.

The navigation bar has **Help** at its bottom. In **Preferences → Workspace**, three checkboxes leave Prototype, Animation and Inspect out of the toolbar. A mode left out still opens with its shortcut and shows while you are in it. Light and dark are in **Preferences → Appearance**.

In the toolbar, click a tool to use it. Right-click it (or two-finger click on a trackpad) for the other tools of its group; with the keyboard on it, press an arrow key or Shift-F10. Shapes also lists Place image, and Comment lists Annotation. In Edit, the selection and retouch tools work the same way. The tools and the mode switcher share one set of outline icons with one line weight. Tool menus are dark in both themes, with the tool in use on the accent color.

The mode switcher at the end of the toolbar keeps its place when the tools before it change. Animation opens the timeline under the canvas and the toolbar glides up above it. Edit needs one selected image; without one it stays dim and says so when clicked.

## Edit an image

Select one unlocked image in Design and choose the **Edit** slider icon immediately after Design in the bottom toolbar. The editor shows the original image, including pixels outside the design crop. Zoom with a pinch or the plus and minus buttons. Scroll to pan.

- Draw around a region with **Lasso**. For **Object selection**, click the object or drag a box around it. The selection appears in the accent color. **Backspace** or **Delete** clears those pixels on the active layer. **⌘D** clears the selection.
- **⌘J** copies the selected pixels to a separate layer and selects **Move**. Drag to reposition. Pixels outside the image bounds are clipped.
- **Brush** paints in the chosen color. **Eraser** removes opacity. Both respect the selection.
- **Spot healing** repairs a clicked spot using nearby pixels. **Clone stamp** samples the visible image with **Option-click**, then paints from that source onto the active layer.
- Use **+** in Image layers for a transparent layer. The eye controls visibility. **⌘Z** and **⇧⌘Z** undo and redo recent edits.

**Done** applies the edit to the selected fill. On a large photo this takes a moment: the edit stays open until it is in the design, and Escape goes back to it. Save the document as a .figcraft file to retain your changes. The rendered PNG keeps the design layer’s size, crop and adjustments. One document undo restores the previous fill.

### Layers and masks

- Add layers with **+** and move the active layer up or down with the arrows. The eye controls visibility. A selection followed by **Mask from selection** hides the unselected pixels without deleting them. **Remove layer mask** reveals them. Moving a layer moves its mask too.
- **Keep editable layers** is on by default for layered or masked images. Reopen the saved project, select the image and click **Edit** to continue with the same stack. The layer count is limited to 32 and the combined area to 128 million pixels.
- The project can include hidden pixels. Turning off **Keep editable layers** merges the visible result for this fill. It does not erase original assets from other copies, earlier versions or recovery data. To share only the visible result, export a rendered PNG.
- Use **V** to move, **L** for Lasso, **W** for Object selection, **B** for Brush, **E** for Eraser, **J** for Spot healing and **S** for Clone stamp.

### Resources

Press **Shift-I** or use **Resources** on the left. The same search text filters each category as you switch.

- **Assets** shows the existing components, styles and libraries.
- **Icons** offers downloadable libraries and vector insertion. The separate Icons shortcut remains available.
- **Images** searches the current document’s image fills by layer name and alternative text. Click to insert a new copy of the source image at the center of the view. This does not duplicate the original layer’s crop, effects or editing stack.
- **Fonts** previews installed families. Click to style selected text layers or insert a sample if the selection is not entirely text.

The editor accepts still images up to 32 megapixels and 16,384 pixels per side, so the files of 24 MP cameras open. All layers of an image together may have 128 million pixels, which is 512 MB of memory: a 24 MP photo has room for five layers, and the largest image for four. The original source file on disk is untouched.

A photo the camera marked as turned (its EXIF orientation) is turned upright when you place, drop or paste it. A JPEG is saved again at high quality for that, with its color profile. Photos already in saved documents keep the look they were saved with. Turn those in **Edit** with **Crop → Rotate left 90°** or **Rotate right 90°**.

## Updates

Strazdas looks for new versions in the [releases of Karolynaz/Strazdas](https://github.com/Karolynaz/Strazdas/releases) (`RELEASED_AS` in `crates/ui-egui/src/lib.rs`), when it starts and from **Help → Check for updates**. It never offers FigCraft's releases. A release's tag is its version, such as `v0.22.0`, and it is offered when that is newer than the app's; drafts and pre-releases aren't.

**Install** downloads the release, checks it and unpacks it beside the app. **Restart now** switches to it; otherwise it is installed when you quit. Files with unsaved changes are asked about first. If Strazdas runs from a disk image or a folder it can't change, it offers the release's page instead: move it to Applications. macOS may ask once whether Strazdas may manage apps.

The shared updater of the suite accepts only bundles signed by the ArtCraft team, so Strazdas has its own (`crates/ui-egui/src/strazdas_update.rs`). It installs only what is signed with the maintainer's key, whose public half is built in (`strazdas_update/update-key.pub`). Someone who can change the release page can't make installed copies run their file.

### Publish a version

1. `cargo xtask strazdas key` once. It makes the signing key in `~/Library/Application Support/Strazdas Signing/` and writes its public half into the source. Keep an offline copy of the key. Never commit, upload or send it: whoever has it can sign an update. If it is lost, `cargo xtask strazdas key --replace` makes another; everybody then downloads one version by hand.
2. `cargo xtask version set X.Y.Z`, commit, then `packaging/macos/strazdas-local.sh`.
3. `cargo xtask strazdas pack` writes three files to `target/strazdas-release/`: the zipped app, `strazdas-update.json` and its signature.
4. On GitHub, make a release with the tag `vX.Y.Z` and attach the three files.

The first download in a browser still shows the macOS warning about an unknown developer, since the app isn't notarized. Updates after that don't.

## Connections

**Connections** in the navigation bar has cloud storage at the top and AI below it. Once an AI is connected, **Agent** appears in the bar with the conversation.

- **Cloud storage** uses the folder that iCloud Drive, Google Drive, Dropbox or OneDrive already keeps on the Mac, so the service's own app has to be installed and signed in. **Connect** makes a **Strazdas files** folder there. New files are saved in it first, and **Home → Strazdas files** lists what is in it. Connect the same service on another Mac to find the same files. Version history is inside each file, so it comes along. AI conversations and recovery copies stay on each Mac.
- **Disconnect** only forgets the folder. No file is moved or deleted.
- If a file changed on another Mac while you have unsaved changes in it, Strazdas asks whether to keep yours as a copy, reload, or overwrite.
- **AI** starts with Claude Code and Codex. **More** has API keys, OpenCode and models that run on this Mac.

## Local Mac build and shortcuts

The local script now builds an optimized release binary. The app is signed locally and is not notarized for distribution.

- **Home → Recent files** — select a card or list row and press **Space** to preview its saved thumbnail. Space again or Escape closes the preview. If all listed files are missing, Home shows compact rows and recovery advice without removing the paths.
- **Icons** — the Mac catalog includes Iconoir (regular and solid) and Lucide alongside Phosphor and Bootstrap. Choose **Download** for the library you want. Its archive is verified before installation. Searching and inserting installed icons works locally.
- **Edit → Remove background** automatically detects the subject, refines its outline and masks a cleaned copy. The original layer stays hidden underneath. With an existing selection use **Mask from selection** to hide the outside or **Clear outside selection** to erase it.
- **Cancel** asks before discarding changes. A regular window close request during an edited session also pauses for confirmation. Choose **Keep editing**, then **Done**, then save your document to retain the result. Unapplied photo edits are not part of document recovery.

## Minimized design workspace

Click **Minimize** next to the file name. With no object selected, the floating controls at the top right show people, zoom, Present with a preview menu, and Share. Selecting an object brings back the right sidebar. Deselect to return to the compact controls. Use **Expand the interface** to restore both panels. Boards keep their timer and voting controls.

## Selection actions and spacing

In **Preferences → Appearance → Interface density**, choose **Compact**, **Comfortable** (default), or **Spacious**. This adjusts spacing in the layer list, inspector, menus and selection toolbar independently of interface size and canvas zoom. The automation command `pref.uiDensity` reads the current setting or takes a `density` of `compact`, `comfortable` or `spacious`. Reduce motion in Appearance or the system settings disables transitions for menus, tools, buttons and confirmation dialogs.

Use the Move tool in Design with the interface visible. The floating toolbar follows the visible selection on desktop-width canvases. It hides during drags, text editing, vector editing and cropping. Locked layers and boards keep their existing controls.

- **Image** — crop, edit pixels, remove the background or replace the image. **Remove background…** starts automatic cutout in Edit. Review the result before clicking Done. Undo to retry with a manual selection.
- **Text** — search installed fonts, choose size and weight presets or change the color.
- **Shapes** — edit fill and stroke. Compatible shapes also offer corner radius presets.
- **Multiple layers** — align, distribute spacing (three or more), group or add auto layout.

## Editing the image canvas

The header shows actual pixel zoom. At 100% each source pixel covers one display pixel. Use **−** or pinch to zoom out to 10% of Fit or further for small images without resampling the image. Select **Crop** (C), then drag any edge or corner. Moving inward trims pixels on every layer. Moving outward adds transparent space. Use the four edge fields for precise changes in source pixels.

**Reset** or Escape cancels a pending frame. **Apply crop** or switching tools commits it inside Edit. Undo restores the previous layer pixels and masks. **Done** applies the image and the resized design layer together. The original source image is the starting point, including pixels outside a previous design crop. The editor supports up to 32 MP, 16384 pixels per side and 128 million pixels across layers.

**Rotate left 90°** and **Rotate right 90°** in the Crop panel turn the whole canvas with every layer, mask and the selection. Nothing is cut off, and the design layer's box turns with it about its middle when you apply the edit. Unlock all layers first.

A tiled fill, an image turned at an angle or mirrored in its layer, and a text layer can't be cropped or rotated: Crop is dimmed and its tooltip says why. When auto layout keeps the layer from taking a size, **Apply crop** and the rotate buttons say so at once.

**⌘S** applies the edit, saves the document and leaves Edit open. A file that was never saved asks where to save first. Undo in Edit still reaches back past the save.

## Photo workspace

The left panel lists layers and recent edits. The right panel shows settings for the selected tool and the Cancel and Done buttons. Narrow windows combine the two panels. Use **Before** to view the image as opened and **After** to resume editing. The history list lasts for the current editing session.

- Hold Space and drag to pan. Pinch or use ⌘+/− over the image to zoom around the pointer. ⌘0 or double-clicking the empty canvas restores Fit. ⌘1 shows actual pixels.
- Double-click a layer to rename it. Drag a row to reorder layers or use the arrow buttons. Layer rows use symbols. Only a selected layer's mask has a thumbnail.
- Set opacity and blend mode, lock a layer against pixel edits, duplicate it or merge it down. Merging bakes the two visible unlocked layers and their masks into one layer. Above other layers, both modes must be Normal. Unlock all layers to crop.
- Use [ and ] to resize the brush or eraser. Hardness controls the edge, Flow builds up color with each dab and Opacity caps the stroke. Option-click with Brush samples the visible composite. Shift-click connects to the last endpoint.
- Keep editable layers enabled to save layer names, locks, opacity, blend modes and masks. Save the document after choosing Done.

### Refine a selection

- **Color selection** (A) samples the active layer. Increase Tolerance to accept more colors. Turn off Contiguous to include disconnected areas.
- **Selection brush** (Q) follows nearby edges when you release the pointer. Use [ and ] to resize the brush.
- **Polygonal lasso** (P) connects clicks. Press Return or click the first point to finish, Delete to remove a corner or Escape to cancel.
- Hold Shift at the start to add to a selection or Option to subtract. **Invert selection** (⇧⌘I) swaps inside and outside. Set a radius and click **Feather** to soften the current border. The tint shows coverage, including partially selected pixels.

### Adjust the photo

**Adjustments** affects the whole visible image, even with an active selection. Change exposure, contrast, highlights, shadows, temperature, saturation, vibrance, sharpness, blur and grain. **Apply adjustments** toggles the preview and output without clearing the values. **Reset** clears all ten settings.

Leave **Keep editable layers** on, click **Done** and save the project to revise the settings later. Turning it off bakes the visible result into a single image. Brush sampling, healing and cloning use the composite before adjustments so the correction is applied only once.

### Compare, transform and reuse pixels

- Toggle **Panels** with Tab. Hold the backslash key to check the original. Choose **Split**, drag across the image to move the divider and choose **After** to resume painting. The original stays aligned with a cropped or extended canvas.
- Expand **Light**, **Color**, **Detail** or **Effects** in the adjustment panel. Double-click a slider track to reset it. The arrow beside Lasso groups the polygon, color and brush selection tools.
- **Transform** (⌘T) works on selected pixels of the active layer, or the whole layer without a selection. Drag the corners to resize, the round handle to rotate and the interior to move. The panel accepts exact dimensions, center coordinates, rotation and flips. Enable **Perspective** to drag corners independently. While you drag on a photo above two megapixels a lighter copy shows. Let go for the full resolution. Return applies one history step. Escape cancels. Enlarge the canvas with Crop first if you need room outside the image.
- **File → Copy pixels** (⌘C) and **Export PNG** take the visible composite with adjustments. A selection trims the output to its bounds and masks the outside to transparency. Deselect to output the entire photo.
- **File → Paste as layer** (⌘V) or drop a still image (PNG, JPEG, HEIC, AVIF and others the canvas takes) into Edit to center it on a new layer. Its colors are converted to sRGB from its own profile. Oversized images scale to fit. Use Move or Transform to reposition them.
- **To design** on the selection toolbar places a separate image to the right of the original. This immediately changes the design and remains if you cancel Edit. Use Undo in Design to remove it.

### Repair and isolate

All processing runs locally. Work on a visible image layer. Unlock it before changing pixels.

- Select the unwanted area and choose **Fill from surroundings**. Include a small margin around the object and leave some clean texture nearby. The fill keeps the original alpha and respects soft selections.
- Choose **Select subject** to inspect the proposed outline. Hold Shift to add and Option to subtract. Open **Edges** to expand or contract by the chosen number of pixels or to refine coverage against the image. Fine hair and busy backgrounds may need manual corrections.
- **Clean edge colors** reduces color spill on partially selected pixels and masks a copy of the active layer. Automatic cutout includes this step. Both need space for one more layer and require an unmasked source. Leave **Keep editable layers** on to retain the hidden original.
- Open the arrow beside Spot healing for the retouch tools. **Healing brush** (H) uses Option-click to set a source. Paint over the defect and release to blend its surroundings. **Patch** (K) uses an existing selection. Drag from inside it onto clean texture on the same layer. The destination stays at the original selection.
- Fill, Patch and Healing brush process up to two million pixels in the bounding rectangle including the surrounding margin. Split larger repairs into smaller areas. Cancel discards the result even if the worker has not finished.
- **Dodge** (D) and **Burn** (R) adjust midtones locally. **Blur brush** (U) and **Sharpen brush** (Y) soften and enhance details. Adjust Strength and Radius in the tool panel. **Clone stamp** (S) previews the sampled source inside the brush.

### Photo corrections and recovery

**Photo** adjusts the visible composite. **Layer** adjusts the active layer before blending. **Selection** saves the current selection as the correction mask for that layer and clears the temporary selection. Each layer has one set of adjustments and one optional correction mask, independent of its visibility mask. Choosing Layer again extends those adjustments to the whole layer. Undo restores the previous mask. Keep editable layers enabled to revise corrections after saving.

- **Levels** shows a sampled luminance histogram. Use Black point, Midtones and White clipping to adjust the tonal range.
- **RGB curves** offers a master curve and separate red, green and blue curves. Drag one of the five points or choose its input value and change Point offset.
- **HSL** adjusts six overlapping color ranges. Use **White balance picker** on a neutral part of the uncorrected picture. Escape cancels sampling. Black & white and Vignette apply within the same scope.
- **Presets** saves named sets of correction values in the local Mac profile. Applying one keeps the current target and mask.
- Normal layers without corrections or a selection use cached GPU textures for preview. Zoomed-out images above two megapixels use a lighter preview while dragging adjustment controls. Release to check full-resolution pixels. PNG export uses the full source.
- Edit schedules a local recovery snapshot about five seconds after changes, once the current gesture or transform has finished. The snapshot contains layers including hidden pixels and their adjustments. It excludes temporary selections and undo history. Reopen the same project and enter Edit on the same image to restore or discard an interrupted edit. A moved project or changed source may no longer match. Done and confirmed discard clear the draft. Save the document after Done.
- History keeps up to 150 steps, 32 of them with changed pixels or masks. A step stores only the parts of a layer it changed, within 384 MB in all, so a brush stroke on a 24 MP photo takes a few megabytes. Steps that change a whole layer, such as Transform or Crop, take its full size and leave room for fewer.
