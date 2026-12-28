<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z396NtSUJZepwsWs8F2whx45)_

Drawing a heart, a moon or a rabbit meant tracing one or building it with the Pen. This adds 24 ready-made shapes to the Shapes tool, as PE-Design and other embroidery programs have.

**Where they are**

Hold or right-click the Shapes button: the five tools are as they were, with a grid of the new shapes under them.

![The Shapes button's flyout with the grid of shapes](https://raw.githubusercontent.com/MJLHThomassen/zigzag/more-shapes-screenshots/more-shapes/shapes-menu.png)

The bar at the top of the canvas has one more button at its end. It shows the shape last picked and opens the same grid.

![The same grid under the bar at the top of the canvas](https://raw.githubusercontent.com/MJLHThomassen/zigzag/more-shapes-screenshots/more-shapes/bar-grid.png)

**How they work**

- They're drawn as a rectangle is: drag from a corner, Option/Alt from the center, or click to type a width and height. Shift keeps the shape's own proportions.
- They come in as ordinary filled paths, so points, stitch types and everything else work on them as on any path.
- The torn-off Shapes toolbar has the grid too. Lessons can pick a shape by name ("Heart"), and the agent's guide lists them.
- Triangles, pentagons, stars and the like aren't in the grid, since Polygon and Star already make them.

The outlines were drawn for this change. They're in `src/editor/tools/presets.rs` as SVG path data, so adding another takes an enum entry, its name and its path.

**Tests**

New tests check that each outline is closed, fills its box and has a complete icon, and that shapes can be picked from the flyout, the bar and a lesson. The full test suite passes on Linux. Maarten tried a build on Windows. Not sewn on a machine, and not run on a Mac. The new names are translated in every language file by Claude and could use a native speaker's look.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZDhcTq1izkenBrEPiR
