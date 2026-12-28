<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3HREtNKyPPfvqsjcpteGUDT)_

Blanket can now be sewn as a V stitch as well as an E stitch, and both have the settings PE-Design offers for them. The V stitch as a kind of Blanket is what we agreed in #173.

![A V stitch Blanket with its prongs outside the shape](https://raw.githubusercontent.com/MJLHThomassen/zigzag/7620a49d4e153f9311760350c06bde6e755379e8/v-stitch.png)

![An E stitch Blanket along an open line, with the run and the prongs sewn three times](https://raw.githubusercontent.com/MJLHThomassen/zigzag/7620a49d4e153f9311760350c06bde6e755379e8/e-stitch.png)

### What's new in the Stitch panel

- **Stitch**: E stitch (as before) or V stitch.
- **Prong side**: Inside or Outside for a closed shape. An open line has no inside, so it shows Normal and Flipped.
- **Run passes** (1×, 3×, 5×): sews each stitch along the line that many times before the next one, like a bean stitch. A V stitch's Vs are repeated too.
- **Stroke passes** (1×, 2×, 3×): how often each prong is sewn, in and back. E stitch only.
- **Stitch length** (advanced): the length of the stitches along the line, and how wide a V is at the line.
- **Spacing** now goes up to 10 mm.

The settings are saved in the object's id (`prongs=v`, `prongside=outside`, `passes=3`, `strokes=3`, `pitch=2`) and agents can set them too. The new texts are translated into all 16 languages by the agent; no native speaker has checked them.

### Existing designs

Existing Blanket objects stay an E stitch and sew the same when none of the new settings are used, with one exception. On some outlines ZigZag picked the wrong side for the prongs, because it only tested one point and that point could land on a corner. It now tests several points, so those outlines get their prongs on the right side. Appliqué covers use the same check.

### How I checked it

- `cargo test --features gui` passes. New tests cover filled shapes, closed outlines, and short and bent open lines, and check the order of the stitches with 3 and 5 passes.
- Maarten tried it in the app on Windows.
- It hasn't been sewn on a machine, and I didn't time it on a large design.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZJ9nRoT3o9KMZsuk68
