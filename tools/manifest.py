# Writes plugin.json, the manifest, with the dialog's fields: edit the fields here, then run
#   python3 -I tools/manifest.py plugin.json
# The field ids are the gadget's, so its presets' keys still name them.
import json, sys

LEN = "a number in the form's units, a fraction (3/4, 1 1/2) or with its unit (19 mm, 3/4 in)"
props = {}
last_section = [None]


def f(key, section, title, desc, **kw):
    # A field naming a section starts a new heading: name it on the section's first field only.
    d = {"title": title, "description": desc}
    if section != last_section[0]:
        d["x-solidcraft-section"] = section
        last_section[0] = section
    d.update(kw)
    props[key] = d


def length(key, section, title, default, desc, **kw):
    f(key, section, title, f"{desc}: {LEN}", type="string", default=default, **kw)


def choice(key, section, title, default, opts, desc, **kw):
    f(key, section, title, desc, type="string", default=default, oneOf=[{"const": c, "title": t} for c, t in opts], **kw)


def check(key, section, title, default, desc, **kw):
    f(key, section, title, desc, type="boolean", default=default, **kw)


def whole(key, section, title, default, desc, **kw):
    f(key, section, title, desc, type="string", default=str(default), **kw)


def when(field, value):
    return {"x-solidcraft-visible-when": {"field": field, "eq": value}}


def when_all(*conds):
    return {"x-solidcraft-visible-when": {"all": [{"field": k, "eq": v} for k, v in conds]}}


def joint_in(*keys):
    return {"x-solidcraft-visible-when": {"any": [{"field": "joint_type", "eq": k} for k in keys]}}


# The gadget's starter presets (src/frame.rs STARTERS): keys and titles.
STARTERS = [
    ("a4-portrait", "A4 lightbox, portrait (210 × 297 mm)"), ("a4-landscape", "A4 lightbox, landscape (297 × 210 mm)"),
    ("letter-portrait", "US Letter lightbox, portrait (216 × 279 mm)"), ("letter-landscape", "US Letter lightbox, landscape (279 × 216 mm)"),
    ("square-200", "Square, 200 × 200 mm"), ("large-400x300", "Large, 400 × 300 mm"),
    ("a1-portrait", "A1 movie poster, portrait (594 × 841 mm)"), ("a1-landscape", "A1 movie poster, landscape (841 × 594 mm)"),
    ("b2-portrait", "B2 movie poster, portrait (500 × 707 mm)"), ("b2-landscape", "B2 movie poster, landscape (707 × 500 mm)"),
    ("8x10-portrait", "8 × 10 in photo, portrait"), ("8x10-landscape", "8 × 10 in photo, landscape"),
    ("11x14-portrait", "11 × 14 in art, portrait"), ("11x14-landscape", "11 × 14 in art, landscape"),
    ("16x20-portrait", "16 × 20 in poster, portrait"), ("16x20-landscape", "16 × 20 in poster, landscape"),
    ("27x40-portrait", "27 × 40 in movie poster, portrait"), ("27x40-landscape", "27 × 40 in movie poster, landscape"),
]
JOINTS = [
    ("butt", "Butt"), ("rabbet", "Rabbet"), ("dado_through", "Through dado"), ("dado_blind", "Stopped (blind) dado"),
    ("td_through", "Through tongue & dado"), ("td_half", "Half-blind tongue & dado"), ("td_blind", "Blind tongue & dado"),
    ("box", "Box / finger joint"), ("half_lap", "Half-lap (corner lap on edge)"), ("mortise_tenon", "Mortise & tenon"),
]
BOARDS = [("receiving", "Receiving (full-span)"), ("inserting", "Inserting (between)")]
WHICH = [("first", "First"), ("second", "Second")]

S = "Cutting Tool"
f("finish_tool", S, "End mill", "The end mill that cuts every pocket and the profile, from the design's routing tools (the ones the Routing tab holds): only the tools that can cut it are offered, and the line under the field shows the picked tool's size, speeds and feeds the design holds for it. Defaults to the design's 1/8\" end mill. None: the diameter set below", **{"$ref": "#/$defs/end_mill"})
f("engrave_tool", S, "Engraving tool", "The tool the part labels are engraved with, from the design's routing tools: V-bits, ball noses and tapered ball noses are offered, and the line under the field shows the picked tool's size, speeds and feeds the design holds for it. Required with the labels on: the labels' toolpath must name an engraving tool", **{"$ref": "#/$defs/tool", "x-solidcraft-section": S, **when("labels_enable", True)})
f("material", S, "Material", "The material the job is cut from, out of Routing's material database. Starts on the job's; picking another changes the job's, for every toolpath in the design, and the reply names the others it affects. The line under the field says which bits have no cutting data for it: G-code export refuses their toolpaths until the Tool Database has some", **{"$ref": "#/$defs/material", "x-solidcraft-section": S, **when("create_toolpaths", True)})

S = "Frame"
choice("units", S, "Units", "mm", [("mm", "Millimetres"), ("in", "Inches")], "Units for the sizes below: a plain number is in these; a written unit (19 mm, 3/4 in) always wins")
choice("starter", S, "Starter size", "custom", [("custom", "Custom: the sizes below")] + STARTERS,
       "A known-good frame to start from: it fills in the frame's sizes, slots, joint sizes and gap, and holds them while it is picked. Pick Custom to change them from there")
length("inner_width", S, "Inner width", "300 mm", "The clear opening's width")
length("inner_height", S, "Inner height", "200 mm", "The clear opening's height")
length("frame_depth", S, "Frame depth", "50 mm", "Front to back: each board's width")
length("mat_thickness", S, "Material thickness", "18 mm", "The stock the boards are cut from: the profile cuts through it")
choice("dado_side", S, "Dado boards", "sides", [("top_bottom", "Top & Bottom"), ("sides", "Left & Right (sides)")],
       "Which pair receives: these span the full outside and carry the grooves, dadoes or rabbets; the other pair fits between them")

S = "Corner Joint"
choice("joint_type", S, "Joint", "td_half", JOINTS, "One joint for all four corners, cut on both mating boards so they interlock")
length("joint_depth", S, "Joint depth", "9 mm", "How far the tongue, tenon or end seats: the dado's depth",
       **joint_in("dado_through", "dado_blind", "td_through", "td_half", "td_blind", "mortise_tenon"))
length("tongue_thickness", S, "Tongue / tenon thickness", "6 mm", "The groove's width, and a rabbet's lip: about a third of the material",
       **joint_in("rabbet", "td_through", "td_half", "td_blind", "mortise_tenon"))
length("blind_stop", S, "Blind stop", "8 mm", "How far a stopped joint stops short of the front face (a blind one, of both faces)",
       **joint_in("dado_blind", "td_half", "td_blind"))
length("tenon_width", S, "Tenon width", "20 mm", "The tenon's width across the board's depth, centred", **joint_in("mortise_tenon"))
whole("finger_count", S, "Finger count", 5, "Fingers on each end", **joint_in("box"))
check("corner_relief", S, "Dogbone corner relief", True,
      "A round bit can't cut a square inside corner. On: a dogbone (the bit's circle) in each inside corner a square part seats in, at the fingers' and tongues' roots and in the dado and mortise corners, and the pockets run past the board's edges, so the joints close. Sized from the end mill")

S = "Panel Slots"
for i, (on, mat, w, d, sb) in enumerate([(True, "acrylic", "3 mm", "8 mm", "5 mm"), (False, "plywood", "6 mm", "8 mm", "30 mm"), (False, "acrylic", "3 mm", "8 mm", "15 mm")], 1):
    k = f"slot{i}_"
    check(k + "enable", S, f"Slot {i}", on, "A stopped dado in every board, holding a panel: it leaves the minimum web of wood at the board's ends, so it runs out to no end")
    on_ = when(k + "enable", True)
    choice(k + "material", S, f"Slot {i} material", mat, [("acrylic", "Acrylic"), ("plywood", "Plywood")], "What the panel is: it names the slot's sketch and toolpath", **on_)
    length(k + "width", S, f"Slot {i} width", w, "The panel's thickness plus its clearance", **on_)
    length(k + "depth", S, f"Slot {i} depth", d, "How deep the groove is cut", **on_)
    length(k + "setback", S, f"Slot {i} setback", sb, "From the back face to the groove's near wall", **on_)
length("panel_min_web", S, "Minimum web", "3 mm", "The least wood left between two slots, under a groove, or at a slot's stopped ends")

S = "Layout"
length("piece_gap", S, "Gap between pieces", "10 mm", "Space between the boards on the sheet")
length("origin_x", S, "Origin X", "10 mm", "The layout's corner from the material's corner, across")
length("origin_y", S, "Origin Y", "10 mm", "The layout's corner from the material's corner, up")

S = "LED Lighting"
check("led_enable", S, "LED strip dado", False, "A dado in the inside face of all four boards, for an LED strip round the inside")
on_ = when("led_enable", True)
length("led_width", S, "Dado width", "1/2 in", "The strip's width plus clearance", **on_)
length("led_depth", S, "Dado depth", "3/16 in", "How deep the dado is cut", **on_)
choice("led_place", S, "Position", "slot", [("slot", "Above a panel slot"), ("setback", "At a setback from the back face")],
       "Where the dado runs across the boards' depth", **on_)
above = when_all(("led_enable", True), ("led_place", "slot"))
choice("led_slot", S, "Above", "back", [("back", "The back plate (the plywood slot nearest the back)"), ("1", "Slot 1"), ("2", "Slot 2"), ("3", "Slot 3")],
       "The slot the dado goes in front of", **above)
length("led_gap", S, "Distance above the slot", "1/2 in", "From where the slot starts (its back wall) to where the dado starts, towards the front: a 1/4 in back plate dado 1/4 in from the back puts the LED dado at 3/4 in", **above)
length("led_setback", S, "Setback", "11 mm", "From the back face to the dado's near wall", **when_all(("led_enable", True), ("led_place", "setback")))
check("led_stopped", S, "Stopped at both ends", True,
      "The dado runs only along the opening's edge, stopping at the inside corners where the mating boards cover its ends, so it shows on no outside face. Off: the full length of every board", **on_)

S = "Cable Hole"
check("cable_enable", S, "Power cable pass-through", False, "One round hole through a board for the power cable")
on_ = when("cable_enable", True)
choice("cable_board", S, "Board", "receiving", BOARDS, "Which pair the hole goes through", **on_)
choice("cable_which", S, "Which board", "first", WHICH, "The first or second of the pair, as laid out", **on_)
length("cable_dia", S, "Hole diameter", "8 mm", "The cable hole's diameter", **on_)
length("cable_along", S, "Along the board", "30 mm", "The hole's centre from the board's left end", **on_)
length("cable_depthpos", S, "From the back", "25 mm", "The hole's centre from the back face", **on_)

S = "Wall Mount"
check("mount_enable", S, "Wall-mount hardware", False, "Round holes or keyhole slots on a board, to hang the frame")
on_ = when("mount_enable", True)
choice("mount_type", S, "Type", "round", [("round", "Round holes"), ("keyhole", "Keyhole slots")], "Round holes go through; keyholes are pocketed", **on_)
choice("mount_board", S, "Board", "receiving", BOARDS, "Which pair the holes go in", **on_)
choice("mount_which", S, "Which board", "first", WHICH, "The first or second of the pair, as laid out", **on_)
choice("mount_count", S, "Count", "2", [("1", "1, centred"), ("2", "2, inset from the ends")], "How many", **on_)
length("mount_inset", S, "Inset from the ends", "40 mm", "Two holes: each centre from its end", **when_all(("mount_enable", True), ("mount_count", "2")))
length("mount_dia", S, "Hole / head diameter", "8 mm", "A round hole's diameter, or a keyhole's head", **on_)
length("mount_depthpos", S, "From the back", "10 mm", "The hole's (or keyhole head's) centre from the back face", **on_)
key = when_all(("mount_enable", True), ("mount_type", "keyhole"))
length("mount_slot", S, "Slot width", "4 mm", "The keyhole slot's width: the screw's shank plus clearance", **key)
length("mount_travel", S, "Slot travel", "10 mm", "From the head's centre to the slot end's centre, towards the front", **key)
length("mount_depth", S, "Keyhole depth", "6 mm", "How deep the keyholes are pocketed", **key)

S = "Back Panel"
check("back_enable", S, "Removable back panel", False, "An extra board for the back, with screw holes or magnet pockets")
on_ = when("back_enable", True)
choice("back_fit", S, "Fit", "overlay", [("overlay", "Overlay (covers the outside)"), ("inset", "Inset (drops in)")], "Over the frame's outside, or inside its opening", **on_)
length("back_clearance", S, "Inset clearance", "0.5 mm", "An inset panel's clearance each side", **when_all(("back_enable", True), ("back_fit", "inset")))
length("back_thickness", S, "Back thickness", "6 mm", "Your back stock's thickness, for the cut list (the panel is drawn on this sheet)", **on_)
choice("back_fastener", S, "Fasteners", "screws", [("screws", "Screws (through)"), ("magnets", "Magnets (corners)")], "Screw holes round the edge, or a magnet pocket in each corner", **on_)
length("back_inset", S, "Fastener inset", "12 mm", "Each fastener's centre from the panel's edges", **on_)
scr = when_all(("back_enable", True), ("back_fastener", "screws"))
mag = when_all(("back_enable", True), ("back_fastener", "magnets"))
length("back_screw_dia", S, "Screw hole diameter", "4 mm", "The screw holes' diameter", **scr)
whole("back_per_side", S, "Screws per side", 2, "Along each edge, the corners shared", **scr)
length("magnet_dia", S, "Magnet diameter", "10 mm", "The magnet pockets' diameter", **mag)
length("magnet_depth", S, "Magnet depth", "5 mm", "How deep the magnet pockets are", **mag)

S = "Divider / Shelf"
check("divider_enable", S, "Middle divider or shelf", False, "Extra boards across the opening, seated in dadoes or butted")
on_ = when("divider_enable", True)
choice("divider_orient", S, "Orientation", "horizontal", [("horizontal", "Horizontal (shelf)"), ("vertical", "Vertical (divider)")], "A shelf spans the width; a divider the height", **on_)
whole("divider_count", S, "Count", 1, "How many, spaced evenly", **on_)
choice("divider_fit", S, "Fit", "dado", [("dado", "Dado into the sides"), ("butt", "Butt (no dado)")], "Seated in dadoes cut in the boards it meets, or butted", **on_)
length("divider_dado_depth", S, "Dado depth", "6 mm", "How deep the dadoes are; the boards are this much longer each end", **when_all(("divider_enable", True), ("divider_fit", "dado")))
length("divider_front_setback", S, "Front setback", "0 mm", "How far back from the front face the divider stops", **on_)

S = "Corners and Bulbs"
check("corner_enable", S, "Outer corner radius or chamfer", False, "Soften the receiving boards' outer corners (not with the box joint or the half-lap)")
on_ = when("corner_enable", True)
choice("corner_type", S, "Corner", "radius", [("radius", "Radius"), ("chamfer", "Chamfer")], "Rounded or cut off", **on_)
length("corner_size", S, "Corner size", "10 mm", "The radius, or the chamfer's leg", **on_)
check("marquee_enable", S, "Marquee bulb holes", False, "A face board the size of the frame's front, cut from the sheet with a ring of bulb holes through it")
on_ = when("marquee_enable", True)
length("marquee_dia", S, "Bulb hole diameter", "12 mm", "Each bulb's hole", **on_)
length("marquee_inset", S, "Edge inset", "15 mm", "Each hole's centre from the face's edges", **on_)
whole("marquee_count_w", S, "Bulbs across", 6, "Along the top and bottom, the corners shared", **on_)
whole("marquee_count_h", S, "Bulbs up", 4, "Up each side, the corners shared", **on_)

S = "Labels and Lists"
check("labels_enable", S, "Engraved part labels", False, "Each board's name engraved on its face, in single-stroke capitals")
on_ = when("labels_enable", True)
length("label_height", S, "Text height", "12 mm", "The capitals' height", **on_)
length("label_depth", S, "Engrave depth", "1 mm", "How deep the labels are cut", **on_)
check("cutlist_enable", S, "Cut list", True, "A parts list in the run's reply: the boards, panels, back and dividers with their sizes")
check("sheet_enable", S, "Sheet fit check", False, "Say whether the layout fits one sheet")
on_ = when("sheet_enable", True)
length("sheet_width", S, "Sheet width", "1220 mm", "The sheet's width", **on_)
length("sheet_length", S, "Sheet length", "2440 mm", "The sheet's length", **on_)

S = "3D Model"
check("create_model", S, "Make a 3D model", True, "Build each board as a solid with its pockets cut, named LF Left, LF Right…; running it again replaces them")
check("model_assembled", S, "Assemble the frame", True,
      "Also put a copy of each board where it goes in the frame, beside the layout, with the panels in their slots, and check that the corners close: any boards that overlap are listed in the reply's warnings",
      **when("create_model", True))

S = "Toolpaths"
check("create_toolpaths", S, "Create toolpaths", False,
      "Have the design's routing commands make the toolpaths over the drawings, each named with its depth: the slots, the joint pockets and each add-on pocketed, the labels engraved, then the boards cut free with tabs. The run also sets the job's material: big enough for the layout and its margins, never made smaller, and the material's thickness")
tp = when("create_toolpaths", True)


def tool(key, title, what):
    f(key, S, title, f"{what} from the design's routing tools (the ones the Routing tab holds): only the tools that can cut it are offered, and the line under the field shows the picked tool's size, speeds and feeds the design holds for it. None: the diameter set below", **{"$ref": "#/$defs/tool", **tp})


length("bit_diameter", S, "End mill diameter", "3 mm", "The end mill's diameter, with Tool › None", **{"x-solidcraft-visible-when": {"all": [
    {"field": "create_toolpaths", "eq": True}, {"any": [{"field": "finish_tool", "eq": v} for v in ("none", "auto")]}]}})
check("auto_correct", S, "Auto-correct fixable sizes", True,
      "Before drawing: widen a slot no wider than the bit, make a slot that is too deep or too shallow the right depth, and widen the gap for the profile's roughing bit. Each fix is listed in the reply. Off: such a slot's toolpath is skipped, or it is cut as it is, and said", **tp)
check("rough_enable", S, "Two-tool pocketing", False, "Rough each pocket with a bigger bit first, leaving the finishing allowance for the end mill", **tp)
rt = when_all(("create_toolpaths", True), ("rough_enable", True))
tool("rough_tool", "Roughing bit", "The roughing end mill: the same size as the end mill or bigger")
props["rough_tool"].update(rt)
length("rough_bit_diameter", S, "Roughing bit diameter", "6 mm", "The roughing bit's diameter, with Tool › None", **when_all(("create_toolpaths", True), ("rough_enable", True), ("rough_tool", "none")))
length("finish_allowance", S, "Finishing allowance", "0.3 mm", "What the roughing pass leaves on each pocket's walls and floor for the end mill", **rt)
check("rough_profile", S, "Also rough the profile", False, "Rough the boards' outside profile too; the roughing bit must be no wider than the gap between pieces", **rt)
f("profile_finish_allowance", S, "Profile finishing allowance",
  f"What the profile's roughing pass leaves on the boards' edges; blank: the finishing allowance. {LEN}", type="string", default="",
  **when_all(("create_toolpaths", True), ("rough_enable", True), ("rough_profile", True)))

man = {
    "id": "lightbox", "name": "CAMCarve Lightbox Frame", "version": "0.5.0", "min_host_version": "0.65.0",
    "description": "A lightbox frame's boards laid flat with their corner joints, panel slots and add-ons: sketches, a 3D model with the frame assembled, and toolpaths written into the design's routing job. A port of the Lightbox Frame Creator gadget.",
    "capabilities": ["commands@0.2", "dialog@0.1"],
    "$defs": {"tool": {"type": "string", "default": "none", "x-solidcraft-choices": "hook"},
              # "auto": not touched yet, so the form can tell its default from a None picked by hand.
              "end_mill": {"type": "string", "default": "auto", "x-solidcraft-choices": "hook"},
              "material": {"type": "string", "default": "job", "x-solidcraft-choices": "hook"}},
    "runtime": {
        "module": "lightbox.wasm",
        "commands": sorted(["document.inspect", "inspect.interference", "routing.job_setup", "routing.library.list", "routing.list", "routing.material.list", "routing.tool.add", "routing.tool.delete", "routing.tool.edit",
                            "routing.toolpath.delete", "routing.toolpath.pocket", "routing.toolpath.profile", "routing.toolpath.quick_engrave",
                            "routing.toolpath.regenerate", "sketch.arc.three_point", "sketch.circle.center", "sketch.create", "sketch.finish",
                            "sketch.line", "solid.box", "solid.extrude", "solid.move", "timeline.delete"]),
        "limits": {"fuel": 100000000000, "memory_mib": 128, "deadline_ms": 30000},
        "entries": [{
            "name": "lightbox", "kind": "command", "effect": "edit", "dialog_hook": True,
            "slots": [{"kind": "ribbon", "name": "Routing", "label": "Lightbox Frame", "model_group": False}, {"kind": "menu", "name": "Lightbox Frame"}],
            "input_schema": {"type": "object", "description": "A lightbox frame's four boards, drawn with their joints, slots and add-ons, modelled and toolpathed",
                             "x-solidcraft-icon": "icons/lightbox-frame.svg", "x-solidcraft-field-order": "declared", "x-solidcraft-sections": "collapsible",
                             "x-solidcraft-preview": False, "properties": props}}]}}
json.dump(man, open(sys.argv[1], "w"), indent=2, ensure_ascii=False)
open(sys.argv[1], "a").write("\n")
