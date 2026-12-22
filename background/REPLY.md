Thanks, that makes it a lot simpler. Here's a second design that follows your suggestions: a Background is just a shape whose outline ZigZag computes, and it uses the normal Stitch panel. Does this look like the right direction before I start on it?

### 1. Background is a live shape with normal stitch types

**Object › Add Background** adds one "Background" row at the bottom of Layers. Its outline is the hoop (or a chosen shape) minus every object, grown by a gap. When it's selected, a **Background** panel takes the place of Transform (you can't move it anyway): Area, Leave out, Gap, Edge margin and Holes in design. Under it is the same Stitch panel as for any shape, so Meander gives stipple, Pattern Fill gives motifs, and Fill or Contour work too.

![Background selected, stitched with Contour Fill from the holes](https://raw.githubusercontent.com/MJLHThomassen/zigzag/14ca10dd55d8e23c227bc2c3deaa27b1b840677f/background/bg-window-echo.png)

<details><summary>Same Background with Meander (stipple)</summary>

![Background stitched with Meander](https://raw.githubusercontent.com/MJLHThomassen/zigzag/14ca10dd55d8e23c227bc2c3deaa27b1b840677f/background/bg-window-stipple.png)

</details>

### 2. Echo is a Contour Fill option

As you suggested, echo becomes one new Contour Fill row: **Rings start at: All edges / Outline / Holes**. "All edges" is what Contour does today. "Holes" grows the rings out from the design until they reach the hoop, which is echo quilting. The row only matters for shapes with holes, so a plain shape looks the same as today.

To echo a single object, **Object › Path › Shape Around Selection** makes a linked shape around the selection (distance, round or sharp corners, cut the selection out or not). With the cut-out and Contour from the holes you get echo rings around just that object. Without the cut-out, the same shape works as a patch border or an appliqué piece (#170, #173).

![Contour "Rings start at" options, and the Shape Around Selection flow](https://raw.githubusercontent.com/MJLHThomassen/zigzag/14ca10dd55d8e23c227bc2c3deaa27b1b840677f/background/bg-flows.png)

### 3. Linked shapes in Layers and Sequence

A linked shape is an ordinary row with a small link mark. "Around Heart" goes right above its source, so it's sewn just after it. The Background always stays at the bottom. Selecting a linked shape outlines its source, and the link mark offers "Select source" and "Unlink" (which keeps the current outline as a normal shape).

![Linked shapes in Layers and Sequence](https://raw.githubusercontent.com/MJLHThomassen/zigzag/14ca10dd55d8e23c227bc2c3deaa27b1b840677f/background/bg-layers.png)

### Open questions

1. Should the Background be sewn first (it's the bottom row in Layers), or last, after the design?
2. Clicks on empty cloth: should they select the Background, or should it only be selectable from Layers so it doesn't get in the way?
3. Is one Background per design enough to start? And for a quilt block, should "Inside a shape" pick a drawn rectangle, or should that rectangle itself become the Background?

If this looks good, I'd build it in three PRs: first the Contour "Rings start at" row, then the Background, then Shape Around Selection (which the appliqué work can share).
