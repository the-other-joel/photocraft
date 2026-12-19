# Perspective rulers

Open **Window > Rulers** and select **Perspective**. A perspective setup holds
one shared view and several working planes. Drawing rulers linked to those
planes keep their editable shapes and follow changes to the view immediately.
You can put a gear, its hub and its bolt circles on one plane, then turn that
plane or the whole view together.

The three pages in the Rulers panel have different jobs:

| Page | Purpose |
| --- | --- |
| **Symmetry** | Repeat painted marks or the editable contents of a live symmetry object. |
| **Drawing** | Create and edit shapes and paths that guide a stroke. |
| **Perspective** | Set the view and working planes used by linked drawing rulers, or draw along their perspective directions. |

Opening a page does not change the drawing constraint. **Draw perspective
axes** explicitly chooses perspective directions; turn it off to follow drawing
ruler outlines again.

## Start with a shared surface

1. Open the arrow on **Add perspective** and choose **One point**, **Two
   point** or **Three point**. The main button creates a two-point setup.
2. Under **Working plane**, use the **Plane** dropdown to choose **Front**, **Ground** or **Side**. Each new
   setup includes these three planes. Start with Front for a gear face or a
   panel of machinery.
3. Leave **Use perspective for new rulers** checked, then switch to Drawing.
   The creation area states which perspective and plane new rulers will use.
4. Use the arrow beside **Add ruler** to choose **Gear**. Then choose **Circle**
   for its hub and add another for its bolt circle.
   Their recipes remain separate, but all three refer to the selected plane.
5. Return to Perspective. Change **View turn (°)** or **View tilt (°)** to
   change the view, or open **Plane position and rotation** to move only that
   shared surface. Every linked ruler updates while you change the value.

When a new ruler's default canvas centre lies on a plane's horizon, it starts
at the visible plane origin instead. This lets Ground and Side create usable
rulers even when the centre cannot represent a finite point on the plane.

Changing the active plane affects subsequent creations and perspective-axis
drawing. Existing rulers keep their own plane assignments. Unchecking **Use
perspective for new rulers** creates ordinary drawing rulers without removing
the links from existing ones.

## Attach or change an existing ruler

Select the ruler in Drawing. Its **Perspective** section has **Perspective
setup** and **Working plane** controls. Choose a setup and plane to attach
the selected ruler, or assign it to a different surface.

Attachment keeps the ruler's source recipe, its apparent centre and its
approximate apparent size. Its outline changes with the new surface's
foreshortening. A circle remains an editable Circle; it can appear elliptical
on the canvas without changing its Type to Ellipse. Teeth, corners, modifiers,
custom curves and stroke settings remain editable.

The Drawing page's dimensions and centre describe that unprojected source
shape. A camera change can move or foreshorten the visible outline without
rewriting those numbers. Use the ruler's **Adjust on canvas** control to place
it directly in the projected view.

An existing ruler's centre must lie on the visible part of its chosen plane.
If attachment reports that the centre is on or beyond the plane's horizon,
move the ordinary ruler onto the visible surface and try again. The failed
assignment leaves the ruler unchanged.

Choose **None** under Perspective setup to remove foreshortening and return to
an ordinary parametric ruler. This preserves its recipe, centre and approximate
size. It does not turn a Gear into a fixed collection of outline points.
One Undo restores the previous assignment.

Changing a ruler's **Type** or **Preset** keeps its perspective link. Personal
shape presets contain reusable recipes, not references to a particular
document's camera or plane. Preset replacement still offers the normal
protection for custom parameter changes.

## Change the view

**Type** can switch an existing setup between one-, two- and three-point
perspective without recreating its planes or child rulers. These are starting
orientations for the same linear perspective view. Editing the angles can
change how many world directions converge; the Type label follows the current
view.

| Control | Effect |
| --- | --- |
| **View turn (°)** | Turns the view left or right. |
| **View tilt (°)** | Tilts the view up or down, including the vertical convergence used in three-point perspective. |
| **Horizon tilt (°)** | Rolls the view and its horizon. |
| **Field of view (°)** | Changes the width of the camera's view through its focal length. |
| **Center X (px)** / **Center Y (px)** | Move the view's canvas centre. These are under **View position**. |
| **View distance** | Moves the camera relative to the working planes. This is also under View position. |
| **Show guides** | Shows or hides the working-plane grid and horizon. Drawing rulers retain their own Show and Snap controls. |

Numeric edits update the guides immediately. A drag or text adjustment is one
Undo step, and Escape restores the value during the edit. Changing the view
updates the guides and future strokes; it does not repaint marks already in
the artwork.

### Adjust the view on the canvas

Choose **Edit view** on the contextual task bar or **Adjust on canvas** in
Perspective properties. The camera handles appear only while editing, so
painting near a vanishing point leaves the camera alone. The letters here
refer to the shared **world** directions, even on a rotated working plane.

| Handle | Drag action |
| --- | --- |
| Centre | Move the view. Dragging away from the handles also moves it. |
| Horizon line | Slide it up or down to tilt the view. |
| Round handle, initially to the right | Rotate the horizon. |
| X or Z | Drag along the horizon to turn the view. The two directions stay perpendicular in the scene. |
| Y | Drag across the horizon to adjust vertical convergence. |
| Upper square | Turn and tilt the view. |
| Lower square | Change focal length and field of view. |

A letter in a circle marks a vanishing point. A diamond gives you a handle
for a direction whose vanishing point is off screen, overlaps another handle,
or is at infinity. Drag the diamond to change the angle. The guide lines show
where the direction converges.

The linked outlines and working-plane grid preview the draft together. Arrow
keys nudge the centre; Shift with an arrow makes a larger nudge. Press Enter
or **Apply (Enter)** to accept one Undo step. Press Escape or **Cancel (Esc)**
to restore the original view. All view parameters are also available as
keyboard-editable fields in the panel.

## Working planes

Front starts in the world's X/Y plane, Ground in X/Z, and Side in Y/Z.
Ground and Side start away from the camera so their surfaces are usable in
the one-point view. These names describe starting orientations; you can rename
and rotate any plane.

Turn on **Show all plane grids** to compare the surfaces of the current
setup. The active surface has the densest grid. Showing extra grids leaves
both your drawing direction and the surface for new shapes unchanged.

Use the arrow on **Add plane** to start from Front, Ground or Side. Under
**Plane position and rotation**, edit Position X/Y/Z and Rotation X/Y/Z for
an arbitrary surface. These positions are world coordinates; their initial
scale is chosen from the document size. They are independent of a ruler's
source Width, Height and rotation.

Rulers on the same plane share its pose. Rulers on other planes share the
camera but keep their own surface positions. A rotated plane can have different
vanishing directions from the world's main axes, while still belonging to the
same consistent view.

Renaming a setup or plane leaves its links intact. Remove is unavailable while
drawing rulers still reference the setup or plane. Reassign or detach those
rulers first. Removing the active plane selects another plane when available;
removing the last plane also turns off perspective-axis drawing.

## Choose how the stroke follows perspective

With **Draw perspective axes** off, the usual drawing-ruler modes work on
the chosen surface. Shape geometry and its stroke construction are evaluated
in the plane before projection.

| Drawing-ruler setting | Behaviour on a working plane |
| --- | --- |
| **Along ruler** | Follow the projected shape or custom path. |
| **Parallel** | Follow a parallel offset on the surface. Separation can narrow toward the horizon on the canvas. |
| **Scale from pivot** | Follow a scaled copy on the surface, including concentric circles viewed in perspective. |
| **Perpendicular** | Follow a normal to the source contour on its surface. Its projected angle need not look like a right angle on the canvas. |
| **Radial** / **Bend** | Construct the ray or curved ray around the source pivot, then project it onto the canvas. |
| **Extend ends** | Continue an open construction guide, with the visible result clipped at projection limits. |

**Distance** still measures drawing-ruler acquisition in document pixels.
**Strength** controls the amount of constraint. Both remain visible in the
Drawing page's Stroke section with Advanced off. Painting symmetry can repeat
the resulting constrained stroke, as it does for ordinary drawing rulers.

With a brush selected, choose **Draw axes** on the contextual task bar or
**Draw perspective axes** in the panel. With **Show guides** on, hover to
see the projected lines through the brush before drawing. The lines stay
anchored to the start of the stroke while you aim.

- **Auto** lets your pen settle before locking. A dashed line shows the
  leading direction. When two guides nearly overlap, Auto gives you more
  room to steer. A short stroke resolves when you lift the pen.
- **X** and **Y** follow the working plane. **Z** follows its normal. Pick
  one to constrain successive strokes immediately, even when you start at
  an angle. Choose **Auto** to resume choosing with the pen. Switching
  directions leaves the working plane and linked shapes in place.

The chosen guide stays solid until pen-up. **Strength (%)** controls how
closely the brush follows it. Choose **Outlines** on the bar or **Draw along
rulers** on the Drawing page to follow shapes again. Hold Shift at pen-down
to bypass the ruler for one stroke.

## Layers, files and limits

Perspective assignment and layer ownership are independent. **Attach to** still
chooses which layer or folder carries a drawing ruler. Moving one owner moves
its attached guides without moving the shared camera or rulers owned elsewhere.
Whole-document resizing, cropping and rotation carry the shared view with the
artwork.

Rulers inside Smart Object contents retain their shared view and planes. When
contents are converted back to layers, their plane references are remapped so
they cannot accidentally connect to a different view in the destination
document. Rulers imported together still share their imported plane; another
instance can keep its own imported view.

Save as **.pcraft** to preserve the setups, planes, source recipes, assignments
and drawing mode. Older native files without perspective data continue to open
as ordinary rulers. A document supports up to 16 perspective setups, 64 working
planes and 64 drawing rulers.

Conversions to paths, selections or symmetry paths use the projected outline.
A projected custom curve exports as sampled points because its projected
geometry cannot generally be represented by the same ordinary Bézier handles.
The existing path-conversion point limit still applies.

A stored ruler must stay entirely in front of the camera and within supported
coordinates. An edit that would make it cross the camera plane is refused and
leaves the previous state intact. Move the surface farther away, reduce the
ruler's size or choose a less extreme view. Curved guides receive additional
samples when magnified; an edit that exceeds the sample budget reports the
limit instead of displaying a misleading coarse outline.

This pass provides linear perspective. Fisheye and isometric views, repeated
depth offsets and the proposed held depth hotkey are planned for later passes.

## Automation

Use the same commands as the panel. IDs come from command responses and
`perspective.list`; names can change without breaking references.

| Command | Parameters and result |
| --- | --- |
| `perspective.list` | Inspect setups, planes, active choices and drawing settings. |
| `perspective.set` | Omit `id` to add a setup and three planes. Pass an existing `id` to edit its `value` or choose `preset`. Presets are `onePoint`, `twoPoint`, and `threePoint`. Returns the setup `id` and active `plane`. |
| `perspective.plane.set` | Omit `id` to add a plane to `setup`; choose `kind` as `front`, `ground` or `side`. Pass an existing `id` to patch its name or `pose`. |
| `perspective.settings` | Patch `value` with `activeSetup`, `activePlane`, `autoAttach`, `drawAxes`, `axis` (`auto`, `x`, `y`, `z`), `allGrids` and `strength` (0–1). |
| `perspective.attach` | Assign the drawing ruler named by `name` to `plane`, or omit `plane` to use the active plane. |
| `perspective.detach` | Remove the perspective assignment from the ruler named by `name`. |
| `perspective.plane.remove` / `perspective.remove` | Remove the plane or setup identified by `id`, after detaching its rulers. |

For example, with a document open, create a view:

```text
perspective.set {"preset":"threePoint"}
```

Its Front plane is selected and automatic attachment is on by default. Add a
gear through the existing drawing-ruler command:

```text
ruler.set {"value":{"name":"Gear","geometry":{"shape":"gear","width":180,"height":180}}}
```

Use the returned setup ID when editing the camera. The `camera` object accepts
`center`, `focal`, `distance`, `yaw`, `pitch` and `roll`; plane `pose` accepts
`origin` and `rotation`, each a three-number array. Partial object patches keep
omitted values. `ruler.list` includes each ruler's persistent `perspective`
binding, and the ordinary ruler conversion and paint commands use it.
