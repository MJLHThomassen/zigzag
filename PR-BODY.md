<!-- claude-projects-attribution: {"github_login":"MJLHThomassenHadrian"} -->
_Requested by **Maarten Thomassen** · [project thread](https://claude.ai/code/project/chan_01ScLf4PmJuH1jUeVJXui9z3?thread=cmsg_01ScLf4PmJuH1jUeVJXui9z35GHF96HVu42JqWDJGyG33f)_

A satin can now be raised: one to three smaller satins are sewn under it, so it bulges. This is useful for the eyes, pupils, nose and mouth of a teddy bear. You draw the top shape as usual, and ZigZag makes the layers below it.

Turn it on with **Stitch › 3D Layers**, which starts with two layers. The settings only show up in the Stitch panel for satins that have it.

![3D Layers in the Stitch menu](https://raw.githubusercontent.com/MJLHThomassen/zigzag/3d-satin-screenshots/menu.png)

![The 3D layers settings in the Stitch panel, with the layers outlined on the canvas](https://raw.githubusercontent.com/MJLHThomassen/zigzag/3d-satin-screenshots/window.png)

## In the Stitch panel, once it's on

- **3D layers**: Off, 1, 2 or 3 layers under the satin, with a small picture of them from the side.
- **Step**: how big each layer is compared with the one above it, 50–85% (66% unless set).
- **Angle**: how far the layers slant from the satin's own stitches, 0–60° (45° unless set). They slant to one side and the other in turn, so at 45° they cross each other at about 90°. The satin on top keeps its own angle.
- **Show layer outlines**: draws the layers on the canvas while the satin is selected.

The layers follow the satin when it's moved, resized or reshaped, and they bend with a curved one. They are sewn smallest first, in the same thread and without extra trims. In a bend too tight for the full angle they slant less, so the whole bend is covered. A layer that would be under 1 mm wide is left out, and the panel says so. A satin so wide that it's sewn as a fill gets no layers, so the panel and the menu don't offer them there.

The hidden layers of an eye, a nose and a curved line (dark: the layer right under the top; orange: the one below it; gray: the satin itself):

![The hidden layers slant opposite ways and cross each other](https://raw.githubusercontent.com/MJLHThomassen/zigzag/3d-satin-screenshots/layers.png)

## Stitched out

This tester has 0, 1, 2 and 3 layers from left to right, at a step of 50, 66 and 85%:

![A stitched tester with noses and ovals, 0 to 3 layers across and three steps down](https://raw.githubusercontent.com/MJLHThomassen/zigzag/3d-satin-screenshots/test-stitch-out.jpg)

This was sewn before the layers were spaced further apart (see below), so the same design now comes out with less thread under it. The thicker bulges are hard to see in this photo. In person the effect is more visible. It also shows well on this teddy bear, which was made earlier with the same technique, before this feature existed:

![A teddy bear with raised satin eyes and nose](https://raw.githubusercontent.com/MJLHThomassen/zigzag/3d-satin-screenshots/teddy-bear.jpg)

The tester being sewn:

![An embroidery machine sewing the tester](https://raw.githubusercontent.com/MJLHThomassen/zigzag/3d-satin-screenshots/stitching.gif)

## Good to know

- Designs without 3D layers sew exactly as before.
- The hidden layers are sewn further apart than the satin on top, and more so with more layers. At the default settings, two layers no longer bring up "Thread piles up" on circles and ovals of 3 to 7 mm wide on standard, knit, plush and light woven fabric. The one exception found is a 7 mm circle on plush, which still has a small spot. More layers or a step near 85% can still bring it up.
- The Fix button on that note takes off one layer.
- In a file these are `pads=2`, `padstep=66` and `padangle=45`. For agents, `set_object` has `padding_layers`, `padding_step_percent` and `padding_angle`.
- The docs, the changelog and all translations are updated.

## Tests

The full test suite passes. New tests cover the size and place of the layers, how they cross, that bends of up to 150° have no bare spots, that no trims are added, the "Thread piles up" note at the default settings, the menu item, the Fix button and the panel.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_012kQqZJC4cCcfS2fZ54vQKV
