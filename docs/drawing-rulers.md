# Drawing rulers

Open **Window > Rulers** and select **Drawing**. A drawing ruler guides the
Brush, Pencil and Eraser. Switch to **Symmetry** to control which marks
repeat. You can use both features on the same artwork.

Choose [**Perspective**](perspective-rulers.md) to create a shared view and
working planes. Drawing rulers can stay linked to those planes while retaining
their editable shapes, presets and stroke settings.

## Draw a gear

1. Select the layer you want to paint on. In **Drawing**, check **Add to**.
   Open the arrow on **Add ruler** and choose **Gear**. The main button
   repeats the last preset used in this document. It starts with **Line**.
2. Set **Teeth**, **Inner radius**, **Tip width** and **Root width**.
   Use **Advanced** to round the corners or skew the teeth. Pin a setting
   to keep it visible when you turn Advanced off.
3. Choose **Adjust on canvas**. Drag the center to move, a square to resize
   or the round handle to rotate. Arrow keys nudge the center. Press Enter
   to apply the edit in one undo step or Escape to discard it.
4. Draw over part of the gear. Lift the pen where you want the line to end.
   To draw a smaller, matching outline, turn on **Parallel** and **Scale
   from pivot** and start the next stroke inside the gear.
5. Open **My presets**, enter a name and choose **Save as new**.

## Change an existing ruler

Select a ruler in the list below **Add ruler**. The list groups guides by
their layer or folder and puts document-wide guides under **Entire document**.
Use the eye and lock in each row to show, hide, lock or unlock that guide.

Under **Ruler properties**, two controls work with **Advanced** off.

- **Type** changes the underlying shape. Switching from **Arc** to **Star**
  keeps the name, center, rotation, layer attachment, stroke settings and
  modifiers. Custom paths use the path editor instead.
- **Preset** loads a complete setup onto this ruler. For example, choose
  **Radial curve** to set up both the circular guide and the curved stroke.
  A built-in shape preset returns the stroke to **Along ruler**. A personal
  preset applies the settings you included when you saved it.

Edit the number of teeth and **Gear** becomes **Gear (modified)**. If a
preset would overwrite your edits, choose **Replace** to change the selected
ruler, **Add as new ruler** to keep both on the same layer, or **Cancel** to
leave the artwork alone. Choosing **Gear** again lets you reset the recipe.
One Undo restores the previous guide. Moving, rotating or resizing alone
keeps the preset label unless the preset includes those settings.
Stroke, pin and appearance settings left out of a recipe stay independent.
If switching presets would reset your custom values, you still get a choice.

For a ruler linked to perspective, Type and Preset edits also keep its plane
assignment. Under **Perspective**, choose the setup and working plane for an
existing ruler. Choose **None** to remove foreshortening and keep the editable
shape. See [Attach or change an existing ruler](perspective-rulers.md#attach-or-change-an-existing-ruler).

## Geometry and modifiers

The shape presets include line, arc, circle, ellipse, rectangle, rounded
rectangle, polygon, star, gear, spiral, wave and flower. **Parallel lines**,
**Concentric circles**, **Radial line** and **Radial curve** set up common
combinations of shape and stroke settings. **Advanced** reveals additional
settings for the current shape and stroke mode.

Numeric settings update the guide as you drag or type a valid number.
Each adjustment is one Undo step. Escape restores the value during an edit.

The stack runs from top to bottom in the ruler's local coordinates. Add a
modifier more than once, reorder it with **Up** and **Down**, or uncheck it
to compare the result with and without that step.

| Modifier | Effect |
| --- | --- |
| Wave | Displaces the outline across its local tangent. Set amplitude in pixels, number of cycles and phase. |
| Twist | Turns points farther from the center by a larger angle. |
| Taper | Scales the height progressively from one side of the ruler to the other. |

Each guide supports up to 16 modifiers. Editing a guide changes where the
next stroke lands. Marks already painted stay in the artwork.

## Direct the stroke

| Setting | What happens when you start drawing |
| --- | --- |
| Along ruler | The stroke follows the nearest part of the outline. Extend ends continues an open guide past its endpoints. |
| Parallel | The stroke follows an offset through the pen position. Use it for lines of constant separation. Deep offsets can cross themselves on concave shapes. |
| Scale from pivot | A parallel stroke follows a scaled copy. A ray from the pivot through the pen must meet the outline. For a line, move the pivot off the line. |
| Perpendicular | The stroke follows the normal at the nearest point. On an ellipse this generally misses the center. |
| Radial | The stroke follows a ray through the pivot. Start on the pivot to choose the ray with your first movement. Change Bend for curved rays. |

When several guides are enabled, the nearest eligible guide wins at pen-down.
The most recently added wins a tie. The stroke stays on its track even when
another guide crosses it. **Distance** limits acquisition in document pixels.
Zero permits snapping from anywhere. Lower **Strength** to keep some freehand
movement. Both controls are always available under **Stroke**, with Advanced
off. Hold **Shift** at pen-down to bypass rulers and use the tool's usual
Shift behavior.

**Snap** and **Show** work independently. A hidden ruler can still guide a
stroke. **Lock** protects its parameters. Use **Ruler properties** to rename
it or change its attachment. **Appearance** controls color and opacity.

## Layers and symmetry

Use **Add to** for a new guide or **Attach to** for an existing one.
An entire-document ruler works across layers. A folder ruler applies to
descendants. A layer ruler follows its owner when you move, duplicate or
transform the layer. Deleting the layer removes its attached guides in the
same undo step. Transforming a partial pixel selection leaves its guide in place.

Painting symmetry repeats the constrained stroke. Reflected guides show
where copies will land. You can start a stroke on a reflected painting guide.
[Live symmetry](symmetry-rulers.md) repeats the source artwork at display time,
so paint on its source. **Radial** under Drawing controls the direction of
one stroke. **Radial** under Symmetry produces multiple copies.

## Custom curves and conversions

Open **Custom paths**. Choose **Curve** to place curve points or **Pen** to
draw freehand. Finish the path with Enter, choose its **Source**, select a
**Contour** if the path has several, then click **From path**. You can also
start with a saved path, a shape layer or a vector mask. To start with a
selection, make a work path from it first. Save any work path you need to keep
before replacing it.

- **Edit as path** creates a separate saved path and hides and disables the
  original guide. Edit the path, then choose **Update ruler** to replace the
  guide's geometry. Imported Bézier handles survive ordinary placement and
  resizing. Rounded and deformed outlines export as sampled points.
- **Make selection** selects the inside of a closed outline.
- **Make symmetry path** creates and activates a saved symmetry path and
  turns off the drawing guide. Undo restores the previous symmetry and guide.

Path conversions accept up to 4,096 knots per exported contour. Simplify a
dense outline or bypass a modifier if it exceeds the path limit.

## Save and share

Save the document as **.pcraft** to keep up to 64 editable guides with their
own settings. Each guide remembers its starting preset. If a personal preset
is missing, the guide still works and the panel labels the preset unavailable.

In **My presets**, use **Saved preset** to manage a recipe without applying
it to the artwork. Organize presets by folder and favorite. Geometry and
modifiers are always included. Under **Include in preset**, choose whether to
save stroke settings, pinned controls, pixel size, position, rotation and
appearance. Use **Import and export** to copy one preset or all presets as
JSON. Paste that text in the JSON field to import it. The local collection
holds up to 256 presets within 2 MB.

Automation can inspect settings with `ruler.list`, add or edit with
`ruler.set`, and remove with `ruler.remove`. Use `ruler.fromPath`,
`ruler.toPath`, `ruler.toSelection` and `ruler.toSymmetry` for conversions.
Set `drawingRuler` to false on `paint.stroke` or `paint.pencil` to replay
points that have already been constrained.

Perspective links are saved with the document. Personal presets remain reusable
shape recipes without document-specific camera or plane references.
