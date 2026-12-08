"""Regenerate src/catalog.txt from the original's palette list (names only).
Usage: python3 -I gen_catalog.py <palette_dir> <out_file>"""
import os, re, sys

src, out = sys.argv[1], sys.argv[2]
# Outdated tooling the person asked to drop.
SKIP_DIAGRAMS = {"EJBDiagram", "ORMDiagram", "DocumentationCabinet", "OverviewDiagram",
                 "FreehandDiagram2"}
SKIP_TYPE = re.compile(r"(Overview$|^ORM|EntityBean|AbstractPersistable|ClassEntityMapping|"
                       r"ScreenCapture|^DiagramInfo$|^DTB|^ETLTable$|^Procedure|^DBTrigger|^DBSequence|^IFRepresented$)")

def family(name):
    n = name
    if n.startswith("ArchiMate"): return "Enterprise Architecture"
    if n.startswith(("C4model", "SoaML")): return "Software Architecture"
    if n.startswith(("WF", "Wireflow", "UserInterface")): return "Wireframes & UI"
    if n in {"BlockDefinitionDiagram", "InternalBlockDiagram", "ParametricDiagram",
             "RequirementDiagram", "SysMLBasicPalette"} or "__SysML" in n: return "SysML"
    if n in {"BusinessProcessDiagram", "ConversationDiagram", "CMMNDiagram", "EPCDiagram",
             "BusinessMotivationModelDiagram", "ProcessMapDiagram", "FactDiagram"}: return "Business"
    if n in {"ERDiagram", "ChenNotationERD", "DataFlowDiagram", "GaneSarsonDFD",
             "YourdonAndCoadDFD", "YourdonDeMarcoDFD"}: return "Data"
    if n in {"Flowchart", "MindMapDiagram", "Brainstorm", "OrganizationChart", "PERTChart",
             "BreakdownStructure", "FreehandDiagram", "BasicPalette"}: return "General"
    return "UML"

def pretty(name):
    m = re.match(r"(.*?) \((.*)\)$", name)
    base, sub = (m.group(1), m.group(2)) if m else (name, None)
    flavour = None
    if "__" in base:
        base, flavour = base.split("__")
    special = {"ChenNotationERD": "ERD (Chen notation)", "GaneSarsonDFD": "DFD (Gane-Sarson)",
               "YourdonAndCoadDFD": "DFD (Yourdon & Coad)", "YourdonDeMarcoDFD": "DFD (Yourdon-DeMarco)",
               "ERDiagram": "Entity Relationship Diagram", "DataFlowDiagram": "Data Flow Diagram",
               "BasicPalette": "Basic Shapes", "SysMLBasicPalette": "SysML Basic",
               "CMMNDiagram": "CMMN Case Diagram", "EPCDiagram": "EPC Diagram",
               "PERTChart": "PERT Chart", "InteractionDiagram": "Sequence Diagram",
               "BusinessProcessDiagram": "BPMN Business Process", "ConversationDiagram": "BPMN Conversation",
               "ArchiMateNEXTDiagram": "ArchiMate NEXT", "ArchiMateDiagram": "ArchiMate",
               "WFAndroidPhoneDiagram": "Wireframe: Android Phone", "WFAndroidTabletDiagram": "Wireframe: Android Tablet",
               "WFDesktopDiagram": "Wireframe: Desktop", "WFIPadDiagram": "Wireframe: iPad",
               "WFIPhoneDiagram": "Wireframe: iPhone", "WFWebDiagram": "Wireframe: Web",
               "StateDiagram": "State Machine Diagram", "FreehandDiagram": "Freehand Drawing",
               "BusinessMotivationModelDiagram": "Business Motivation Model"}
    if base in special:
        label = special[base]
    else:
        label = base.replace("C4model", "C4 ").replace("SoaML", "SoaML ")
        label = re.sub(r"(?<=[a-z])(?=[A-Z])", " ", label).replace("  ", " ").replace("Soa ML", "SoaML").strip()
    if flavour: label += f" ({flavour})"
    if sub: label += f": {sub}"
    return label

ORDER = ["UML", "SysML", "Business", "Data", "Software Architecture",
         "Enterprise Architecture", "Wireframes & UI", "General"]
rows = []
for fn in sorted(os.listdir(src)):
    if not fn.endswith(".xml"): continue
    name = fn[:-4]
    if name in SKIP_DIAGRAMS: continue
    text = open(os.path.join(src, fn), encoding="utf-8").read()
    types = [t for t in re.findall(r'type="([^"]+)"', text) if not SKIP_TYPE.search(t)]
    if types:
        rows.append((ORDER.index(family(name)), family(name), pretty(name), types))
rows.sort(key=lambda r: (r[0], r[2]))
with open(out, "w", encoding="utf-8") as f:
    f.write("# family|diagram|element types (names from the original's palettes; outdated tools removed)\n")
    for _, fam, label, types in rows:
        f.write(f"{fam}|{label}|{' '.join(types)}\n")
print(len(rows), "diagram types,", sum(len(r[3]) for r in rows), "palette entries")
