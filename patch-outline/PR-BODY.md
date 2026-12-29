Part of #173 (an outline around a selection, for patches). You asked there whether an existing tool could do more before adding a new one, so this adds two rows to Shape Around and no new command.

## The problem

Shape Around follows its objects exactly. Around a name and a picture some way apart, that gives separate pieces with a nick in every hollow, and a patch needs one calm edge.

## What it does

Two new rows in the **Stitch** panel, for shapes made by **Add Shape Around** and **Add Appliqué Around**:

- **Pieces: Separate | Joined.** Joined makes it one shape: the two nearest pieces are joined by a bridge, then the next nearest, until it's one. A bridge is half as wide as the narrower of the pieces it joins.
- **Smoothness, 0 to 100%.** How far the edge runs past the hollows between objects. 0% follows every nook, about 60% suits a patch, and 100% is straight from one outermost point to the next, like a rubber band.

**Distance** stays the least there is everywhere: the outermost sides keep it exactly, and only hollows are filled. With **Separate**, each piece is smoothed on its own. With **Inside: Cut out**, only the outer edge changes, so bridges stay filled.

Both start at Separate and 0%, so existing designs and new shapes are what they were. The shape still follows its objects, and for a patch's border you can give it an outline or sew it as an appliqué as before. A Background, and a drawn shape used as a Shape Around, have an edge of their own, so they don't have these rows.

In the file, the link gets `;joined;60` (or `;separate;60`) at its end, only where one of the two is set.

## Agents

`set_object` takes `around_joined` and `around_smoothness_pct`, `get_design` reports them, and the guide says where they are by hand.

## Speed

The shape is redrawn while the slider is dragged, so the hollows are worked out by rolling a wheel round the outline's points rather than by offsetting it out and back. Measured in the cloud with the trial profile, around stars of 10 points:

| Pieces | Joining them | Smoothing at 60% |
|---|---|---|
| 2 | 4 ms | 0.5 ms |
| 5 | 18 ms | 1.4 ms |
| 20 | 96 ms | 7 ms |
| 100 | 94 ms | 36 ms |

The last results are kept, so dragging Smoothness doesn't join the pieces again. Above 40 pieces, the bridges are plain bars, which are quicker.

One small fix along the way: with several of these shapes selected, changing the Gap no longer sets them all to the first one's Distance.

## Screenshots

![Three shapes: Separate at 0%, then Joined at 0%, 60% and 100%](https://raw.githubusercontent.com/MJLHThomassen/zigzag/8a029787530868bc7926f3e99a927508247faa44/patch-outline/01-pieces-and-smoothness.png)

![The Stitch panel with Pieces and Smoothness, in Thread view](https://raw.githubusercontent.com/MJLHThomassen/zigzag/8a029787530868bc7926f3e99a927508247faa44/patch-outline/02-stitch-panel-thread.png)

## Tests

- New: joining always gives one piece and only ever adds (rows, triangles, thin bars, far apart, a grid of 100), how wide a bridge is, more smoothness never fills less, the outermost sides stay put, saving, reopening, moving and unlinking, links that make no sense, the two rows clicked and dragged as one undo step each, and the agent settings.
- `cargo test --features gui` for the engine and the studio on Linux: 3,280 passed, none failed.
- Tried by hand on Windows. Not sewn on a machine yet.

The six new strings are translated in every language, not checked by native speakers.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZH5wydFzckDFJY3teU
