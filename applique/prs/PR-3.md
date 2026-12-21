🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZJ2D2JeZCxBCJogrL8

Third of three stacked PRs for #170. **Depends on #PR2** (and so #PR1).

## What it does

**Stitch › Appliqué › Add Appliqué Around…** keeps the selected design and adds one appliqué piece under it. This is PE-Design's "Add" output; turning a shape into the appliqué, as ZigZag does today, is its "Replace".

- A small window asks for the **Distance** (3 mm by default, 0.5 to 30 mm).
- The piece is the selected objects' outline together, grown by that distance with rounded corners and with its holes filled, so it's one patch of fabric.
- It's sewn just before the first selected object, in its thread colour, named "… patch", and is selected afterwards, so its cover, tack-down and steps can be set straight away. One undo step.
- Agents get an `add_applique_around` tool with `objects` and `distance_mm`.

![Add Appliqué Around window](https://raw.githubusercontent.com/MJLHThomassen/zigzag/c80e1ffd2faabea48af3361eb77f96169979d579/applique/prs/3-add-around-dialog.png)

![The piece added around a star](https://raw.githubusercontent.com/MJLHThomassen/zigzag/c80e1ffd2faabea48af3361eb77f96169979d579/applique/prs/3-add-around-result.png)

## Tests

- `document::applique::tests::an_applique_added_around_a_design_is_one_solid_piece_sewn_before_it`: one outline with no holes, 3 mm out on every side, sewn before the design, and the design unchanged. Nothing is made with no selection or a distance of 0.
- `applique_steps::tests::add_applique_around_from_the_menu_puts_a_piece_under_the_design`: menu, window, OK, selection and undo, plus the agent tool and its range check.
- The remote agent allowlist count goes up by one for the new tool.
- Translations in all 15 languages.

Same full-suite result as #PR1.

Part of #170. Exporting the appliqué material outline for a cutting machine stays a separate follow-up, as agreed in #170.
