# Symmetry ruler design decisions

**2026-12-11 · PhotoCraft fork**

See [Painting with nested rulers](brush-parity.md#painting-with-nested-rulers)
for setup, branch selection, automation and the reflection limit.

The [existing independent rulers](brush-parity.md#painting-with-several-rulers) reflect
the original stroke once per axis. Keep that behavior for saved independent rulers.
The first priority is hierarchical raster drawing with a brush preview.

## First priority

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
- Dock Symmetry Rulers beside Layers. Bring it into view from the brush toolbar
  and make creation available directly from Layers, even on a blank document.
  Straight rulers default to the selected layer or folder. Offer an explicit
  document-wide target and preserve ownership when opening older drawings.
  See [Painting with nested rulers](brush-parity.md#painting-with-nested-rulers).

## Later work

| Area | Direction |
| --- | --- |
| Vector symmetry | Create independent editable paths by default. Offer live linked reflections per vector layer, off by default. Edits from any copy update the linked set. Preserve editable paths when unlinking or removing a ruler. |
| Illustration tools | Consider pressure-sensitive freehand vector strokes, width and curve edits, and erasing up to intersections after the ruler workflow is in place. |
| Other ruler types | Explore radial, rotational and curved symmetry after straight mirrors. |

## Deferred ideas

These are candidates for a future decision. Neither is scheduled.

| Idea | Why revisit it | Current approach |
| --- | --- | --- |
| Cross-document ruler presets | Reuse a hierarchy in another drawing, with optional scaling to the new canvas. | Save rulers with their document. |
| Ruler-only layers | Organize guides in the layer stack without drawable content. | Attach rulers to ordinary layers and folders and manage them in the hierarchy panel. |
