<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3NMfRTbKQJxzVPFqAZHJK5y)_

Closes #184.

Contour Fill can now follow the **Shape** or a **Circle**, each as **Rings** or a **Spiral**, with one Spacing slider from 0.25 to 20 mm. This replaces Coverage (Solid / Open). It also fixes the messy middle of a spiral that follows a star.

| Row in the Stitch panel | Options | Shown for |
|---|---|---|
| **Follow** (replaces Coverage) | Shape · Circle | always |
| **Style** | Rings · Spiral | always |
| **Rows** | Even · Flexible (each row a smaller copy of the outline) | Shape |
| **Corners** | Round · Sharp | Shape with Even rows |
| **Start** | Center · Edge | Spiral |
| **Join** | Sewn · Cut | Rings |
| **Join at** | Auto · Custom, with a marker to drag | Rings with Join: Sewn |
| **Center** | Auto · Custom, with a marker to drag | Circle |
| **Spacing** | 0.25 to 20 mm | always |

Corners, Join at and Center are not in the ticket. They came out of testing. The two markers show when one object is selected.

### Join: Sewn or Cut

Sewn takes a stitch from each ring to the next. Cut ties off and cuts after every ring.

| Sewn | Cut |
|---|---|
| ![Rings on an H, Join set to Sewn](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/h-sewn.png) | ![Rings on an H, Join set to Cut](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/h-cut.png) |

With **Join at** set to Custom, the joins start at the marker on the outline and run inward:

![Heart with its joins starting at a marker at the top left](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/join-at.png)

### Spirals

A spiral has no connecting stitches. Where a shape's rows part, as in an H, each part gets its own spiral, with a cut between them.

| Star, one spiral | H, one spiral per part |
|---|---|
| ![Spiral that follows a star](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/star-spiral.png) | ![Separate spirals in an H](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/h-spiral.png) |

### Circles

| Rings | Spiral, with Center moved |
|---|---|
| ![Round rings in a star](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/star-circles.png) | ![Round spiral in a heart, its center moved to the left](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/circle-center.png) |

### Corners: Round or Sharp

This sets how even rows go past an inner corner, like the top of a heart. New contours start as Round where that corner is sharper than square.

| Round | Sharp |
|---|---|
| ![Heart with round inner corners](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/round.png) | ![Heart with sharp inner corners](https://raw.githubusercontent.com/MJLHThomassen/zigzag/01011b3af135e40df01a683cf1dbf20024922c70/contour/app/sharp.png) |

### Existing designs

| Saved as | Opens as | Stitches |
|---|---|---|
| Solid + Rings | Shape + Rings | Unchanged |
| Solid + Spiral | Circle + Spiral, from the center | Unchanged |
| Open + Rings | Shape + Rings | Same rings, with about half as many stitches on curves |
| Open + Spiral | Shape + Spiral, from the edge | Gets the star fix, and splits where rows part |

I compared 16 Solid designs before and after, and their stitches are identical.

### Also in here

- Agents can set all of these (`contour_follow`, `contour_rows`, `contour_rings`, `contour_start`, `contour_corners`, `contour_join_mm`, `contour_center_mm`).
- The new text is translated in all 15 languages. The translations are machine-made, so a native speaker may want to look at them.
- The docs and changelog are updated.

### Testing

All tests pass: 1172 in core and 1703 in the studio app. New ones cover the joins, spirals, corners and circle centers. Maarten tested it in the app on Windows. The screenshots are from the app.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEQEiaAhAbTyff9pyh
