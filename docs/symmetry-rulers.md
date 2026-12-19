# Symmetry rulers

**2026-12-12 · PhotoCraft fork**

To guide a single stroke along a shape, see [Drawing rulers](drawing-rulers.md).
For brush strokes, see [Painting with nested rulers](brush-parity.md#painting-with-nested-rulers)
or [Painting with several independent rulers](brush-parity.md#painting-with-several-rulers).
For artwork that follows a ruler as you move it, use live symmetry.

## Saving a drawing with several rulers

Keep an editable **.pcraft** copy to preserve the active rulers, their layer
assignments and their hierarchy. A PSD can store multiple symmetry paths,
but its selected-path field identifies one active path. PhotoCraft writes
the first active path in document order. When opening a PSD, PhotoCraft
reads the saved radial or mandala count along with the path geometry.

## Choose a ruler

In **Layers**, right-click the layer or folder that should own the ruler,
then choose **Add Ruler**. Open **Window > Rulers** and select **Symmetry**
for the same choices beside the add button. Set the segment count if prompted,
place the center, then press Enter. Each ruler occupies one row in the tree.

| Type | Result from a mark away from the guides | Segments |
| --- | --- | --- |
| Vertical, Horizontal, Diagonal | A mark and its reflection across one line | Fixed |
| Dual Axis | One mark in each quadrant around a shared center | Fixed |
| Radial | Repeats the mark around a center, turning it the same way each time | 2–32 |
| Mandala | Repeats a mirrored pair around a center | 3–32 |

Select the ruler in **Rulers** to edit **Type**, **Segments**,
**Center X**, **Center Y** and **Rotation**. The butterfly menu on the paint
toolbar starts Radial at 5 and Mandala at 3. Its initial dialogs offer up to
12 and 10 respectively. Use the panel or **Layers > Add Ruler** for larger counts.
Changing a ruler affects future strokes on raster layers. A live folder or
Smart Object also updates the artwork it already contains.

### Draw a pair of wheels

1. Place a **Vertical** ruler in the middle of a folder.
2. Add a paint layer inside the folder. Give the layer a **Radial** ruler
   with six segments and position its center to the left of the folder guide.
   Leave **Parent** set to **Automatic**.
3. Paint a blade to one side of the wheel center. The layer produces six
   blades and the folder reflects all six to the other side. You can start
   from either wheel. One Undo removes the stroke on both sides.
4. Try **Fill on release** with the Lasso tool. Press **C** to cut out a
   shape from both wheels, then press **C** again to return to your color.

For a single wheel with symmetrical spokes, reverse the order. Make the
folder radial and position a straight child mirror along one spoke. Draw
half a spoke to repeat the completed pair around the wheel. A coincident
transformation contributes only once.

## Live symmetry on folders and Smart Objects

Live symmetry starts off. Turning it on mirrors existing artwork and future edits
while keeping a single editable source. Save as `.pcraft` to keep this setup.

1. In **Layers**, right-click a folder or Smart Object and choose **Add Ruler >
   Vertical**. Position the line and press Enter. Skip this step if you already
   have an active ruler.
2. Right-click the same row and choose **Live Symmetry > Enable Live Symmetry**.
   Hover over the butterfly at the right of the row to see the reflection count.
3. Click the butterfly to open **Rulers**. You can also open it from
   **Window > Rulers** and select the row in Layers. If the count is
   zero, check that the chosen ruler is active.
4. Edit the artwork inside the folder, or use **Layer > Smart Objects > Edit
   Contents** and save the contents. All live reflections update together.

Raster layers mirror strokes as you paint. To mirror existing pixels live, put
the layer in an ordinary folder and enable live symmetry on the folder. Frames
and artboards have no live symmetry controls.

### Choose the source and rulers

| Control | Effect |
| --- | --- |
| **Ruler** | **Automatic** looks for an active ruler on the selected row, then in enclosing folders, then on the document. Choose a saved ruler by name to keep using that particular ruler. |
| **Inherit parent rulers** | Follows the chosen ruler up the hierarchy. Turn this off to use just that ruler. With inheritance off, **Automatic** looks only on this row. |
| **Source region** | **Entire source** repeats all the artwork. Choose one side of a straight mirror, a quadrant of Dual Axis, or a sector of Radial or Mandala to repeat just that part. The hidden artwork remains editable. |
| **Select reflections** | Lets the Move tool pick the source through a reflection. Turn it off to keep reflections visible while picking through them. |

Quadrants and sectors start at the upward ray on an unrotated ruler and run
clockwise. With six segments, a Radial source sector spans 60° and a Mandala
source sector spans 30°. Rotating the ruler turns that source region too.
Changing type or count resets an incompatible region to **Entire source**.

For four matching details on a 1,000 px canvas, put a live ruler at x = 500
on a folder. Put a Smart Object inside it with its own live ruler at x = 300.
Draw a detail at x = 150. The object adds the detail at x = 450 and the folder
reflects the pair to x = 550 and x = 850. Each live ruler acts once. The brush
preview includes live copies, and painting inside the folder skips axes already
used by live symmetry. Other painting rulers still work.

The folder or object's mask and opacity apply to the combined result. To hide
just the far-right detail, paint black on the outer folder's mask at x = 850.
To repeat a masked detail everywhere, mask it inside the source.

### Move a reflection

Leave **Select reflections** on and choose **Move** with **Auto-Select** set to
**Layer**. Drag a visible part of a reflection with just one row selected and
no pixel selection. Dragging a folder's reflection moves the folder. On the
original side you can pick its children individually.

With a fixed vertical ruler on a parent folder, dragging the reflected object
10 px right moves its source 10 px left. If the object owns the ruler, the
object and ruler move together. To move one copy independently, first convert
that reflection to a layer. Double-click a visible reflection of a live
Smart Object with the Move tool to open its contents.

### Separate one or all reflections

Choose **Entire source**. When several reflections are available, choose a
numbered ruler sequence or **All reflections** under **Convert**.

- **Convert reflection to layer** places that copy below the source and leaves
  the other reflections live. **Convert reflections to layers** separates the
  full set and turns off live symmetry on that row.
- Converted Smart Objects share their contents by default. **Make independent**
  gives each converted copy its own embedded contents. Use **Layer > Smart
  Objects > Embed Linked** first for any linked objects in the source.

After separating one copy, the source remembers which reflection to skip.
Choosing a different ruler or turning live symmetry off and back on resets
that choice. The separated layer stays in the stack.

To preserve the look of the set, move masks, clipping, layer effects and any
reduced opacity or fill to a containing folder before conversion. The source
must have 100% opacity and fill when you separate its reflections. To
rasterize a live Smart Object, separate the reflections or disable live symmetry
first. Disabling live symmetry leaves the source and its rulers available.

### Smart Object contents and rulers

- **Duplicate Layer** keeps shared contents. **New Smart Object via Copy** creates
  an independent embedded source. Each duplicate gets its own attached rulers.
  Saving **Edit Contents** updates every object sharing those contents in the
  parent document. Saving edits to a linked source embeds the edited contents
  and leaves the external file untouched.
- **Convert to Smart Object** keeps a single layer's rulers or a live folder's
  own rulers on the new object. Rulers inside the folder travel with their
  owners into the cropped contents. For a folder without live symmetry, its
  own folder rulers travel inside too. Document-wide rulers stay on the canvas.
- A child ruler can inherit from the live folder again when unpacked.
  Other explicit links to outside parents become independent inside
  the contents. If conversion would break another live layer's link or leave
  an outside child without its parent ruler, include the related layers or
  reassign the ruler first.
- **Convert to Layers** brings the internal rulers back at the object's current
  placement, renaming conflicting paths and updating their links. A live object
  keeps its reflections on a containing folder. **Reset Transform** carries the
  object's attached rulers back with it.

### Limits and automation

Live documents currently use the CPU compositor. On large canvases, try
fewer active axes if painting becomes slow. Dragging a ruler previews its
reflections. During a normal Free Transform of the artwork, the preview can
show just the source until you commit or cancel.

Up to 19 rulers can be active. Live symmetry allows 64 placements including
the source, counting nested levels together. Two levels with four placements
each use 16. If the panel reports a limit, shorten the branch or turn off
**Inherit parent rulers** on a level.

The symmetry commands use the active row by default. Pass a layer ID in
`layer` to target another row. Use `layer.pickAt` to find it on the canvas.

| Command | Example parameters | Result |
| --- | --- | --- |
| `layer.liveSymmetry` | `{"enabled":true,"ruler":null,"inherit":true,"region":"entire","selectable":true}` | Enables automatic selection. A saved path name pins a ruler. Regions `left` and `right` follow the direction of the line. |
| `paint.setSymmetry` | `{"mode":"radial","axes":6,"history":true,"owner":42,"add":true}` | Adds a six-segment ruler to layer 42 alongside the active rulers. Omit `add` for the first ruler. Pass `owner:null` for a document ruler. |
| `paint.configureRuler` | `{"ruler":"Wheel","mode":"mandala","axes":8,"center":[300,200],"rotation":15}` | Changes an existing ruler in place. Omitted fields keep their current values when compatible. |
| `layer.liveSymmetry` | `{"enabled":true,"region":{"sector":1}}` | Repeats the first quadrant or sector of the active multi-axis ruler. |
| `layer.liveSymmetry` | `{}` | Reads settings, `waitingForRuler` and current `placements`. Instance 0 is the source. Reflections start at 1. |
| `layer.pickAt` | `{"x":850,"y":120,"select":false}` | Reports the layer and, on a selectable reflection, its `instance`. |
| `layer.transformReflection` | `{"instance":1,"matrix":[1,0,0,1,10,0]}` | Moves the first reflection 10 px right in document space by transforming its source. |
| `layer.expandSymmetry` | `{"instance":1,"independent":true}` | Separates one reflection with independent contents. Omit `instance` for all. |

Read the placements again after changing a ruler or separating a reflection,
since the remaining numbers can change.

## Painting and transform decisions

### Layer and folder transforms

A layer or folder can own several rulers. Moving, rotating, scaling or flipping the
owner transforms its artwork and attached rulers together by default. A folder
transform includes all descendant layers and their rulers. Use the same pivot and
transform for each, exactly once. Preview, cancel, commit and undo the change as a unit.

Ownership determines which rulers move. A layer can draw with an inherited folder
ruler without owning it. Moving just that layer leaves the folder ruler in place.
Keep explicit parent links and recompute reflected guides from the final axes.

A direct edit to a ruler is a separate operation. Child rulers follow their parent's
movement and rotation by default, with independent controls for each. Editing a
ruler alone leaves existing raster marks in place.

For example, start each row with a vertical folder axis at x = 500 and a child axis
at x = 300. The right guide is the reflection of the child across the folder axis.

| Action | Folder axis | Child axis | Reflected guide |
| --- | ---: | ---: | ---: |
| Initial state | 500 | 300 | 700 |
| Move the folder 20 px right | 520 | 320 | 720 |
| Move only the child layer 20 px right | 500 | 320 | 680 |

### Hierarchy and painting

- Start with straight, rotatable mirrors. Inherit the nearest applicable parent
  through folders by default. Allow explicit parenting, independent rulers and
  ignoring inherited rulers. Prevent cycles. Save ownership, scope and relationships
  with the document.
- Support several children per parent and nested branches. Reflect locally first,
  then reflect the resulting set through each ancestor once. Siblings never feed
  each other's reflections.
- Show reflected child guides as dashed lines. Drawing on either side uses the
  corresponding local axis. With the initial axes above, drawing an X at any of
  x = 150, 450, 550 or 850 produces all four Xs. The far-right X comes from
  reflecting the far-left X across the folder axis.
- Apply coincident copies once. Undo removes the whole stroke. Raster symmetry
  applies while painting only. Use ordinary layer and folder masks at the final
  canvas positions. A mask can hide one copy and reveal it later.

### Brush preview and controls

- On hover, show a brush outline at every distinct position where the stroke
  would land, including reflected guides on the opposite side. Update the preview
  when the active layer, ruler geometry, branch or brush changes.
- Default to the nearest eligible child, including its reflected counterpart.
  Allow manual branch selection with its ancestors, or all eligible branches.
  Choose the branch at pen-down and keep it until pen-up. The preview and painting
  must use the same branch even if the pointer crosses another ruler mid-stroke.
- Keep compact ruler indicators in Layers synchronized with a hierarchy panel
  and on-canvas handles. Support naming, locking, visibility, activation, scope
  and reparenting. Hiding guides leaves painting enabled. Allow temporary
  suspension of the parent, local ruler or all symmetry.
- Dock Rulers beside Layers. Bring it into view from the Window menu
  and make creation available directly from Layers, even on a blank document.
  All six ruler types default to the selected layer or folder. Offer an explicit
  document-wide target and preserve ownership when opening older drawings.
  See [Painting with nested rulers](brush-parity.md#painting-with-nested-rulers).

## Later work

| Area | Direction |
| --- | --- |
| Vector symmetry | Create independent editable paths by default. Offer live linked reflections per vector layer, off by default. Edits from any copy update the linked set. Preserve editable paths when unlinking or removing a ruler. |
| Illustration tools | Consider pressure-sensitive freehand vector strokes, width and curve edits, and erasing up to intersections after the ruler workflow is in place. |
| Other ruler types | Explore curved rulers as a separate extension. |

## Deferred ideas

These are candidates for a future decision. Neither is scheduled.

| Idea | Why revisit it | Current approach |
| --- | --- | --- |
| Cross-document ruler presets | Reuse a hierarchy in another drawing, with optional scaling to the new canvas. | Save rulers with their document. |
| Ruler-only layers | Organize guides in the layer stack without drawable content. | Attach rulers to ordinary layers and folders and manage them in the hierarchy panel. |
