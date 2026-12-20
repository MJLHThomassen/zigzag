<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z36U6Ggi4B5nmqogDNjjsXs3)_

Follow-up to #158 and built on top of it, so its first commit is #158's. Merge #158 first and this PR's diff shrinks to the corner styles.

## What

Satin lines and satin borders get a **Corner** setting in the Stitch panel, under Brush. It sets how the satin turns a sharp corner of its line. The four choices use the names from Pulse / Tajima DG/ML:

| Corner | What it sews |
|---|---|
| **Auto** (default) | One column all the way round, with the stitches fanning round the inside. This is how ZigZag already sews corners. |
| **Hand sewn** | The column runs on past the corner, square, to the far side of the next column. The next column starts square against it and laps under it. |
| **Mitred** | Both columns end on the line from the inside of the corner to its outside point. The stitches stay square and meet on that diagonal. |
| **Capped** | Both columns end square where they meet on the inside. A small cap column with its point cut off covers the corner, and its stitches run across the corner's bisector. |

![Corner styles: preview and stitch lines](https://raw.githubusercontent.com/MJLHThomassen/zigzag/corner-styles-screenshots/corner-styles.png)

*Top: the stitch preview. Bottom: the same stitches drawn as lines. Each style is shown on an open line (blue) and a closed rectangle (red).*

## Details

- A corner is a turn of 45° to 150° in the line. Gentler bends and hairpins keep the Auto fan. So does a Tapered brush, because it thins toward the ends of the whole line, not each column.
- It works with Position (off-centre columns) and with closed lines and borders.
- Id token `corner=auto|hand|mitre|cap`, agent tool setting `satin_corner`, and a line in the in-app guide.
- The menu reuses the existing `Mitred` string (context `corners`), so it is already translated. The new strings are translated in all 15 languages.

## Tests

- New tests in `stitch::satin` check that each style places its rail ends at the expected points on an L. They also check that every corner of a closed square is turned, and that bends, hairpins and tapered brushes are left alone.
- `cargo test --lib satin` and `params` pass. In `cargo test --features gui --bin zigzag-studio`, 5 tests fail, and the same 5 fail on the base branch without this change: the 4 flyout tests where a "Stitch" label matches twice, and the Ukrainian pattern dialog fit test.
- Tested by hand in a desktop build on Windows.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZE6fJ3JeTJK1A77SLF
