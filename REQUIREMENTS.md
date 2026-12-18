# CAMCarve Lightbox Frame: requirements

Written 2026-12-10. Source: the publicly listed features of a commercial gadget with a similar
purpose (product page and version history), restated in our own words, plus our own additions,
marked *(ours)*. The plugin itself is a port of Mark's gadget; see the README.

**Status (port-gadget branch):** the plugin is built.
- Done: F, J, P, T, U, S1, S2 (the assembled model and its interference check), S4 and S6 (the
  toolpaths run through the design's own `routing.*` commands; Carvepath is no longer needed).
- Not done: S3 (presets beyond the starters), and the joint findings in the PR.

## 1. Purpose

Generate the four boards of a rectangular lightbox frame, laid flat on the sheet, with matching
joinery on both boards at each corner. The frame holds up to six panels (for example a
diffuser, artwork and a back). Optionally, make the toolpaths in the design's routing job.

## 2. Frame

- **F1** The user sets the inner opening (width × height), the frame depth (the board width),
  the material thickness, and the gap between parts on the sheet.
- **F2** It makes 4 boards: 2 *receiving* boards that run the full outer length and carry the
  seats, and 2 *inserting* boards that fit between them. The user chooses which pair receives
  (top/bottom or sides).
- **F3** Every board is cut flat from one side, in one setup. Features inside the board are
  machined from the inside (top) face.
- **F4** Tongues, fingers and tenons are part of the board's outline and cut by the profile
  pass. Where they need to be thinner than the board, a face pocket thins them.

## 3. Corner joints (one per frame, applied to all 4 corners)

- **J1** Butt: no joinery.
- **J2** Rabbet: an L-shaped seat on the receiving end.
- **J3** Through dado: a full-width slot that takes the whole end of the mating board.
- **J4** Stopped dado: stops short of the front (lit) face.
- **J5** Through tongue and groove.
- **J6** Half-blind tongue and groove: stopped at the front face.
- **J7** Blind tongue and groove: hidden on both faces.
- **J8** Box/finger joint: interlocking fingers on both ends.
- **J9** Half-lap: half the thickness removed from each end.
- **J10** Mortise and tenon: a local tenon into a mortise pocket.
- **J11** Each joint's sizes (engagement depth, tongue thickness, finger count or width, tenon
  size) are settable, with defaults that scale from the material thickness.
- **J12** *(ours)* Each joint allows for the bit's radius (inside corners dog-boned or
  relieved), so parts cut with a round bit actually fit.

## 4. Panel slots

- **P1** Up to 6 slots, each turned on or off on its own.
- **P2** Each slot has a width (the panel's thickness plus clearance), a depth, and a setback
  from the back face.
- **P3** Each slot has a material type, acrylic or plywood, and each type has its own default
  clearance and depth. *(ours)* Or **None**: an open channel, for an LED strip or wires. It is cut
  as entered, and has no panel in the model or the cut list.
- **P4** *(ours)* A slot is a stopped dado by default: it leaves at least the minimum web of wood
  at each board's ends, its tongues and fingers included, so it never runs through to a
  workpiece's end. Each slot can instead be turned **through**: its groove then runs out past both
  ends of the board, through any fingers or tongues in its band. A through slot's depth must leave
  the board whole: at the material's thickness it would cut the board in two.
- **P5** It checks that slots don't overlap each other or the joint, leave enough wall between
  them, and that the boards are long enough for a stopped slot. With stopped slots, a full-size
  panel's corners can reach past a slot's end into the board: the model draws the panel with its
  corners bitten clear of that wood, and the cut list gives every bite's size and place, so the
  panel is cut to fit as drawn. A through slot's ends are open — no wood is left at them — so its
  panel needs no bites.

## 5. Optional add-ons (each off by default; each drawn and toolpathed separately)

- **A1** ~~LED strip channel: a full-length groove inside the frame.~~ Removed: a slot with
  the material None (P3) is that channel, stopped short of the frame's ends unless it is turned
  through (P4).
- **A2** Cable pass-through hole: the user picks the board and its position.
- **A3** Wall mounting: round holes or keyhole slots, on a chosen board and position.
- **A4** Removable back panel: its fit, fixed with screws or magnets (matching holes or
  pockets).
- **A5** Middle divider or shelf: horizontal or vertical, optionally seated in dadoes.
- **A6** Outer corners: a radius or a chamfer.
- **A7** Marquee bulb holes: a ring of holes around the front.
- **A8** Engraved part labels, in a single-stroke font.
- **A9** A cut list / bill of materials in the run's summary.
- **A10** A sheet-fit check that warns when the laid-out parts don't fit the stock.

## 6. Toolpaths (in the design's routing job)

- **T1** Optional: with them off, only the geometry is drawn.
- **T2** Profile cuts for the board outlines, with holding tabs. Pockets for the slots, joints
  and add-ons, each at its own depth. Drilling for the holes.
- **T3** Optional two-tool pocketing: a larger roughing bit with a finishing allowance, then the
  finishing bit. An option to rough the outside profile too, with its own allowance.
- **T4** Tools are picked from the design's routing tools (the ones the Routing tab holds):
  titled dropdowns, with the picked tool's size and the speeds and feeds the design holds for it
  under the field. None: the run owns the bit (`LF_FinishBit`, `LF_RoughBit`) at the form's
  diameter, adding or editing it in the design; the Routing tab's cutting data is left alone.
- **T5** Each toolpath's name includes its depth.
- **T6** Warnings, raised before anything is drawn:
  - the roughing bit is smaller than the finishing bit;
  - the roughing bit is wider than the gap between parts;
  - a slot is narrower than the bit, or too deep or too shallow;
  - the finishing allowance is negative or too large for the narrowest groove or shallowest
    pocket.
- **T7** For problems it can fix, it offers to correct the size first. It never changes a size
  that was entered, by a correction or a starter, unless the user approves that change. When a feature can't be
  cut, that toolpath is skipped and the summary says why. It never makes a toolpath that would
  gouge a neighbour or cut through the part.

## 7. Units and settings

- **U1** Metric and imperial. Switching units converts every length entered. Fields take
  fractions and units ("3/4", "19 mm").
- **U2** Remembers the last settings and the picked tools between sessions.
- **U3** Named presets: save, load, overwrite, rename and delete, and reset to defaults.
  Anything destructive asks first.
- **U4** Starter sizes, each in portrait and landscape: A4, US Letter, 8×10, 11×14 and
  16×20 in, a 200 mm square, 400×300 mm, and the 27×40 in, A1 and B2 poster sizes. These are
  standard paper and poster sizes; the frame depths and thicknesses are our own choices.

## 8. Built the SolidCraft way *(ours)*

- **S1** Same architecture as CAMCarve Cabinet Door: a plugin dialog, the board outlines drawn as
  sketches on the material's top, routing toolpaths in the design's routing job.
- **S2** Also builds an **assembled 3D model** of the frame and its panels, beside the flat
  boards, so the user can see that the joints close before cutting.
- **S3** Presets as SolidCraft configurations or design parameters where the host allows;
  otherwise plugin storage.
- **S4** Each add-on's geometry goes in its own named sketch or group, so it can be found and
  turned off.
- **S5** ~~Clean room~~: withdrawn. The gadget is Mark's own, so the plugin is a direct port of
  its code (Lightbox Frame Creator v5.0).
- **S6** ~~When the Routing specialty tab exists, it calls `routing.*` commands instead of
  driving Carvepath.~~ Done: the plugin drives the design's own `routing.*` commands
  (SolidCraft 0.65.0 or later, the first release with them); Carvepath is not needed.

## 9. Not in scope

- Licence keys, trials or copy protection.
- Anything specific to Vectric software (its layers, gadget file formats).
