<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z32VUwuytSr577G4eRNVBSR1)_

Closes #156

## What was wrong

A satin line is sewn between two rails, which are its line moved to either side. On the inside of a sharp corner, the moved points on each side of the corner overshoot each other. The rail then runs back on itself in a small loop, and every stitch in that loop lands in the same place, so thread piles up. Only at Position 0% or 100% did the inside turn cleanly, because there one rail is the line itself.

## The fix

`brush_rails` (`src/stitch/satin.rs`) now takes those loops out of each rail. Every point of a loop moves to where the rail crosses itself. The inside of the corner turns at one point whatever the Position is, and Position only moves the column off the line. Each rail keeps the same number of points, so the stitches still pair up across the column.

The appliqué cover and tack-down build their rails the same way, so they get the fix too. On a test star the "Thread piles up" warning went from 13–30 mm² to none at Positions 25% and 75%. At 50% a 1.25 mm² spot is left at the star's thin 36° point, which is normal for a point that narrow.

The search for loops reaches 6 column widths along the line. That covers corners up to about 160°, and it stays short of a line that really crosses itself.

## Screenshots

Satin line at Position 50%, zoomed in on a corner:

![Satin corner before and after](https://raw.githubusercontent.com/MJLHThomassen/zigzag/satin-corners-screenshots/corner-before-after.png)

Appliqué star, an inside corner at 75% and the top point at 50%:

![Appliqué corners before and after](https://raw.githubusercontent.com/MJLHThomassen/zigzag/satin-corners-screenshots/applique-before-after.png)

## Tests

- New: `rails_turn_the_inside_of_a_corner_without_looping_wherever_the_column_sits` (open V corners in both directions at 0–100%, and a closed square including its start corner) and `untangled_inside_of_a_corner_meets_where_its_sides_cross`. Both fail without the fix.
- `cargo test --workspace`: 1,073 passed, 0 failed.
- Tested in the app on Windows.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZFNDhkZDxNr14W413b
