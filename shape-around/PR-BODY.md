Part of #171, the first of the three PRs agreed there: Shape Around, then echo in Contour Fill, then Background.

## What it does

**Object › Add Shape Around** puts a shape around the selected objects, linked to them: move, turn, size or reshape them and the shape is drawn again around them. It starts 3 mm out and filled, as an appliqué piece does, and takes any stitch type.

Its settings sit under a **Shape Around** heading at the top of the Stitch panel, with a line under them, so they read as the shape's and not its stitches':

- **Distance**: how far it reaches past the objects. It stays at least 0.1 mm past the gap.
- **Inside**: Filled, or Cut out with a **Gap** round the objects (0 to 10 mm; 0 cuts right along them). A filled shape is sewn before its objects, a cut-out one after them.

Layers marks a linked shape with a link icon, and pointing at it says what it follows. **Object › Unlink Shape**, also in the right-click menu, leaves it where it is as an ordinary shape. Moving its points by hand or deleting its objects does the same.

**Add Appliqué Around** now makes the same linked shape, filled, so the piece follows its design, as you suggested in #171. Its panel has only Distance, because the fabric goes under the whole design. Appliqués made before this stay as they were.

A shape or an appliqué can go around another linked shape, up to four deep (an appliqué around a shape around a heart), and the whole chain follows. Copied with its objects, a shape follows the copies; copied alone, it isn't linked, so it doesn't jump back onto the original.

Agents get `add_shape_around` and `unlink_shape`, and `around_distance_mm` and `around_gap_mm` in `set_object`.

In the file it's `data-tl-link="keys;distance;gap"` on the shape and `data-tl-key` on each object it's around (see docs/studio.md).

## A question: several objects at once

With several objects selected you get **one** shape around all of them, with one distance, gap and stitch type. Objects far apart give one object in separate pieces; as the distance grows, the pieces join into one outline. The heart and star below are 19.8 mm apart, so they show as two pieces at 3 mm and join just past 9.9 mm.

Maarten expected one outline round both at first, but this is how Add Appliqué Around already works, and raising Distance joins them. We'd keep it like this for now. **Is that OK with you, or would you rather have one outline that always wraps around everything (or a shape per object)?**

## Screenshots

The shape was recoloured blue here so it stands out. By default it takes its first object's colour.

| | |
|---|---|
| ![Object menu with Add Shape Around and Unlink Shape](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/01-object-menu.png) | ![Layers row with the link mark and its tooltip, Follows Heart, Star](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/05-layers-link-tooltip.png) ![Right-click menu with Unlink Shape](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/06-right-click-unlink.png) |
| Object › Add Shape Around and Unlink Shape | The link mark in Layers, and Unlink Shape in the right-click menu |

**Heart and star together at the default 3 mm: one object in two pieces**
![Heart and star at 3 mm, two pieces](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/02-two-objects-3mm.png)

**The same shape at 12 mm: the pieces join**
![The same shape at 12 mm, one outline](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/03-two-objects-12mm-merged.png)

**The star moved: the shape follows** (compare with the one above)
![The star moved and the shape redrawn around it](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/08-star-moved-shape-follows.png)

**Cut out with a 2 mm gap, sewn in Contour Fill, 30 mm out: echo rings around the motif**
![Cut out, 2 mm gap, Contour Fill](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/04-cut-out-gap-contour.png)

**An appliqué made by Add Appliqué Around: only Distance**
![Appliqué Around with only the Distance row](https://raw.githubusercontent.com/MJLHThomassen/zigzag/bada9be6d292aa06a4c954f7117acf3d1fcb7fc8/shape-around/07-applique-around.png)

## Tests

New tests cover following a moved design, cut out and filled, a gap of 0 through save and reopen, the distance kept 0.1 mm past the gap, chains, copy and paste, unlinking, the Stitch panel rows and sliders (including dragging Gap to 0 and double-clicking Distance back to its default), and the agent tools. All app and core tests pass. Translations are filled in for the 15 languages.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEKRFYdhp1DAZKv5sJ
