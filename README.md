# CAMCarve Lightbox Frame

A SolidCraft plugin that draws the boards of a lightbox frame laid flat on the sheet, with their
corner joints, up to three panel slots and optional add-ons. It models them in 3D, both as cut
and assembled, and writes the toolpaths into the design's routing job with its own routing
commands, so each is a toolpath like one made from the app's own form: drawn, timed, and editable
from the Routing tab.

It is a port of Mark's own **Lightbox Frame Creator** gadget (v5.0) for Vectric VCarve. It has
the same dialog fields, joints, starter sizes, checks, pre-flight auto-correction, toolpath names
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
  - `LF_Slot1`–`LF_Slot3`: the panel slots.
  - `LF_JointDado`, `LF_JointRabbet`: the joint pockets.
  - `LF_LEDDado`, `LF_CableHole`, `LF_WallMount`, `LF_BackFasteners`, `LF_DividerDado`,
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
- **The job's material**: big enough for the layout and its margins — never made smaller than the
  job already holds — with the material's thickness and its corner at 0, 0.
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
  - The auto-corrections applied, skipped or kept.
  - The notes on the toolpaths and any warnings.

## Differences from the gadget

- **Pocketing.** The design's routing pocket takes one tool, so two-tool pocketing makes two
  toolpaths: roughing, then finishing.
- **Pocket width.** A pocket must be wider than its bit: the cut needs room for the bit. The
  gadget allowed one exactly as wide. The checks and auto-correct use "wider than".
- **Bits that don't fit.** A pocket that the bit fits nowhere in is skipped with a note instead of
  failing the run. A groove too narrow or too shallow for the roughing bit is finished alone, as
  the gadget noted.
- **Cutting order.** The profile is cut after every pocket and engraving; the gadget cut it
  before the add-ons.
- **Auto-correct.** The yes/no prompts became the **Auto-correct fixable sizes** checkbox. The
  reply lists each fix.
- **Starters.** The starter presets are a dropdown. A starter holds its fields while it is
  picked; pick Custom to change them from there.
- **Not ported:**
  - Saving and loading presets (SolidCraft keeps a dialog's last values).
  - The licence check.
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
- **LED lighting.** The LED channel became an LED strip dado in the inside face of all four boards:
  - size: 1/2" wide × 3/16" deep by default
  - position: by default it starts 1/2" in front of where the back plate's dado starts (the back
    plate is the plywood slot nearest the back). A 1/4" dado 1/4" from the back puts it at 3/4". You can also pick a slot, or give a setback from the back face as the gadget
    did.
  - stopped at both ends (on by default): it runs only along the opening's edge and stops at the
    inside corners, where the mating boards cover its ends, so it shows on no outside face
  - checks: it must fit in the frame's depth and leave the minimum web to every slot
- **Dogbone corner relief** (on by default). A round bit can't cut a square inside corner, so
  each inside corner that a square part seats in gets a dogbone:
  - where: the roots of the fingers, laps and tongues, and the corners of the dado, mortise and
    divider-dado pockets
  - shape: an arc 0.1 mm bigger than the bit, centred on the corner's bisector and reaching 0.2 mm
    past the corner, so the bit clears it even with the toolpath's step
  - size: from the end mill, either the design's routing tool or the form's bit

  Pocket edges on a board's edge or end run past it by the bit's radius plus 0.25 mm, so no
  fillet of wood is left there either. This covers the open end of a dado, the ends of the panel
  slots and the LED channel, and the back of a divider dado. The box joint needs fingers at least
  2√2 × (bit radius + 0.1) wide. Any corner too tight for a dogbone is left as it is, and the
  reply's warnings say so.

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
