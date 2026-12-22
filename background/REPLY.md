Thanks, that makes it a lot simpler. Here's a second design that follows your suggestions: a Background is just a shape whose outline ZigZag computes, and it uses the normal Stitch panel. Does this look like the right direction before I start on it?

### 1. Background is a live shape with normal stitch types

**Object › Add Background** adds one "Background" row at the bottom of Layers. Its outline is always the whole hoop minus every object, grown by a gap. When it's selected, a **Background** panel takes the place of Transform (you can't move it anyway): Leave out, Gap, Edge margin and Holes in design. Under it is the same Stitch panel as for any shape, so Meander gives stipple, Pattern Fill gives motifs, and Fill or Contour work too.

![Background selected, stitched with Contour Fill from the holes](https://raw.githubusercontent.com/MJLHThomassen/zigzag/e828bcf4e612e6a8395840488c5abbb25cee7553/background/bg-window-echo.png)

<details><summary>Same Background with Meander (stipple)</summary>

![Background stitched with Meander](https://raw.githubusercontent.com/MJLHThomassen/zigzag/e828bcf4e612e6a8395840488c5abbb25cee7553/background/bg-window-stipple.png)

</details>

### 2. Echo is a Contour Fill option

As you suggested, echo becomes one new Contour Fill row: **Rings start at: All edges / Outline / Holes**. "All edges" is what Contour does today. "Holes" grows the rings out from the design until they reach the hoop, which is echo quilting. The row only matters for shapes with holes, so a plain shape looks the same as today.

To echo a single object, **Object › Path › Shape Around Selection** makes a linked shape around the selection (distance, round or sharp corners, cut the selection out or not). With the cut-out and Contour from the holes you get echo rings around just that object. Without the cut-out, the same shape works as a patch border or an appliqué piece (#170, #173).

![Contour "Rings start at" options, and the Shape Around Selection flow](https://raw.githubusercontent.com/MJLHThomassen/zigzag/e828bcf4e612e6a8395840488c5abbb25cee7553/background/bg-flows.png)

### 3. A quilt block needs no extra Background

One Background per design is enough. A block is just a drawn shape: give a square Contour Fill with "Rings start at: Holes" and put it under the heart. Remove overlaps (on by default) already cuts the heart out of the square, so the rings grow out from the heart. The Background then only fills the border around the square. The same goes for a sampler with several blocks, or a banner behind lettering.

![A quilt block: echo inside a drawn square, crosshatch Background around it](https://raw.githubusercontent.com/MJLHThomassen/zigzag/e828bcf4e612e6a8395840488c5abbb25cee7553/background/bg-quilt-block.png)

### 4. Linked shapes in Layers and Sequence

A linked shape is an ordinary row with a small link mark. "Around Heart" goes right above its source, so it's sewn just after it. The Background always stays at the bottom. Selecting a linked shape outlines its source, and the link mark offers "Select source" and "Unlink" (which keeps the current outline as a normal shape).

![Linked shapes in Layers and Sequence](https://raw.githubusercontent.com/MJLHThomassen/zigzag/e828bcf4e612e6a8395840488c5abbb25cee7553/background/bg-layers.png)

### Open questions

1. Should the Background be sewn first (it's the bottom row in Layers), or last, after the design?
2. Clicks on empty cloth: should they select the Background, or should it only be selectable from Layers so it doesn't get in the way?

If this looks good, I'd build it in three PRs: first the Contour "Rings start at" row, then the Background, then Shape Around Selection (which the appliqué work can share).
