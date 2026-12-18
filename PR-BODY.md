<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z3QAtBcFJtyroyAhgTAmXibg)_

**Bug fix:** the couching stitch path didn't match how Brother sews couching.

## The bug

ZigZag finished each couching triangle at its tip. Then it stitched down onto the line where the next triangle's base crosses it, and only after that went up to the next tip. On curves, the run between triangles also had extra points along the line.

Brother's own couching stitch goes from the tip of one triangle **straight to the tip of the next**. Extra needle points between tips can let the couched yarn bunch up under the foot and jam the machine.

## The fix

- After each triangle, ZigZag now makes one straight stitch from its tip to the next triangle's tip. There's no needle point at the next base, and no points in between, even on curves.
- The running stitch before the first triangle and after the last one is unchanged.
- Tests: `from_point_to_point_in_one_stitch` is new, and `it_follows_a_curve_and_closes` now also checks that nothing lies between two tips on a curve. `no_stitch_is_longer_than_a_lead` is now `no_stitch_is_longer_than_a_lead_or_a_pitch`, because the tip-to-tip stitch is one pitch long. All library tests pass.

![Couching path before and after](https://raw.githubusercontent.com/MJLHThomassen/zigzag/couching-path-screenshots/couching-before-after.png)

## Testing

Tested on an actual Brother machine.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZFMdyxAgkxuyCXdu1M
