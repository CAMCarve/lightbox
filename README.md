# CAMCarve Lightbox Frame

A SolidCraft plugin that draws the boards of a lightbox frame laid flat on the sheet, with their
corner joints, up to six slots (for panels, or open channels) and optional add-ons. It models them in 3D, both as cut
and assembled, and writes the toolpaths into the design's routing job with its own routing
commands, so each is a toolpath like one made from the app's own form: drawn, timed, and editable
from the Routing tab.

It is a port of Mark's own **Lightbox Frame Creator** gadget (v5.0) for Vectric VCarve. It has
the same dialog fields, joints, starter sizes, checks, toolpath names
and report. It is built like CAMCarve Cabinet Door: Rust compiled to a WebAssembly component.

## Requirements

- A SolidCraft build with the Routing tab: [CAMCarve's routing branch of
  SolidCraft](https://github.com/CAMCarve/routing-solidcraft/tree/routing). No SolidCraft release
  has the `routing.*` commands yet; the plugin's minimum host version is set to the first one that
  does. No add-ons: the plugin drives the app's own `routing.*`
  commands.

## What a run makes

Every sketch and model feature is named `LF_…` and every toolpath `LF - …`. Running it again
deletes the last run's sketches, model and toolpaths first.

- **Sketches** on the material's top (XY, Z 0), one for each kind of cut:
  - `LF_Outlines`: each board's profile, including its tongues or fingers.
  - `LF_Slot1`–`LF_Slot6`: the slots — each a stopped dado, or running through the board's
    ends.
  - `LF_JointDado`, `LF_JointRabbet`: the joint pockets.
  - `LF_CableHole`, `LF_WallMount`, `LF_BackFasteners`, `LF_DividerDado`,
    `LF_MarqueeBulbs`: the add-ons.
  - `LF_PartLabels`: the board names, in the gadget's single-stroke font.
- **A 3D model**:
  - Each board is extruded down the material's thickness and its pockets are cut, as bodies
    `LF Left`, `LF Right`, `LF Top`, `LF Bottom`, `LF Back Panel`, `LF Shelf 1`… and
    `LF Marquee Face`.
  - With **Assemble the frame** on, each frame board is copied into its place beside the layout,
    and the panels are seated in their slots.
  - `inspect.interference` then checks the assembled frame. Any boards that overlap are listed in
    the reply (`overlaps`) and its warnings.
- **The job's material**: a design with no job gets one as big as the layout and its margins, as
  thick as the form's material, its corner at 0, 0. A design that has a job keeps it: the pieces are
  laid out from its corner, and its material grows only when they don't fit. When its thickness is
  not the form's, neither is changed and the reply says what that means for cutting the pieces out.
- **The tools**: the two Tool fields pick the design's routing tools (the ones the Routing tab
  holds); with None, the run adds the bits it owns, `LF_FinishBit` and `LF_RoughBit`, at the
  form's diameters, or edits them when the design already has them. When such a bit has no cutting data for the job's
  material, it takes the speeds and feeds of the starter tool (the Tool Database's *Starter tools*
  library) of the same kind and size, and the V angle of a V-bit; the reply says which. Data you
  set is never replaced. Change the bit's size on a later run and copied numbers give way to the new
  size's, if a starter tool has them; numbers you set stay, and the reply says to check them.
- **The material**: the **Material** field lists Routing's material database and starts on the job's
  material. Picking another one changes the job's material, for every toolpath in the design: the
  reply names the others it affects. Bits with no cutting data for the material are named in the
  form and in the reply, and G-code export refuses their toolpaths until the Tool Database has
  some. Another material's numbers are never used in their place.
- **The toolpaths**, in cutting order, each named with its depth, as the gadget named them, for
  example `LF - Slot 1 (Acrylic) (8.0 mm deep)`:
  1. The pockets: the slots, the joint pockets and each add-on.
  2. The labels, engraved.
  3. The boards cut free last, by a profile with tabs.

  With **Two-tool pocketing**, a roughing pocket leaves the finishing allowance and the finishing
  pocket follows it. The profile can be roughed the same way. The run computes them all in one
  go, as the gadget's one-shot toolpaths were.
- **The reply**, which carries the gadget's report:
  - The joint and how its ends terminate.
  - The machining on the receiving and inserting boards.
  - The cut list and the sheet check.
  - The sizes suggested, the ones you approved, and what was skipped or cut as it is.
  - The notes on the toolpaths and any warnings.

## Differences from the gadget

- **Pocketing.** The design's routing pocket takes one tool, so two-tool pocketing makes two
  toolpaths: roughing, then finishing.
- **Pocket width.** A pocket must be wider than its bit: the cut needs room for the bit. The
  gadget allowed one exactly as wide. The checks and suggestions use "wider than".
- **Bits that don't fit.** A pocket that the bit fits nowhere in is skipped with a note instead of
  failing the run. A groove too narrow or too shallow for the roughing bit is finished alone, as
  the gadget noted.
- **Cutting order.** The profile is cut after every pocket and engraving; the gadget cut it
  before the add-ons.
- **Sizes are cut as you enter them.** The gadget's yes/no prompts became **Suggested sizes**. It
  shows when a slot or the gap won't cut well, and the line under it says what would change.
  Nothing changes unless you pick **Use the suggested sizes**. If a size changes after that, the
  approval no longer counts. Cut as entered, a slot the bit can't make is skipped, and the reply's
  warnings say so.
- **Starters.** The starter presets are a dropdown. A starter fills in the sizes you haven't
  entered. Change any of them from there; a size you entered is never replaced.
- **Slot widths.** The acrylic slots start at 3.2 mm (0.13 in), not 3 mm (1/8 in), so a 1/8 in end
  mill can cut them.
- **Not ported:**
  - Saving and loading presets (SolidCraft keeps a dialog's last values).
  - The licence check.
  - The LED strip channel. Use a slot with its material set to **None (open channel)**: it is cut
    exactly as entered, with no panel. Leave **Through** off, so the channel doesn't show at the
    frame's ends. Scripts that still send the old `led_…` fields are refused.
- **Marquee face.** The marquee face is a board of its own, (iw + 2T) × (ih + 2T), cut from the
  sheet with the bulb holes through it. The gadget only drew the ring of holes.
- **Joints.** The corner joints are fixed so that every joint closes when assembled. The run's
  interference check now finds no overlaps and no gaps on any of them:
  - **Tongue & dado, mortise & tenon:** the groove is at the receiving board's very end, under the
    tongue. The tongue is thinned from the inside face, so it sits on the outer face. The joint
    shows on the frame's outside end.
  - **Box joint:** both boards are the length between the corners, with fingers running on to the
    corner.
  - **Rabbet:** the inserting boards are longer by twice the rabbet's depth (T − tt), so they seat
    in the rabbets.
  - **Half-lap:** a corner lap for boards on edge. The receiving board's back half and the
    inserting board's front half run on to the corner, cut by the profile, so there is no lap
    pocket. Corners can't be rounded with it, as with the box joint.
  - **Panel slots:** these run on through ends that reach the corner at full thickness: plain
    dado, box and half-lap.
- **Dogbone corner relief** (on by default). A round bit can't cut a square inside corner, so
  each inside corner that a square part seats in gets a dogbone:
  - where: the roots of the fingers, laps and tongues, and the corners of the dado, mortise and
    divider-dado pockets
  - shape: an arc 0.1 mm bigger than the bit, centred on the corner's bisector and reaching 0.2 mm
    past the corner, so the bit clears it even with the toolpath's step
  - size: from the end mill, either the design's routing tool or the form's bit

  Pocket edges on a board's edge or end run past it by the bit's radius plus 0.25 mm, so no
  fillet of wood is left there either. This covers the open end of a dado, the panel slots' ends —
  stopped, or running out past the board's ends — and the back of a divider dado. The box joint
  needs fingers at least 2√2 × (bit radius + 0.1) wide. Any corner too tight for a dogbone is left
  as it is, and the reply's warnings say so.

## Building

```sh
python3 -I tools/manifest.py plugin.json   # after editing the dialog's fields
cargo test
cargo clippy --all-targets -- -D warnings
tools/package.sh                           # dist/lightbox and dist/lightbox.zip
solidcraft-cli plugin check dist/lightbox
solidcraft-cli plugin test dist/lightbox.zip
```

## License

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). `wit/plugin.wit` is SolidCraft's
plugin interface, copyright the SolidCraft maintainers, used under the same licence.
