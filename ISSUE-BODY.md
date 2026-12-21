Two quilting features that ZigZag doesn't have yet, and that other embroidery software (PE-Design, Hatch, mySewnet, Brother's machines) does:

- **Echo quilting:** lines that repeat the outline of a motif at a set distance, a few rings or out to the hoop edge.
- **Hoop fill:** a pattern (stipple, crosshatch, a motif) over the whole hoop, except where the design is.

Both fill the hoop and step around the objects already there. Nothing in ZigZag works that way today: every fill fills its own shape. Today you can get close by hand (hoop-sized rectangle, Minus Front, Meander fill), but it goes stale as soon as the design moves.

I'd like to discuss the UX before building anything.

## Proposal: one live "Hoop Fill" object

An object pinned to the hoop. Its shape is the sewing field, minus an edge margin, minus every object grown by a gap, and it's worked out again whenever the design or the hoop changes. Its **Pattern** is Echo, Stipple (Meander), Crosshatch or Pattern Fill. When the Hoop Fill is selected, the Stitch panel's row of stitch types is replaced by these four patterns and their settings, so it is edited like any other object.

![Hoop Fill set to Echo, with its settings in the Stitch panel](https://raw.githubusercontent.com/MJLHThomassen/zigzag/2a197cac8ce31325be71a61b9a47e5dc8f1248d3/proto-echo.png)

![The same object set to Stipple](https://raw.githubusercontent.com/MJLHThomassen/zigzag/2a197cac8ce31325be71a61b9a47e5dc8f1248d3/proto-stipple.png)

Settings, mostly taken from PE-Design 11's Background Fill wizard and Hatch's Quilting Background:

- Gap from design, Edge margin (keeps the needle clear of the frame)
- Echo: rings (a count, or to the hoop edge); at the edge, clip rings or keep only whole rings; sew as one line (no trim per ring) or separate rings
- Holes in the design: leave empty or fill
- Passes (single or triple), Sew before or after the design
- Stitch count and time shown in the status bar

### Two ways in

Both in a new **Stitch › Quilting** submenu, next to Appliqué, and in the right-click menu.

**Stitch › Quilting › Echo Around Selection**: a few rings around the selected objects, which can be dragged out to the hoop edge.

![Flow: echo around a selection](https://raw.githubusercontent.com/MJLHThomassen/zigzag/2a197cac8ce31325be71a61b9a47e5dc8f1248d3/echo.png)

**Stitch › Quilting › Fill Hoop › Stipple / Echo / Crosshatch / Pattern**: fills the hoop around the whole design and follows it when things move or the hoop changes.

![Flow: fill the hoop](https://raw.githubusercontent.com/MJLHThomassen/zigzag/2a197cac8ce31325be71a61b9a47e5dc8f1248d3/hoop.png)

### Alternatives considered

- **A wizard that makes ordinary shapes** (as PE-Design and Hatch do): small change, but the result goes stale and must be made again after each edit.
- **Echo as an effect per object** (like Add Outline): handy for one motif, but it doesn't give a hoop fill, and rings of neighbouring objects cross.

## Open questions

1. Where do the pattern buttons live: in the Stitch panel while the Hoop Fill is selected (proposed), or in a new Quilting panel that switches it on for the whole hoop with nothing selected?

   ![Stitch panel or a Quilting panel of its own](https://raw.githubusercontent.com/MJLHThomassen/zigzag/2a197cac8ce31325be71a61b9a47e5dc8f1248d3/panel.png)

1. Name: Hoop Fill, Background Fill or Quilting Background?
2. Default sew order: after the design, or before it to hold the quilt layers first?
3. Engine: a new stitch kind on a special shape, or a new geometry the planner works out from the other objects?
4. One per design to start, or several?
5. Later: let a drawn shape (a quilt block smaller than the hoop) be the boundary instead of the hoop?

The screenshots are mock-ups, not a build. The full proposal, with a clickable mock-up and the research, is on a design canvas I can share.
