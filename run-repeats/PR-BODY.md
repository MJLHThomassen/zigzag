<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3KKFdUHrjXwVTxVYx1A5b6x)_

Adds **Bean stitch** to running stitch. Passes sews the whole line and then goes back over it. Bean stitch repeats each stitch (forward, back, forward) before moving on to the next one.

![A heart sewn with the pattern 1 1 3 1 1 5, with the pattern typed in the panel at the right](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/window-folded.png)

## How it works

The **Bean stitch** row is under **Passes** in a Run's Stitch panel: **Off**, **3×**, **5×** or **Pattern**. It multiplies with Passes, so Double with 3× puts six threads in each stitch.

### Patterns

**Pattern** gives each stitch its own count and repeats the pattern along the line. It shows a text box for the numbers: `1 1 3 1 1 5` is two single stitches, a triple, two singles, a five-fold stitch, and then the same again. Counts are 1, 3, 5, 7 or 9, odd so that the needle always ends up at the next hole. Anything else turns red with a short explanation, and the last valid pattern stays.

![The pattern's text box, its editor opened, and a number that can't be sewn](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/pattern-field.png)

The **…** button beside the box opens a visual editor, closed by default, like satin's options:

- Each column is one stitch. Click or drag its bar to change its count.
- **×** above a column removes that stitch.
- **+** at the end adds a stitch, and a **+** appears between two columns when you point there, to insert one. A pattern has 1 to 16 stitches.
- The preview shows the pattern as it's sewn, the repeat in a lighter color, and how long one round of it is.

### On the canvas

Threads that share the same holes used to be drawn exactly on top of each other, so a triple stitch looked like a single one. They're now drawn side by side, each adding a quarter of a thread's width, and curve in to the needle holes. This also applies to Double and Triple passes. Only the drawing changes: the stitches themselves are still straight from hole to hole.

![A five-fold stitch zoomed in, in the Thread and Stitch Lines views](https://raw.githubusercontent.com/MJLHThomassen/zigzag/run-repeats-screenshots/run-repeats/closer-curves.png)

## Also included

- **Ink/Stitch files**: their bean stitch repeats are imported. Ink/Stitch counts the extra repeats, so its `0 0 1` is `1 1 3` here. They're read only from files ZigZag hasn't saved yet, so designs already saved in ZigZag sew as they did. Repeats changed in Ink/Stitch after a design was saved in ZigZag aren't picked up.
- **Issues** warns when a running stitch puts more than 9 threads in the same holes.
- **Files, command line and agents**: `bean=1+1+3` in an object's id, and `bean_stitch` in `set_object`.
- Changelog, docs, the in-app guide and all translations are updated.

Designs that don't use Bean stitch sew exactly as before.

## Testing

- The core, editor and studio test suites pass, with new tests for the stitch order, patterns, Passes combined with Bean stitch, import, designs already saved, the warning, the text box, the pattern editor and the drawing.
- The changed OpenGL shaders compile as GLSL 1.40 and ES 3.00, and the wgpu ones validate. The wgpu renderer hasn't been tried in the running app.
- Tried by hand on Windows with the OpenGL renderer.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEyH56qoAf11MoF7Ku
