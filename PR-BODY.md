<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z359dWtgLpeZuWHdpaaCbuNQ)_

Resizing a shape with the Select tool now snaps to guides and to the grid, and the selection box sits right on the shape's edges, so it lines up with what they snapped to.

| Before | After |
|---|---|
| ![The corner stops between grid lines, and the box is drawn outside the shape](https://raw.githubusercontent.com/MJLHThomassen/zigzag/4c4edcb8f8b969308434bd97e7c3b8eb786811a2/before.png) | ![The corner lands on a grid crossing, and the box is on the shape's edges](https://raw.githubusercontent.com/MJLHThomassen/zigzag/4c4edcb8f8b969308434bd97e7c3b8eb786811a2/after.png) |

Both pictures show the same corner being dragged with the grid on.

### Snapping

- **Grid:** resizing never looked at it. It now does while the grid shows and **View › Snap to Grid** is on.
- **Guides:** a side handle could be caught by a guide it can't reach, such as a level one near the right side's handle. With Shift or the proportions locked, the snapped position was thrown away again.
- The order is the one drawn points use: guides, then the grid if it's on, else other objects and the hoop. So with the grid on, resizing no longer snaps to other objects or the hoop.

Moving a whole shape is unchanged: it still doesn't snap to the grid.

### Selection box

- It was drawn 4 points outside the shape, so it sat beside the grid line the edge was on.
- On a small shape, the handles reach less far into the box, which leaves the middle free to move it by.
- A shape just held with the Brush or Pencil keeps the gap. Its points show at the same time and would cover the handles.

### How it was checked

- New tests drag the handles with the mouse for guides, the grid, kept proportions, Snap to Grid off and a small box. The studio and editor tests pass on Linux.
- Tried by hand on Windows. The gap for Brush and Pencil shapes was put back after that, and is covered by an existing test.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZJLWMnZbDsPAZ1BdQ8
