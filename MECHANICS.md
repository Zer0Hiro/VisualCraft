# How VisualCraft's numbers were chosen

The original's main program (`/usr/bin/visual-paradigm`) is a launcher script that
starts a Java desktop app; all its logic is JVM bytecode in
`/usr/share/visual-paradigm/Application/lib/*.jar`, with obfuscated names. The
native-code tools can't read a shell script or Java bytecode, so the code was
decompiled with the built-in Java decompiler and `javap -c -p -constants`.
The "address" of each value is the Java class and method it lives in.
Machine-readable copy: `mechanics.json` (the tests check the code against it).

## Read from the decompiled code

| Value | Ours | Address | What the code does |
|---|---|---|---|
| Grid size | 10 | `v.ddg.r.<init>()V` (setters `g(I)V`, `h(I)V`) | GridWidth = GridHeight = 10 |
| Snap to grid default | off | `v.ddg.r.<init>()V`, setter `a(Z)V` | AlignToGrid = false |
| Show grid default | off | `v.ddg.r.<init>()V`, setter `s(Z)V` | ShowGrid = false |
| Grid colour | light grey | `v.ddg.r.<clinit>()V` | `bp = Color.LIGHT_GRAY` |
| Undo steps | 30 | `v.ddg.r.<init>()V`, setter `a(I)V`; loader `v.dde.i.b(...)Z` | UndoLimit = 30, UnlimitedUndo = false; oldest step dropped |
| Recent files | 10 | `v.ddg.df.a(Ljava/lang/String;)V` | already listed: move to top; list full (10): drop oldest, then add at top |
| Default shape fill | 122,207,245 | `v.ddg.r.<clinit>()V` | `bT = new Color(122,207,245)`, the DefaultShapeBackground (used for UML shapes) |
| Default font | 11 pt | `v.ddg.r.<clinit>()V` | `Font("Dialog", PLAIN, 11)` |
| Zoom In / Out | +/-0.1 | `v.dft.v.a(...)V`, `v.dft.w.a(...)V`, `v.boo.p.c(D)D`, `v.boo.p.b(D)D` | zoom + 0.1 / zoom - 0.1, then clamp |
| Zoom range | 0.1 to 100 | `v.boo.q.<clinit>()V`, clamp in `v.boo.p.a(DLPoint2D;)V` | min 0.1, max 100 (times screen scale) |
| Reset zoom | 1.0 | `v.bpf.a.h()` | 100 % |
| Fit to window | `min(viewW/w, viewH/h)` | `v.boo.p.a(Ljava/awt/geom/Rectangle2D;)V` | z = viewW/w; if h*z > viewH then z = viewH/h; centre; no 100 % cap |
| Fit padding | w/20, h/20 per side | `v.boo.p.d()V` | `setFrame(x-w/20, y-h/20, w+2w/20, h+2h/20)` before fitting |
| Zoom presets | 800 to 25 % | `v.brd.av.a()[String` | 800, 500, 200, 150, 100, 75, 50, 25 % |

### Starting shape sizes

Rule (`v.ceq.rw.a(lv, ro)`): a new shape takes its creation size
(`v.ceq.rw.b(Dimension)V`) if one is set, else its base size (`c(Dimension)V`).
The original then fits the shape to its text, so a new class grows past 80x40
when its name or compartments need more room.

| Element | Size | Address |
|---|---|---|
| Class | 80x40 | `v.dkf.au` |
| BPMN task | 50x40 | `v.djn.td` |
| BPMN sub-process | 100x40 | `v.djn.qr` |
| BPMN gateway | 40x40 | `v.djn.dm` |
| Sequence lifeline | 70x150 | `v.dmb.ka` |
| Communication lifeline, Part, Wireflow node | 70x40 | `v.dkj.r`, `v.dkm.al`, `v.dou.b` |
| Deployment node | 80x50 | `v.dkz.ag` |
| C4 container | 140x100 | `v.djx.s` |
| Collaboration | 340x220 | `v.dnr.bs` |
| Accept event action | 40x40 | `v.dif.d` |
| Activity parameter node | 70x30 | `v.dif.ch` |
| BMM asset | 120x50 | BMMAsset definition |
| BMM influencer / influencing organization | 240x60 | BMM definitions |

## Confirmed in the original's own saved project

The sample project that ships with the original (`Application/resources/BaggageSchemas.vpp`)
stores the values the code above sets, which cross-checks the decompiled defaults:

| Stored in its class diagram | Value | Matches |
|---|---|---|
| `gridWidth` / `gridHeight` | 10 / 10 | grid size |
| `alignToGrid` / `gridVisible` | F / F | snap and grid off by default |
| `gridColor` | 192,192,192 | light grey grid |
| Class shapes `width` x `height` | 80 x 40 | Class creation size (`v.dkf.au`) |
| Class `background` | 122,207,245 | default shape fill (`v.ddg.r.<clinit>`) |
| Font | Dialog 11 | default font |

A test (`vpp::tests::reads_installed_sample_project`) opens that file and checks the class
shapes against VisualCraft's catalog size.

## Use case details (decompiled)

The original creates the same eight tagged values on every use case in
`v.cjz.daf.a(v.cjz.cse, v.cjz.cdb)` (lib01.jar). Each one's type is set with `v.cjz.cvb.b(int)`:
0 is one line of text, 2 is a choice from a list, 4 is several lines. Its saved sample project
stores the same types (`type=2` and `type=4` in `BaggageSchemas.vpp`).

| Detail | Type | Choices |
|---|---|---|
| Level | 2 (choice) | Summary, User, Subfunction |
| Complexity | 2 (choice) | Low, Medium, High |
| Use Case Status | 2 (choice) | Name Only, Initial, Base, Complete, Deferred |
| Implementation Status | 2 (choice) | Scheduled, Started, Partially Complete, Complete, Partially Deferred |
| Preconditions | 4 (lines) | |
| Post-conditions | 4 (lines) | |
| Author | 0 (text) | |
| Assumptions | 4 (lines) | |

VisualCraft lists them in this order under Details (`model::USE_CASE_DETAILS`), after the use
case's own ID (`USER_ID` column) and primary actors (`primaryActors` field). Choices are drop-down
lists, and a value another tool wrote that isn't on the list is still kept and shown.

## Project file rules (.vpp, opened read-only)

- The file is a SQLite database. Diagrams are rows of `DIAGRAM`, shapes and connectors rows of
  `DIAGRAM_ELEMENT`, model data rows of `MODEL_ELEMENT`; each row's `DEFINITION` is text of the
  form `ID:"name":Type { key=value; ... }`.
- Shape types (`SHAPE_TYPE`) use the same names as VisualCraft's catalog (every type in the
  sample is known).
- `x`, `y`, `width`, `height` are the shape's box; a shape inside a container (`PARENT_ID`) is
  stored relative to it, so positions are added up the parent chain.
- A connector has `_fromShape=<diagram:shape>` and `_toShape=<diagram:shape>`; connectors are
  ordered by their `y` so sequence messages keep their top-to-bottom order.
- Class members are `MODEL_ELEMENT` rows (Attribute, Operation, DBColumn, EnumerationLiteral)
  whose `PARENT_ID` is the class; stereotypes are references to `Stereotype` rows.

## Read from the shipped files

| Value | Ours | Source |
|---|---|---|
| Diagram types | 79 | the per-diagram palette files (84) minus 5 outdated ones |
| Palette entries | 1113 | same files, after dropping outdated element kinds |

`tools/gen_catalog.py` turns the palette files into `src/catalog.txt`
(diagram type to element kinds). An old developer settings file inside the
platform jar says undo 50 and snap on; the live code above overrides it.

## Removed as outdated

EJB diagrams, ORM/Hibernate mapping, the document cabinet, the project
overview diagram, the old freehand diagram, screen-capture elements, stored
procedures/triggers, decision tables, the team server, the embedded database
and the bundled Java runtime.

## Changed on purpose or estimated

- Ctrl + mouse wheel zooms smoothly around the pointer (buttons and keys use the original 0.1 step).
- Deleting doesn't ask first; undo brings things back.
- New light/dark theme with an indigo accent (99,102,241) instead of the Metal look.
- BPMN pools start at 640x180 (the original's 80x80 is replaced by its layout code).
- Element kinds without a traced size use per-family sizes in `catalog.rs`;
  notation families other than UML get their own tints. Paste offset 20 and
  tidy-up gaps 60/80 are chosen.
