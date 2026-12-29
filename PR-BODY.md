<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z396NtSUJZepwsWs8F2whx45)_

Closes #224.

**Window › Library** opens a new panel with shapes to keep between designs. It's hidden until you open it, also in saved layouts.

- **Place:** drag a shape onto the canvas, or double-click it. It lands like a shape just drawn. With **Outline** chosen it's a line, so satin follows the edge and doesn't fill the shape.
- **Keep your own:** **Object › Add to Library** saves the outline of what's selected, with its original curves and without thread or stitch settings. You can rename it, put it in folders, search for it and delete it.
- **Starter set:** 69 shapes in 7 folders: hearts, flowers, animals, badges for appliqué, the pieces of a jigsaw puzzle and more. Most are from Phosphor Icons (MIT, added to `NOTICE`). The badges, puzzle pieces, duck and Folk Heart are our own drawings.
- **Patterns:** the built-in patterns are in the library too, and the Pattern menu lists the same library with a search field. A shape chosen there is also saved in the design. Create Pattern… keeps its pattern in the library as well.
- **Agents:** `list_library`, `add_from_library`, `save_to_library` and `edit_library`.

Your shapes are saved in `shapes.json` in the settings folder. They aren't synced between computers.

![The Library panel with a solid heart and a tulip outline in satin](https://raw.githubusercontent.com/MJLHThomassen/zigzag/shape-library-screenshots/library-panel.png)

![The menu of a shape of your own](https://raw.githubusercontent.com/MJLHThomassen/zigzag/shape-library-screenshots/library-own-shape.png)

![The Pattern menu with the library's shapes and patterns](https://raw.githubusercontent.com/MJLHThomassen/zigzag/shape-library-screenshots/library-pattern-menu.png)

**Checked:** `cargo test --locked --features gui,connect-direct --no-fail-fast` passes on Linux, and I tried the app on Windows. All 69 shapes were sewn as a satin outline in ZigZag's stitch check without thread piling up. Nothing was sewn on a machine.

---

## Questions for you

I have a first version of the library working, with the starter shapes and the existing patterns in one list. Trying it out raised a few questions:

1. **Shapes don't stitch well as motifs.** The existing patterns are drawn as one line that runs from one copy into the next. A shape's outline ends where it started, so a straight stitch runs through it to reach the next copy (see the picture).
2. **Solid / Outline makes no sense for patterns.** They are line drawings, so they are always "outline".
3. **The library makes no distinction between the two.** Should we address this? I could mark each item as a shape or a pattern, only offer Solid / Outline for shapes, and list the patterns first in the Pattern menu.
4. **Create Pattern… and Add to Library basically do the same thing.** I propose renaming Create Pattern… to Add to Library and removing the new Add to Library. Patterns used in a design would still be saved in that design too.

What do you think?

![The Hearts pattern and the Heart shape, both sewn as a motif](https://raw.githubusercontent.com/MJLHThomassen/zigzag/shape-library-screenshots/motif-pattern-vs-shape.png)

🤖 Generated with [Claude Code](https://claude.com/claude-code)
