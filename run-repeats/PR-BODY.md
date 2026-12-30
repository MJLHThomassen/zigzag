<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3KKFdUHrjXwVTxVYx1A5b6x)_

Replaces **Passes** in a Run's Stitch panel with one **Style** menu, with a drawing of the thread beside each option. It adds bean stitch: each stitch is repeated (forward, back, forward) before the next one, instead of sewing the whole line again.

![A heart sewn in the Beads style, with the strip and the Style menu in the panel at the right](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/style-window.png)

## How it works

The menu has two groups:

- **Whole line**: Single, Double, Triple and Redwork, as before.
- **Each stitch**: **Bean** sews every stitch 3 times, **Beads** sews every third stitch 5 times, and **Dashes** alternates three triple stitches with a single one.

Below those is **Custom**, for any other pattern.

Triple and Bean leave the same thread in the same holes and differ only in the order they're sewn. To show that, a strip above Length has a needle sew the style you point at in the menu, in its real order. With the menu closed, the strip shows the chosen style as a finished line.

![Pointing at Triple sews the whole line three times; pointing at Bean sews each stitch three times](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/style-menu.png)

### Custom

Custom starts from the style you had, and gives each stitch its own count in a pattern that repeats along the line. Type it, for example `1 1 3 1 1 5`, or use the bars below:

- Each column is one stitch. Click or drag its bar to change its count. Counts are 1, 3, 5, 7 or 9, odd so that the needle always ends up at the next hole.
- **×** above a column removes that stitch.
- **+** at the end adds a stitch, and a **+** appears between two columns when you point there, to insert one. A pattern has 1 to 16 stitches.
- **…** folds the bars away.

![Custom, with its pattern typed and the bars below](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/style-custom.png)

Files and agents can also combine a pattern with Double or Triple. Such a line shows as Custom with a Passes row below it, so nothing about it is lost.

### On the canvas

Threads that share the same holes used to be drawn exactly on top of each other, so a triple stitch looked like a single one. They're now drawn side by side, each adding a quarter of a thread's width, and curve in to the needle holes. This also applies to Double and Triple. Only the drawing changes: the stitches themselves are still straight from hole to hole.

![A five-fold stitch zoomed in, in the Thread and Stitch Lines views](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/closer-curves.png)

## Also included

- **Ink/Stitch files**: their bean stitch repeats are imported, and show as Custom unless they match a named style. Ink/Stitch counts the extra repeats, so its `0 0 1` is `1 1 3` here. They're read only from files ZigZag hasn't saved yet, so designs already saved in ZigZag sew as they did. Repeats changed in Ink/Stitch after a design was saved in ZigZag aren't picked up.
- **Issues** warns when a running stitch puts more than 9 threads in the same holes.
- **Files, command line and agents**: `bean=1+1+3` in an object's id, and `bean_stitch` in `set_object`.
- Changelog, docs, the in-app guide and all translations are updated.

Existing designs sew exactly as before.

## Testing

- The core, editor and studio test suites pass, with new tests for the stitch order, the styles, patterns, patterns combined with passes, import, designs already saved, the warning, the menu, the text box, the bars and the drawing.
- The changed OpenGL shaders compile as GLSL 1.40 and ES 3.00, and the wgpu ones validate. The wgpu renderer hasn't been tried in the running app.
- Tried by hand on Windows with the OpenGL renderer. The light and dark themes and a short window were checked on Linux.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEyH56qoAf11MoF7Ku
