<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3EXM28HHi8GFA58njLa45de)_

**Add Shape Around** and **Add Appliqué Around** now treat a ripple between two lines as one solid object. In 0.1.29 they went around each of the two lines, so the rippled area between them was left out.

![Add Shape Around and Add Appliqué Around on the same ripple, in 0.1.29 and with this change](https://raw.githubusercontent.com/MJLHThomassen/zigzag/c93dd9f8e9319a5d95bdf301fd6575826c4533a1/ripple-before-after.png)

## What changed

- The outline is taken from the area the ripple's rows are sewn over, not from its two lines. This also holds where the lines cross or one bends far more than the other.
- **Use as Shape Around** and the **Background** use the same outline, so they now cut out the whole ripple too.
- A linked shape is drawn again when the object it follows changes between Ripple and another stitch type.

In existing designs, a shape still linked to a ripple is redrawn around the whole ripple. Unlinked shapes stay as they are.

## How I checked it

- New tests cover lines that are straight, drawn in opposite directions, curved, crossing, and unevenly bent. Every row has to be inside one solid piece, at the set distance from its edge. Another test covers **Cut out**.
- `cargo test --features gui` passes.
- The pictures use the same ripple and settings before and after. I haven't done a sew-out.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZEGW9H8eCgJ4R9iUv1
