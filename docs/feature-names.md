# Feature naming

PhotoCraft names its own raw-processing workspace **RAW Develop**, the adjustment **RAW Develop Filter**, and its raw preferences **RAW Defaults**. All 34 shipped non-English catalogs use the new keys and localized labels.

## Compatibility boundary

The `filter.cameraRaw` command, raw preference IDs, Rust type names and serialized settings remain stable. Existing documents retain their own saved filter names. New filters get the neutral display name.

Adobe Camera Raw PSD/action descriptor class names, XMP namespaces and the settings-file compatibility descriptions are unchanged. Import/export mapping code and attribution are unchanged.

A Photoshop action's step name is stored in the action file, so a saved Camera Raw step keeps Photoshop's "Camera Raw Filter" wording and a loaded action round-trips unchanged. Only PhotoCraft's own step labels, menus and windows say RAW Develop Filter.

## Validation before readiness

Review menu and dialog layout in the supported interfaces, run the engine/UI tests and the existing PSD/action/XMP round-trip tests, and complete the normal platform gates. This is a feature naming change, not a legal determination.

The catalog cleanup removes 136 dormant rows for branded composer labels, PDF presets, old Photoshop defaults and the unused raw-opening label. No active non-localization call sites use those keys. Current PhotoCraft defaults and required compatibility descriptions remain intact. Regression guards cover production Rust display literals and catalog keys; explicit exceptions document interchange descriptions and identifiers.

## Symmetry Rulers

The **Rulers** panel has three tabs. [Drawing](drawing-rulers.md) guides
strokes along editable shapes and paths. **Symmetry** manages painting mirrors.
[Perspective](perspective-rulers.md) manages shared views and working planes.
**Owner** determines
which layer or folder carries the ruler when transformed. **Parent** determines
which ruler reflects its marks. See [Painting with nested rulers](brush-parity.md#painting-with-nested-rulers).

**Live Symmetry** mirrors the editable contents of a folder or Smart Object.
**Source region** chooses which part of the artwork to mirror. **Select
reflections** lets the Move tool reach the source through a reflection.
**Make independent** gives separated copies their own embedded contents.
See [Live symmetry on folders and Smart Objects](symmetry-rulers.md#live-symmetry-on-folders-and-smart-objects).

## Perspective rulers

**Perspective setup** names a shared view. **Working plane** names a surface
on which drawing rulers keep their editable recipes. **One point**, **Two
point** and **Three point** describe starting orientations of the same linear
view. **Draw perspective axes** chooses strokes along the active plane's
directions. **Use perspective for new rulers** describes automatic assignment;
**Draw along rulers** returns to the existing drawing-outline constraint.
These descriptive names belong to PhotoCraft's Rulers panel.

## Drawing colors and freehand fills

**Fill on release** describes the freehand Lasso option. **Freehand Fill** is
the corresponding history entry. **Transparent paint** names the checkerboard
control that removes coverage using the current drawing tool. See
[Painting with two colors and transparency](drawing-colors.md).

## Outline Fill (paint.outlineFill)

The tool that fills or strokes a freehand, Alt-click, rectangle or ellipse outline, instead of selecting it, is the **Outline Fill Tool**. It sits in the Paint Bucket's group (key G).

Check of 2026-12-05 (standards/naming.md rule 4):

- *Owners' lists and web search:* no software trademark found for "Outline Fill". The phrase appears elsewhere only as an ordinary description, for example of a digitizing method in embroidery software.
- *Registers, 2026-12-08:* no mark named "Outline Fill" in any class. USPTO Trademark Search (`CM:"outline fill"`): no results. EUIPO TMview ("outline fill"): four figurative marks whose descriptions mention an outline and a fill; none is named Outline Fill. WIPO Global Brand Database (brand name "outline fill"): the closest matches are marks named "Outline" in unrelated classes.

This is a naming record, not a legal determination.

## Filter layers

A filter that stands in the layer stack on its own, applied to the layers beneath it, is a **filter
layer** (Layer › New Filter Layer, `docs/filter-layers.md`). The name describes the feature in
plain words and uses no other product's name for it.
