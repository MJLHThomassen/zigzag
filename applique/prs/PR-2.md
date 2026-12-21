🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZJ2D2JeZCxBCJogrL8

Second of three stacked PRs for #170. **Depends on #PR1**: review that first, since this branch includes its commit.

## What it does

A **Steps** row in the appliqué's Stitch panel has two new boxes:

- **Appliqué material:** a new optional first step, as in PE-Design. The machine sews the shape's outline on the appliqué fabric, then stops. You take the fabric out and cut the piece on that line, so it fits the placement line exactly. The outline is the placement line's own shape.
- **Placement line twice:** the placement line is sewn there and back, so it's easier to see.

Ids gain `material=1` and `place2=1`. Both are off by default, so existing designs sew as before.

**Break Apart Appliqué** makes the material outline a step of its own (`step=material`, named "… material"), with a stop after it. **Sew Appliqué Steps Together** sews every piece's outline first, with a stop after **each** one, because each piece is cut from its own fabric and outlines can overlap. Then it sews every placement line and so on, as before. Agents get `applique_material` and `applique_place_twice` on `set_object`.

Broken apart, with a stop after each step but the last:

![Appliqué material, broken apart](https://raw.githubusercontent.com/MJLHThomassen/zigzag/c80e1ffd2faabea48af3361eb77f96169979d579/applique/prs/2-material-broken-apart.png)

## Tests

- `design::tests::an_applique_material_outline_is_sewn_first_with_a_stop_after_it`: the step order and stops with and without a tack-down, the outline matching the placement line, the placement line sewn twice, a broken-apart material step on its own, and ids round-tripping. A plain word "material" in a name stays a name.
- `document::applique::tests::an_applique_material_step_is_broken_apart_and_sewn_together_with_a_stop_each`: Break Apart gives four steps with the right names and stops, sewing stitch for stitch as before (also after saving and reading back). Sew Together gives every outline with its own stop, then the rest, including when only one piece has an outline.
- Translations in all 15 languages.

Same full-suite result as #PR1 (only the 5 tests that already fail on main).

Part of #170.
