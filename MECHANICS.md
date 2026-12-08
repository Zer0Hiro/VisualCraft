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
| Zoom shown as | `(int)(zoom * 100) + "%"` | vpplatform `v.bpx.c` bytecode 16-37 (`ldc2_w 100.0; dmul; d2i; append(I); append("%")`) | cut off, not rounded: 0.519 shows 51 % |
| Zoom typed in | strip "%", whole number / 100 | `v.bpx.d.actionPerformed` bytecode 104-146 (`replaceAll("%",""); parseInt; i2d; ddiv 100.0`) | "Page", "Width" and "Height" pick a fit instead; anything else logs "wrong SelectedItem" |

### Sequence diagrams from a .vpp (read from the saved file)

| Rule | Value | Source |
|---|---|---|
| Message height | the saved `_points` (offsets from the from/to shape's top-left); ends attach to the nearest edge of the activation they sit on | Message connectors' DEFINITION in a read-only .vpp; matches VP's own image export |
| Hidden captions | `_captionUIModel @visible=F` hides the name (Activation, InteractionOperand); a TextBox keeps its words | same |
| Lifeline order (decompiled) | left to right by rank: actor 0, boundary 1, control 2, entity 3, unstereotyped 1 (joins the boundaries); original order kept within a rank; the original also starts a new row every 99 per rank (not copied) | `v.cgo.a.a(eap.aq, eal.ag, eal.m)` and `v.cgo.a.a(eal.h, eal.w)` in vpplatform.jar: `stereotypes.b("boundary")` → 1, `"control"` → 2, `"entity"` → 3, `CollaborationActor` → 0; `private static final int a = 99` |
| Lifeline import (decompiled, not applied) | an imported lifeline gets `o(40)` and one `Activation` child per execution occurrence; what `o(int)` sets is not known yet, so nothing in the build uses the 40 | `v.bvk.s.b(bvn.a, bvh.a, bvh.b)` in vpplatform.jar; activations tied to their lifeline in `v.dww.d.a(dut.l)` (`UML2:InteractionFragment.covered` → `activations`) |
| Lifeline stereotypes | boundary, control, entity (and system) are built in for InteractionLifeLine, all with `iconPath=""`, so the icons are drawn in code | vpplatform.jar `stereotype/.defaultStereotype.xml` lines 63, 549-551 |
| Lifeline heads | a lifeline stereotyped boundary/control/entity is drawn with that icon as its 35 px head, name in the 15 px below | lifeline model `stereotypes=(...)`, caption `@y=35 @height=15` |

### Writing .vpp (checked by opening written files in the original)

| Rule | Value | Source |
|---|---|---|
| Project header must have `Child` (properties, teamwork, uimodel) | the reader walks it without a null check | lib01.jar `v.cnm.x.a(cij.du, cnl.b)` (NullPointerException at line 682 without it) |
| Project settings read on open | `defaultInteractionLifeLinesPresentationOption` (int, no fallback), `documentationType` (one character, `charAt(0)`; saved as `\u{1}`), plus the others written in `vpp_write::project_def` | lib01.jar `v.cnm.s.a(cnl.b, cij.du, boolean, cij.br)` lines 191-196 |
| Names need a caption box | `_captionUIModel` with `@side` 12 header, 6 centred, 4 below, 1 free, 7 hidden | a saved project's shapes; without it the original draws no names |
| Association `aggregationKind` | 65 none, 66 shared (hollow diamond), 67 composite (filled) | the original's drawing of written files |
| Nested shapes | child gets `_parent=<diagram:container>`, PARENT_ID and coordinates from the container's top-left; the container lists `ContainedDiagramElements`; every shape stays in the diagram's `Child` list | a saved project's use case diagram; without nesting the system box covers its use cases |
| Member visibility codes (decompiled) | 65 unspecified, 66 private, 67 protected, 68 package, 69 protected internal, 70 internal, 71 public | lib01.jar `v.cjz.dbr.a(char)` (bipush 65..71 → fields b..h) and `v.cjz.dbr.a(String)` ("Unspecified", "private", "protected", "package", "protected internal", "internal", "public") |

### Mouse wheel (decompiled)

| What | Value | Where in the original | Rule |
|---|---|---|---|
| Ctrl + wheel | zoom ± 0.1 per notch, around the pointer | lib01.jar `v.ceq.lv.a(MouseWheelEvent, JScrollBar, JScrollBar)` bytecode 0-79; `v.ceq.lv.a(Point)` / `b(Point)` | modifiersEx == CTRL (128): rotation < 0 calls `a(Point)` = `b(jh_() + 0.1, point)`, rotation > 0 calls `b(Point)` = `b(jh_() - 0.1, point)`; one step per event, whatever its size |
| Plain wheel | scrollAmount × rotation × 10 px | same method, bytecode 82-94 (`imul; bipush 10; imul`) | VisualCraft uses 30 px per notch, from Java's usual scroll amount of 3 (estimated: the OS supplies it) |
| Shift + wheel | scrolls sideways | same method, bytecode 96-112 (`getModifiers() & 1`) | horizontal scrollbar gets the amount |
| Dragging a connector end | the end moves to the shape it is dropped on | not decompiled; follows the person's request | dropping on empty space changes nothing, so both ends always touch a shape |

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
| BPMN start, intermediate and end events | 20x20 | `v.djn.df` (shared parent of `v.djn.qg`, `v.djn.dz`, `v.djn.db`; base size only, so it's also the creation size). The original's saved project stores its events at 20x20 too. |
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

## Tidy up layout (decompiled)

From vpplatform.jar, the original's hierarchical layout options (`v.ddg.z`):

| Setting | Default | Where |
|---|---|---|
| MinimalNodeDistance (space between shapes in a layer) | 20 | `v.ddg.z.<init>` bytecode 22-25 (`bipush 20` into `A`), saved under that name by `v.ddg.z.a(v.dzb.i)` bytecode 59-64 |
| MinimalLayerDistance (space between layers) | 60 | `v.ddg.z.<init>` bytecode 16-19 (`bipush 60` into `z`), saved at bytecode 40-45 |
| MinimalEdgeDistance | 50 | `v.ddg.z.<init>` bytecode 10-13 (`bipush 50` into `y`), saved at bytecode 21-26 |
| Orientation | 0 (top to bottom) | `v.ddg.z.<init>` bytecode 33-35 |

VisualCraft: `layout::NODE_DISTANCE = 20` and `layout::LAYER_DISTANCE = 60`, used for Arrange > Tidy up
layout and for placing shapes from imported files that carry no positions, in both directions.
VisualCraft draws straight connectors, so the connector spacing isn't used.

## Paste and duplicate (decompiled)

From lib01.jar and vpplatform.jar (the launcher `/usr/bin/visual-paradigm` is a shell script, so the
Java bytecode is the program):

| What | Value / rule | Where |
|---|---|---|
| Paste counter | `f` is set to 0 on copy, and `f += 1` before each paste | `v.cfm.f.<init>`, `v.cfm.f.g()`, `v.cfm.f.a(c,boolean,Point,boolean)` bytecode 0-11 |
| Paste into the same diagram with no drop point | shift = `h() * 10` on x and y (multiplied by zoom, then divided back, so it's diagram units) | `v.did.ama.<init>` bytecode 978-1030 (`bipush 10; imul`) |
| Duplicate | uses the same paste path with a fresh copy, so it lands 10 further | `v.did.afq.a(b[],f,boolean,Point,boolean,boolean)`, "Duplicate"/"Paste" at bytecode 249/260 |

VisualCraft: `PASTE_STEP = 10` in `src/app.rs`. Each paste moves 10 further than the last; Duplicate lands 10 away.

## New diagram window (decompiled)

From vpplatform.jar:

- `v.crr.q` is the original's New Diagram dialog. Its cards are `selectDiagramType`, then
  `diagramTemplate`, then `diagramDetails` (Diagram Name, Location, Description). VisualCraft keeps
  choosing the type and naming it in one window, and has no web templates.
- `v.crr.an.f()` builds a table from each diagram type id to extra search words, and a search also
  matches these. VisualCraft uses them for the types it has (`catalog::search_words`, checked by
  `catalog::tests::known_kinds`):

| Original type id | VisualCraft type | Search words |
|---|---|---|
| ERDiagram | Entity Relationship Diagram | erd |
| DataFlowDiagram | Data Flow Diagram | dfd |
| BusinessProcessDiagram, ConversationDiagram | BPMN Business Process, BPMN Conversation | bpd (one shared list) |
| BlockDefinitionDiagram, InternalBlockDiagram, ParametricDiagram, RequirementDiagram | same names | sysml (one shared list) |
| InteractionDiagram | Sequence Diagram | sd |
| StateDiagram | State Machine Diagram | stm |
| ActivityDiagram | Activity Diagram | act |
| WFIPhoneDiagram, WFIPadDiagram | Wireframe: iPhone, Wireframe: iPad | ios |
| SoaML (5 types) | SoaML ... | soa, soaml |
| BusinessMotivationModelDiagram | Business Motivation Model | bmm |
| PMProcessMap | Process Map Diagram | process map |
| BreakdownStructure | Breakdown Structure | breakdown |
| PERTChart | PERT Chart | pertchart |
| WireflowDiagram | Wireflow Diagram | prototype |

  The table's other entries (customer journey map, root cause analysis, quality control canvas,
  fishbone, maturity analysis, JIT process, chart diagram) are for types VisualCraft doesn't have.
  How a word is compared isn't settled from the code (it sits behind `v.crr.q.c(String)`), so
  VisualCraft counting a word as matching when it contains the search text is *estimated*.
- `v.crr.p.a(KeyEvent)` is type-to-jump in the original's lists. Letters typed within 1000 ms
  (`new Timer(1000)`, not repeating) are joined, lower-cased, and the next item whose name starts
  with them is chosen (bytecode 0x0124-0x012e: `name.toLowerCase().startsWith(typed)`; the search
  wraps from the end back to the first item). Typing the same single letter again moves to the next
  match. VisualCraft focuses a search box that filters the list as you type. It keeps the original's
  pick rule: types whose name starts with the search are listed first, and the top row is chosen,
  so Enter creates it (`Catalog::search_types`, tested in `catalog::tests::known_kinds`).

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
  whose `PARENT_ID` is the class; stereotypes are references to `Stereotype` rows. Some files
  keep them inline in the class's own definition as `Child=( {ID:"name":Type {...}}, ... )`;
  those are read when there are no member rows.
- A note's text is its `documentation_plain` when the note has no name.
- A shape's `_fillColor` carries `@transparency=N`, a percentage taken off its alpha. Combined
  fragments are saved with transparency 100, so they are see-through. Interaction operands are
  never filled in the original's drawing (the person's screenshot of Sequence Diagram 1), even
  though their colour is opaque.
- A sequence-diagram actor (`InteractionActor`) is a stick figure with its name at y = 35 (15
  high), then a dashed lifeline that messages attach to at their own height, like
  `InteractionLifeLine`.
- A connector's route is `_points="x,y;x,y;..."`: the first and middle points are offsets from
  the start shape's top-left corner and the last point is an offset from the end shape's. The
  route moves with its shapes this way. This was checked against the original's own drawing of
  the person's G11_Assignment2.vpp. VisualCraft always puts the two ends on the shapes' outlines, so a
  connector never starts or ends in empty space.
- The diagram's `connectorStyle` picks how connectors are drawn. lib01.jar `v.cpl.d` static
  init lists 0 Rectilinear, 1 Oblique, 2 Curve, 4 Round Oblique and 5 Round Rectilinear; 3 is
  the per-connector "Follow diagram" setting. Line jumps are not copied.
- The per-connector style menu is vpplatform.jar `v.crs.aob.a(JMenu, String, v.cdd.b)`.
  Bytecode 55-189 adds "Follow Diagram" (3, `StyleUseDefault`), Rectilinear 0, Oblique 1,
  Curve 2, Round Oblique 4 and Round Rectilinear 5, reading the connector's own value through
  `v.cor.fm.o()`. Bytecode 193-210 shows the Line Jumps items (Follow Diagram 4, Off 0, Arc 1,
  Gap 2, Square 3) only when neither the connector nor its diagram (`v.cor.ir.ce()`) uses
  Curve (2). Bytecode 366-438 adds Caption Orientation the same way.
- In a .vpp, each connector may carry its own `connectorStyle`. The person's G11_Assignment2.vpp
  has 69 connectors set to 0 (Rectilinear) while every diagram is 1 (Oblique). VisualCraft
  reads this per connector, treats 3 or a missing value as "follow the diagram", and offers
  the same choice under Style in a connector's properties.
- Connector texts (name, start-end text, far-end text) can be dragged away. VisualCraft keeps
  the offset and, while the connector is selected, draws a dashed line from each moved text back
  to its home spot. This follows the person's screenshot of the original's «include» label; the
  original's own label offset rule was not decompiled.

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

- Touchpad pinch and smooth (pixel) scrolling zoom smoothly around the pointer; the original has no pinch. A notched mouse wheel follows the original (see "Mouse wheel (decompiled)").
- Deleting doesn't ask first; undo brings things back.
- New light/dark theme with an indigo accent (99,102,241) instead of the Metal look.
- BPMN pools start at 640x180 (the original's 80x80 is replaced by its layout code).
- Element kinds without a traced size use per-family sizes in `catalog.rs`;
  notation families other than UML get their own tints.

### Picking diagrams by name on the command line (decompiled)

VisualCraft's `--diagram` follows Visual Paradigm's `ExportDiagramImage -diagram` option.

| Rule | Value | Source | Notes |
| --- | --- | --- | --- |
| Pattern to regex | `?` becomes `.`, `*` becomes `.*`; other regex characters (`\ $ | ^ { + ( ) [`) are escaped | lib01 `v.awq.b.a(String[], v.cor.sn)` bytecode 144-356 | |
| Anchors | `^` added unless the pattern starts with `*`; `$` (char 36) added unless it ends with `*` | same method, bytecode 188-268 | so a name must match whole |
| Case | `(?is)` prefix: case-insensitive | same method, bytecode 365-386 (`Pattern.compile`, `Matcher.find`) | |
| No match | prints `Diagram "NAME" not found.` | same method, bytecode 444-469 | VisualCraft prints the same message and stays on the first diagram |
| All diagrams | `"*"`; `@file.txt` reads a list | `com.vp.cmd.ExportDiagramImage.a(String[])` bytecode 120-146 | VisualCraft opens one diagram, so only the first match is used |
| Default image type | `png` (also png_with_background, jpg, svg, pdf, tiff, eps, emf) | `ExportDiagramImage.a` bytecode 49-53; `v.awr.ea.a(...)` bytecode 44-213 | |

### Message types (decompiled)

| Rule | Value | Source | Notes |
| --- | --- | --- | --- |
| Message Type menu | Unspecified, Call, Uninterpreted, Send, Reply, Destroy, Terminate | lib01 `v.dmb.qi.d(MouseEvent)` bytecode 26-91 (labels) and 146-190 (types) | paired by index with "", ActionTypeCall, ActionTypeUninterpreted, ActionTypeSend, ActionTypeReturn, ActionTypeDestroy, ActionTypeTerminate. The properties panel's Type list shows these for a message |
| Create message | ActionTypeCreate | lib01 `v.cij.dk.b()` bytecode 3555-3621 | in the model list, not in the menu |
| Saved as | `actionType={id:"Call":ActionTypeCall {...}}` inside the Message model | read from a project VP opens; VP's own `ExportDiagramImage` opened a file written this way and drew the reply dashed | the model's name is the type without "ActionType" |
| Every message tool | one drawing class, `v.cot.gv` | vpplatform `v.mm.initDiagramElementClassTable` (CallMessage ... SequenceTypeMessage all register `v.cot.gv`) | so the type lives in the model, not the shape |

- When reading a .vpp, a message takes the palette tool for its `actionType`, so replies are dashed. G11_Assignment2.vpp now reads as 144 Call and 42 Reply messages, matching its 144 ActionTypeCall and 42 ActionTypeReturn.
- Unknown: VP drew a Send message written this way with a filled arrowhead. The arrowhead probably comes from the message's `type` field (2, 3 and 4 appear in saved projects), which isn't decoded yet.

### Autosave (decompiled)

| Rule | Value | Source | Notes |
| --- | --- | --- | --- |
| Wait after the last change | 10 000 ms | lib01 `v.awr.x.<init>` bytecode 10-13 (`ldc2_w 10000`, field `b`); `x.e()` returns it, `x.b(boolean)` / `x.g()` set field `f = now + e()` on each change | VisualCraft: `AUTOSAVE_IDLE_SECS = 10` |
| Longest wait after the first change | 120 000 ms | `v.awr.x.<init>` bytecode 17-20 (`ldc2_w 120000`, field `c`); `x.f()` sets field `g = now + c` | VisualCraft's Settings default choice list includes 2 min; the chosen minutes replace this value |
| When it saves | at `min(f, g)` | thread `v.awr.y.run()` bytecode 7-39 (`Math.min(x.b, x.c) - currentTimeMillis`, then `Thread.sleep`) and 57-85 | so it saves 10 s after you stop editing, or 2 min after the first edit if you keep editing |
| Thread name / log | `Auto Save`; logs `Auto save start [` and `Auto save complete [` | `v.awr.y.<init>` bytecode 6; `y.run()` bytecode 170, 219 | |
| Retry wait | 500 ms | `v.awr.x.c()` bytecode 177 (`Thread.sleep(500)`) while stopping the thread | not used |

- VisualCraft autosaves only `.vcraft` projects that already have a file; a `.vpp` is written only when you save, because writing one replaces the whole file.
