# Painting with two colors and transparency

To block in a silhouette, choose **Lasso Tool** in the toolbar's **L** group
and check **Fill on release** in the options bar. Draw around the silhouette
and lift the pen. PhotoCraft joins the last point to the first and fills the
shape. Press **Esc** mid-gesture to cancel. Uncheck the option to make
ordinary selections again.

On a fast drag, the preview and fill follow a curve through the pen samples.
Sharp turns stay pointed. The closing edge from pen-up to pen-down stays
straight. Hold **Space** to reposition the outline as you draw. Gestures
with **Shift** or **Alt** keep the Lasso's exact segments.

- Change **Opacity** and **Anti-alias** in the options bar. Number keys set
  fill opacity while this option is enabled.
- Choose **Fill**, **Stroke**, or **Fill & Stroke**. Set the stroke width and
  position, then use **Feather** to soften the edges. **Fill & Stroke** uses
  the second swatch for the border when drawing with the first, and vice versa.
- Choose **Average** to sample the enclosed pixels. **All Layers** includes
  visible layers in the sample. Enable **New Layer** to keep the result
  separate. A single undo removes the result and the new layer together.
- **Outline Fill** shares these settings and offers rectangular and elliptical
  outlines. Each tool remembers its own opacity.
- An existing selection clips the fill and stays in place. Without a
  selection, draw anywhere on the layer.
- [Symmetry rulers](symmetry-rulers.md) reflect the shape. Overlapping
  copies share coverage, so two copies at half opacity stay at half opacity
  where they coincide. One undo removes all copies from that gesture.

## Choose a drawing color

Click a color in the toolbar to activate it. Click the active color again
to edit it. The foreground is the primary color and the background is the
secondary color. The checkerboard below the pair toggles transparent paint.

| While painting | Effect |
| --- | --- |
| **X** | Switch between primary and secondary without exchanging their stored values. |
| **C** | Erase with the current tip or fill outline. Press again to return to the previously active color. |
| **D** | Restore the default colors and select the primary color. |

For example, sketch with the primary color, press **X** to add a shadow,
then press **C** to cut a highlight out of it. Press **C** again to continue
with the shadow color.

These shortcuts apply to Brush, Pencil, Mixer Brush, Color Replacement,
Paint Bucket with a solid color, Outline Fill, and Lasso with **Fill on release** enabled.
Elsewhere the default **C** shortcut selects the Crop group and **X**
exchanges the foreground and background colors. Modified shortcuts such as
**Ctrl+C** keep their usual actions.

Transparent paint needs an editable pixel layer with unlocked transparency.
The Mixer Brush and Color Replacement use the selected tip to erase without
mixing or replacing colors. Pattern fills, gradients, masks and individual
channels do not use transparent paint.

## Automation

Use `tools.setColors` to set the two stored colors. Send `tools.setPaintColor`
with a `color` of `primary`, `secondary`, `transparent`, `switch` or
`toggleTransparency`. Session inspection includes the selected swatch,
the transparency toggle and the active RGBA value under `paintColor`.

Send `paint.freehandFill` with at least three document-space points. The last
point need not repeat the first. Opacity ranges from 0 to 1 and defaults to 1.
Anti-aliasing defaults to on.

```json
{"points":[[10,10],[90,30],[50,70]],"opacity":0.75,"antiAlias":true}
```

The gesture and swatch behavior were informed by the public manual for
[freehand filling](https://help.clip-studio.com/en-us/manual_en/420_fill/Lasso_fill_sub_tool.htm)
and [color selection](https://help.clip-studio.com/en-us/manual_en/300_color/Selecting_colors.htm).
The implementation uses PhotoCraft's existing gesture, polygon and painting code.
