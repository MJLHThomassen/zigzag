<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3AuwqpHnbWSt1GQecDFj85V)_

A Pattern Fill in Texture mode can now be a single stamp: one copy of the pattern, placed where you want it. You can also choose which side of the pattern has needle points. This is the single stamp from #173.

It builds on #227 and #229, which are both merged, and it's up to date with `main`.

## Single stamp

_The pictures were taken before two names changed: the stamp's **Angle** is now **Rotate**, and **Everywhere** is now **All**._

![A heart stamped once in an oval, with the Stitch panel](https://raw.githubusercontent.com/MJLHThomassen/zigzag/8fe165a8909bed2d9370b51c6e5ded6ef1cd7c5d/pr-pictures/single-stamp.png)

- **Layout** has a new choice, **Single**. The copy starts in the middle of the shape.
- Drag the yellow crosshair to move it. It snaps to the middle, and a double-click puts it back there.
- **Rotate** turns the stamp. It shows as an arrow like the fill's: drag an end of the arrow to turn it, with Shift for steps of 15°.
- **Size** goes up to 100 mm for a stamp. **Align to** and **Repeat spacing** are hidden, since one copy doesn't need them.
- The stamp moves, turns and flips with its shape. Resizing or stretching the shape leaves the stamp's size and angle alone.

Motif mode doesn't offer **Single**.

## Needle points

![The four choices](https://raw.githubusercontent.com/MJLHThomassen/zigzag/8fe165a8909bed2d9370b51c6e5ded6ef1cd7c5d/pr-pictures/needle-points.png)

The **Pattern only** checkbox is now a menu, **Needle points**, in every layout: **All**, **Outside**, **Inside** and **Pattern only**. **Outside** keeps the inside of the pattern smooth, and **Inside** keeps the ground around it smooth.

- **Outside** and **Inside** need a pattern of closed lines, such as the library's shapes. They're grayed out for open lines.
- A smooth stitch is at most 12 mm, so wider areas still get some needle points.
- Existing designs keep their setting and sew the same, except that a stitch that came out over 12 mm on curved rows is now sewn in two.

## Files and agents

- New in the SVG: `layout=single`, `turn=30`, `needles=outside` and `needles=inside`.
- New in `set_object`: `layout: single`, `motif_turn` and `pattern_needles`. `pattern_only` still works.

## Testing

The automated tests pass, with new ones for placing, turning, saving, both sides, stitch length, curved rows, the panel and dragging on the canvas. Maarten tried it in the app on Windows, including the maintainer's fixes. It hasn't been sewn out on a machine.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEU3R4YZ3Vg53NQTov
