<!-- claude-projects-attribution -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z37tbszGzSaoHPiZjStxESdM)_

A Pattern Fill in Motif mode now reaches its shape's edge, without stray stitches. This PR also adds **Align to** and **Offset** for Pattern Fill.

## The bug

- **Gaps at the edge.** Any piece of the pattern that crossed the outline was left out whole, so the fill stopped short of the edge. The pattern is now cut exactly at the outline.
- **Stray stitches.** Between rows, the thread went straight across bare cloth where the gap was under 6 mm, which left diagonals across corners. It now follows the outline.
- **Slanted stitches near the edge.** Cutting at the outline can leave an end shorter than the shortest stitch, which would pull the stitch before it out of line. Those ends are left out.

![Motif fill before, after, and after with Align to: Shape](https://raw.githubusercontent.com/MJLHThomassen/zigzag/7c0df49e92abb1d44f1d2c6099978e371fc9b901/pr-pictures/before-after.png)

Where the thread travels between rows, it shows as a piece of the outline, also round holes. The rest of the outline stays open, as before.

## Question for you

These fixes have no setting, so they also change Motif fills in existing designs. The pattern stays where it was, but it gains stitches along the edge. I see the old edges as a bug. Can it stay fixed for everyone like this, or would you like an option for the old behavior?

## New settings, in Texture and Motif

- **Align to: Shape / Page.** Shape starts the pattern at the shape's top-left corner. Page is how it works today: shapes drawn together share one pattern. Existing designs stay on Page. A new Pattern Fill starts on Shape.
- **Offset** moves the pattern right and down, like H-Offset and V-Offset in PE-Design.
- Agents can set `motif_align` and `motif_offset_mm` in `set_object`.

![The Stitch panel; top row Page, Shape, and Shape with a 2.5 mm offset](https://raw.githubusercontent.com/MJLHThomassen/zigzag/7c0df49e92abb1d44f1d2c6099978e371fc9b901/pr-pictures/pattern-align-offset.png)

## Also fixed

A pattern you redraw at another size is sewn at that size in the shapes that use it. It used to be shrunk back to the old size. A **Size** set for a shape stays in proportion.

## Testing

All automated tests pass, with new ones for the edges, corners, alignment, offset and pattern size. I tried it in the app on Windows. It hasn't been sewn out on a machine.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEFcZNgsW2qvYXrE7n
