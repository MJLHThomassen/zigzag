🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZJ2D2JeZCxBCJogrL8

First of three stacked PRs for #170 (this one, then the appliqué material step, then Add Appliqué Around…).

## What it does

An appliqué's cover and tack-down are now choices in the Stitch panel's appliqué rows, as in PE-Design's Applique Wizard:

- **Cover stitch:** Satin (as before), E stitch or V stitch. E and V get **Reach** and **Spacing** rows; Satin keeps Cover, Position, Density and Underlay.
- **Tack-down** (Satin cover only): Off, Zigzag (as before), E stitch, V stitch or Run. Run is sewn 1 mm inside the edge so it always catches the piece.
- E and V covers hold the piece down themselves, so with them there's no tack-down step and one stop fewer. Off also drops the tack-down and its stop.

Ids gain `cover=e|v` and `tack=off|e|v|run`. With neither set an appliqué sews exactly as before.

**Break Apart Appliqué** and **Sew Appliqué Steps Together** follow the steps that are actually sewn. An appliqué without a tack-down breaks into two objects, placement and cover, with one stop. Sewn together with ones that do have a tack-down, the stops come out right for the mix. Agents get `applique_cover` and `applique_tack` on `set_object`, and `get_design` lists each appliqué's steps.

![Cover and tack-down rows](https://raw.githubusercontent.com/MJLHThomassen/zigzag/c80e1ffd2faabea48af3361eb77f96169979d579/applique/prs/1-cover-and-tack-panel.png)

The four tack-downs, each sewn alone (Zigzag, E, V, Run):

![Tack-downs](https://raw.githubusercontent.com/MJLHThomassen/zigzag/c80e1ffd2faabea48af3361eb77f96169979d579/applique/prs/1-tack-downs.png)

(Screenshots are from the full stack, so the Steps row from the next PR shows too.)

## Tests

- `design::tests::an_applique_is_sewn_with_the_tack_down_and_cover_asked_for`: groups and stops for every tack and cover, how far the prongs reach, the V's feet staying on the edge at corners, and ids round-tripping.
- `document::applique::tests::an_applique_without_a_tack_down_breaks_into_two_steps`: E cover and tack Off break into two steps that sew stitch for stitch as before, also after saving and reading back.
- `document::applique::tests::appliques_with_and_without_tack_downs_are_sewn_together`: Sew Together (All Fabric at Once and One Piece at a Time) with a mix, including where the machine stops.
- Existing designs sew unchanged: all the existing appliqué tests pass untouched, including `an_applique_broken_apart_sews_as_it_did_in_three_objects`.
- Translations for every new string in all 15 languages.

`cargo test --features gui --workspace`: everything passes except 5 tests that already fail on main (4 dock flyout tests and `language::fits::the_pattern_dialogs_buttons_keep_apart`).

Part of #170.
