//! Diagram types and their palette elements.
//!
//! `catalog.txt` holds only facts read from the original's palette definitions:
//! which diagram type offers which element types. Everything visual (shape,
//! connector style, size, colour) is decided here by our own naming rules.

use eframe::egui::{Color32, Vec2};
use std::collections::HashMap;

const CATALOG: &str = include_str!("catalog.txt");

/// How a node is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Rect,
    RoundRect,
    Stadium,
    Ellipse,
    DashedEllipse,
    DoubleEllipse,
    Diamond,
    DoubleDiamond,
    Hexagon,
    Octagon,
    Parallelogram,
    Trapezoid,
    ManualInput,
    TriangleDown,
    OffPage,
    Chevron,
    SendSignal,
    AcceptEvent,
    Hourglass,
    Delay,
    Display,
    StoredData,
    Document,
    MultiDocument,
    Cylinder,
    Pipe,
    Subroutine,
    InternalStorage,
    Classifier,
    Note,
    Annotation,
    Callout,
    Text,
    Package,
    Component,
    Node3D,
    Frame,
    Group,
    DashedRoundRect,
    SubProcess,
    DoubleRect,
    AssociativeEntity,
    OpenRect,
    PoolH,
    PoolV,
    Lifeline,
    /// A sequence-diagram actor: a small stick figure on top of a dashed lifeline.
    ActorLifeline,
    /// Sequence-diagram lifelines headed by a robustness icon instead of a box.
    BoundaryLifeline,
    ControlLifeline,
    EntityLifeline,
    Actor,
    Person,
    Boundary,
    Control,
    EntityIcon,
    InitialDot,
    Bullseye,
    CircleX,
    Circle,
    EventStart,
    EventIntermediate,
    EventEnd,
    Dot,
    HollowDot,
    Pin,
    Bar,
    Cross,
    Window,
    Button,
    Input,
    Checkbox,
    Radio,
    Combo,
    List,
    Toolbar,
    Progress,
    Slider,
    Image,
    HLine,
    Freehand,
}

/// Arrow-end decorations.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Head {
    None,
    Open,
    Filled,
    Hollow,
    Diamond,
    FilledDiamond,
    Circle,
    FilledCircle,
    Crow,
    Bar,
    CirclePlus,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Line {
    Solid,
    Dashed,
    Dotted,
    Thick,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EdgeStyle {
    pub line: Line,
    pub head: Head,
    pub tail: Head,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Node(Shape),
    Edge(EdgeStyle),
}

#[derive(Clone, Debug)]
pub struct ElementSpec {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub size: Vec2,
    pub fill: Color32,
    /// Keyword drawn above the name, e.g. «interface».
    pub keyword: Option<String>,
    /// Small symbol drawn inside markers (BPMN events, gateways...).
    pub glyph: Option<&'static str>,
    /// Starter text for the compartments of class-like shapes.
    pub body: String,
}

impl ElementSpec {
    pub fn is_edge(&self) -> bool {
        matches!(self.kind, Kind::Edge(_))
    }
    pub fn shape(&self) -> Shape {
        match self.kind {
            Kind::Node(s) => s,
            Kind::Edge(_) => Shape::Rect,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiagramType {
    pub family: String,
    pub name: String,
    pub elements: Vec<String>,
}

/// Extra words the new-diagram search also finds a type by, from the original's table in
/// `v.crr.an.f()` (vpplatform.jar), for the types VisualCraft has.
pub fn search_words(diagram: &str) -> &'static [&'static str] {
    const SYSML: &[&str] = &["sysml"];
    const SOAML: &[&str] = &["soa", "soaml"];
    match diagram {
        "Entity Relationship Diagram" => &["erd"],
        "Data Flow Diagram" => &["dfd"],
        "BPMN Business Process" | "BPMN Conversation" => &["bpd"],
        "Block Definition Diagram" | "Internal Block Diagram" | "Parametric Diagram" | "Requirement Diagram" => SYSML,
        "Sequence Diagram" => &["sd"],
        "State Machine Diagram" => &["stm"],
        "Activity Diagram" => &["act"],
        "Wireframe: iPhone" | "Wireframe: iPad" => &["ios"],
        "Business Motivation Model" => &["bmm"],
        "Process Map Diagram" => &["process map"],
        "Breakdown Structure" => &["breakdown"],
        "PERT Chart" => &["pertchart"],
        "Wireflow Diagram" => &["prototype"],
        d if d.starts_with("SoaML ") => SOAML,
        _ => &[],
    }
}

pub struct Catalog {
    pub families: Vec<String>,
    pub diagrams: Vec<DiagramType>,
    pub elements: HashMap<String, ElementSpec>,
}

impl Catalog {
    pub fn load() -> Self {
        let mut families: Vec<String> = Vec::new();
        let mut diagrams = Vec::new();
        let mut elements = HashMap::new();
        for line in CATALOG.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.splitn(3, '|');
            let (Some(family), Some(name), Some(types)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if !families.iter().any(|f| f == family) {
                families.push(family.to_string());
            }
            let mut list: Vec<String> = Vec::new();
            for t in types.split_whitespace() {
                elements
                    .entry(t.to_string())
                    .or_insert_with(|| classify(t, family));
                list.push(t.to_string());
            }
            // Nodes first, connectors after, each alphabetically by label.
            list.sort_by_key(|t| {
                let e = &elements[t];
                (e.is_edge(), e.label.to_lowercase())
            });
            list.dedup();
            diagrams.push(DiagramType {
                family: family.to_string(),
                name: name.to_string(),
                elements: list,
            });
        }
        Catalog {
            families,
            diagrams,
            elements,
        }
    }

    /// Whether a diagram type matches a search: its name, family or extra search words
    /// (`query` already lower-case).
    pub fn type_matches(d: &DiagramType, query: &str) -> bool {
        d.name.to_lowercase().contains(query) || d.family.to_lowercase().contains(query) || search_words(&d.name).iter().any(|w| w.contains(query))
    }

    /// Diagram types matching a search (`query` already lower-case), names that start with it
    /// first: the original's list picks the first name starting with the typed text
    /// (vpplatform.jar v.crr.p.a(KeyEvent) bytecode 0x0124-0x012e, `toLowerCase().startsWith`).
    pub fn search_types(&self, query: &str) -> Vec<&DiagramType> {
        let mut found: Vec<&DiagramType> = self.diagrams.iter().filter(|d| Self::type_matches(d, query)).collect();
        found.sort_by_key(|d| !d.name.to_lowercase().starts_with(query));
        found
    }

    pub fn diagram(&self, name: &str) -> Option<&DiagramType> {
        self.diagrams.iter().find(|d| d.name == name)
    }

    /// The spec for an element id; unknown ids (from newer files) fall back to a box.
    pub fn spec(&self, id: &str) -> ElementSpec {
        self.elements
            .get(id)
            .cloned()
            .unwrap_or_else(|| classify(id, "General"))
    }
}

// ---------------------------------------------------------------------------
// Naming rules
// ---------------------------------------------------------------------------

const PREFIXES: &[&str] = &[
    "ArchiMateNEXTImplementation",
    "ArchiMateNEXTMotivation",
    "ArchiMateNEXTStrategy",
    "ArchiMateNEXTTechnology",
    "ArchiMateNEXTApplication",
    "ArchiMateNEXTBusiness",
    "ArchiMateNEXTCommon",
    "ArchiMateNEXT",
    "ArchiMate",
    "C4model",
    "SoaML",
    "SysML",
    "CMMN",
    "BMM",
    "EPC",
    "ChenERD",
    "Flowchart",
    "WFAndroid",
    "WFBootstrap",
    "WFDesktop",
    "WFIOS",
    "WFIPad",
    "WFWeb",
    "WFD",
    "UIWeb",
    "GsDfd",
    "YcDfd",
    "YdDfd",
    "DF",
    "PERT",
    "PM",
    "OC",
    "UI",
];

/// "ArchiMateNEXTBusinessActor" -> "Business Actor"-ish readable label.
pub fn label_for(id: &str) -> String {
    let mut s = id.trim_end_matches('2').to_string();
    for p in PREFIXES {
        if let Some(rest) = s.strip_prefix(p) {
            if rest.chars().next().is_some_and(|c| c.is_uppercase()) {
                s = rest.to_string();
                break;
            }
        }
    }
    for (from, to) in [
        ("BPMN", "BPMN"),
        ("BMMRelationship", ""),
        ("BMM", ""),
        ("BP", ""),
        ("C4model", ""),
        ("SysML", ""),
        ("NOTE", "Note"),
        ("NARY", "N-ary"),
        ("XOR", "Xor"),
        ("AND", "And"),
        ("OR", "Or"),
        ("UI", ""),
    ] {
        if from != to {
            s = s.replace(from, to);
        }
    }
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || (prev.is_uppercase() && next_lower) {
                out.push(' ');
            }
        }
        out.push(c);
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        id.to_string()
    } else {
        out
    }
}

fn has(n: &str, words: &[&str]) -> bool {
    words.iter().any(|w| n.contains(w))
}

fn ends(n: &str, words: &[&str]) -> bool {
    words.iter().any(|w| n.ends_with(w))
}

const EDGE_EXACT: &[&str] = &[
    "FlowchartFlowline",
    "OCLine",
    "WFDLine",
    "Link",
    "Message",
    "ExceptionHandler",
    "Occurrence",
    "ArchiMateNetwork",
    "ArchiMateCommunicationPath",
    "ArchiMateDistributionNetwork",
    "ArchiMateNEXTCommonPath",
    "ArchiMateProvide",
    "SoaMLServiceChannel",
    "SoaMLExpose",
    "SoaMLCategorization",
    "PERTDependency",
    "Deployment",
    "Anchor",
    "ChenERDGeneralization",
    "Containment",
    "diagramContainment",
];

const NODE_EXACT: &[&str] = &[
    "ChenERDRelationship",
    "ChenERDWeakRelationship",
    "ChenERDAssociativeEntity",
    "ArchiMateNEXTTechnologyDistributionNetwork",
    "ArchiMateNEXTTechnologyCommunicationNetwork",
    "SoaMLServiceContractUse",
    "SoaMLServiceContract",
    "CollaborationOccurrence",
    "InformationItem",
    "LostFoundMessageEnd",
    "Gate",
    "InteractionOccurrence",
    "FlowchartOffPageLink",
    "FlowchartOnPageReference",
    "SoaMLMessageType",
    "TimeConstraint",
    "DeploymentSpecification",
    "SysMLFlowSpecification",
    "AssociationClass",
    "SysMLAssociationBlock",
    "ConversationParticipant",
    "Collaboration",
    "Collaboration2",
    "CollaborationSwimLane",
];

fn is_edge(n: &str) -> bool {
    if EDGE_EXACT.contains(&n) {
        return true;
    }
    if NODE_EXACT.contains(&n) {
        return false;
    }
    if ends(
        n,
        &[
            "Event", "Node", "Box", "Port", "Pin", "Item", "Entity", "Lane", "Pool", "Swimlane",
            "Task", "Process", "Class", "Block", "Property", "Junction", "Operator", "Gateway",
            "Requirement", "Container", "Component", "Activity", "Action", "Type", "Region",
        ],
    ) {
        return false;
    }
    if n.starts_with("Flowchart") || n.starts_with("WF") || n.starts_with("UI") {
        return false;
    }
    has(
        n,
        &[
            "Association", "Aggregation", "Composition", "Generalization", "Specialization",
            "Dependency", "Realization", "Abstraction", "Usage", "Import", "Access", "Derive",
            "Include", "Extend", "Flow", "Link", "Message", "Transition", "Relationship",
            "Connector", "Trace", "Refine", "Satisfy", "Verify", "Allocate", "Copy", "Permission",
            "Substitution", "Manifestation", "Instantiation", "Binding", "Represents",
            "Triggering", "Serving", "Assignment", "Influence", "UsedBy", "Participation",
            "OnPart", "Conform", "Serving",
        ],
    )
}

fn edge_style(n: &str) -> EdgeStyle {
    use Head::*;
    let s = |line, head, tail| EdgeStyle { line, head, tail };
    let bidirectional = n.contains("Bidirectional");
    if bidirectional {
        return s(Line::Solid, Filled, Filled);
    }
    if has(n, &["Generalization", "Specialization"]) {
        return s(Line::Solid, Hollow, None);
    }
    if has(n, &["Realization", "Realize", "Conform"]) {
        return s(Line::Dashed, Hollow, None);
    }
    if n.contains("Composition") {
        return s(Line::Solid, None, FilledDiamond);
    }
    if n.contains("Aggregation") {
        return s(Line::Solid, None, Diamond);
    }
    if has(n, &["Containment"]) {
        return s(Line::Solid, CirclePlus, None);
    }
    match n {
        "ManyToOneRelationship" => return s(Line::Solid, Bar, Crow),
        "OneToManyRelationship" => return s(Line::Solid, Crow, Bar),
        "ManyToManyRelationship" => return s(Line::Solid, Crow, Crow),
        "OneToOneRelationship" => return s(Line::Solid, Bar, Bar),
        "ChenERDTotalParticipation" => return s(Line::Thick, None, None),
        "BPMessageFlow" => return s(Line::Dashed, Hollow, Circle),
        "ArchiMateAssignment" | "ArchiMateNEXTAssignment" => {
            return s(Line::Solid, Filled, FilledCircle)
        }
        "Anchor" => return s(Line::Dashed, None, None),
        _ => {}
    }
    if has(n, &["BPAssociation", "TextAnnotation", "CMMNAssociation", "BusinessRuleAssociation"])
        || n.ends_with("Association") && n.starts_with("CMMN")
    {
        return s(Line::Dotted, None, None);
    }
    if has(n, &["BPDataAssociation", "CompensationAssociation", "Discretionary", "OnPart"]) {
        return s(Line::Dotted, Open, None);
    }
    if has(n, &["Return"]) {
        return s(Line::Dashed, Open, None);
    }
    if has(n, &["Create", "Destroy"]) && n.contains("Message") {
        return s(Line::Dashed, Open, None);
    }
    if has(n, &["Send", "Lost", "Uninterpreted"]) && n.contains("Message") {
        return s(Line::Solid, Open, None);
    }
    if has(
        n,
        &[
            "Dependency", "Usage", "Import", "Access", "Abstraction", "Derive", "Refine", "Trace",
            "Satisfy", "Verify", "Allocate", "Copy", "Include", "Extend", "Permission",
            "Substitution", "Deployment", "Manifestation", "Instantiation", "Binding",
            "Represents", "Occurrence", "Expose", "Influence", "Categorization", "InformationFlow",
            "Duration",
        ],
    ) {
        return s(Line::Dashed, Open, None);
    }
    if has(n, &["Serving", "UsedBy", "Provide"]) {
        return s(Line::Solid, Open, None);
    }
    if has(
        n,
        &[
            "Association", "OCLine", "WFDLine", "MindConnector", "BSConnector", "AttributeLink",
            "Participation", "StructuredConnector", "BindingConnector", "GenericConnector",
            "ConversationLink", "Network", "CommunicationPath", "Channel", "Path", "Anchor",
            "Link",
        ],
    ) && !has(n, &["Directional", "Mind"])
    {
        return s(Line::Solid, None, None);
    }
    if has(n, &["Flow", "Transition", "Triggering", "Message", "Mind", "Directional", "Dependency"])
    {
        return s(Line::Solid, Filled, None);
    }
    // Business motivation verbs, C4 relationships and the rest read as directed links.
    s(Line::Solid, Open, None)
}

fn node_shape(n: &str) -> Shape {
    use Shape::*;
    // Exact names first.
    let exact = match n {
        "InitialNode" | "InitialPseudoState" | "FlowchartStartCircle" => Some(InitialDot),
        "ActivityFinalNode" | "FinalState2" => Some(Bullseye),
        "FlowFinalNode" | "ExitPoint" | "FlowchartSummingJunction" => Some(CircleX),
        "Terminate" => Some(Cross),
        "EntryPoint" | "FlowchartOnPageReference" => Some(Circle),
        "Junction" | "ArchiMateJunction" | "ArchiMateNEXTAndJunction" | "Gate"
        | "LostFoundMessageEnd" => Some(Dot),
        "ArchiMateOrJunction" | "ArchiMateNEXTOrJunction" => Some(HollowDot),
        "DeepHistory" | "ShallowHistory" | "FlowchartOr" => Some(Circle),
        "DecisionNode" | "MergeNode" | "Choice" | "Merge" | "FlowchartDecision"
        | "ChenERDRelationship" | "WireflowDecisionNode" => Some(Diamond),
        "ChenERDWeakRelationship" => Some(DoubleDiamond),
        "ChenERDWeakEntity" => Some(DoubleRect),
        "ChenERDAssociativeEntity" => Some(AssociativeEntity),
        "ChenERDDerivedAttribute" => Some(DashedEllipse),
        "ChenERDMultivaluedAttribute" => Some(DoubleEllipse),
        "ForkNode" | "JoinNode" | "Fork" | "Join" => Some(Bar),
        "AcceptEventAction" | "PMReceive" | "ReceiveBPTask" => {
            if n == "ReceiveBPTask" {
                Some(RoundRect)
            } else {
                Some(AcceptEvent)
            }
        }
        "SendSignalAction" | "PMSend" => Some(SendSignal),
        "AcceptTimeEventAction" => Some(Hourglass),
        "PMProcess" => Some(Chevron),
        "FlowchartProcess" | "FlowchartInternalStorage" => {
            if n == "FlowchartProcess" {
                Some(Rect)
            } else {
                Some(InternalStorage)
            }
        }
        "FlowchartData" => Some(Parallelogram),
        "FlowchartDatabase" | "FlowchartHardDisk" => Some(Cylinder),
        "FlowchartDelay" => Some(Delay),
        "FlowchartDisplay" => Some(Display),
        "FlowchartDocument" | "FlowchartPaperTape" => Some(Document),
        "FlowchartMultipleDocuments" => Some(MultiDocument),
        "FlowchartManualInput" => Some(ManualInput),
        "FlowchartManualOperation" => Some(Trapezoid),
        "FlowchartMerge" => Some(TriangleDown),
        "FlowchartOffPageLink" => Some(OffPage),
        "FlowchartPredefinedProcess" => Some(Subroutine),
        "FlowchartPreparation" => Some(Hexagon),
        "FlowchartStoredData" => Some(StoredData),
        "FlowchartTerminator" | "FlowchartStartOval" | "Continuation" => Some(Stadium),
        "C4modelPerson" => Some(Person),
        "BoundaryInteractionLifeline" => Some(BoundaryLifeline),
        "BoundaryCommunicationLifeLine" => Some(Boundary),
        "ControlInteractionLifeline" => Some(ControlLifeline),
        "ControlCommunicationLifeLine" => Some(Control),
        "EntityInteractionLifeline" => Some(EntityLifeline),
        "EntityCommunicationLifeLine" => Some(EntityIcon),
        "InteractionLifeLine" => Some(Lifeline),
        "InteractionActor" => Some(ActorLifeline),
        "CommunicationLifeLine" => Some(Rect),
        "Node" | "DeviceNode" | "ExecutionEnvironmentNode" | "ArchiMateNode"
        | "ArchiMateNEXTTechnologyNode" | "C4modelDeploymentNode" | "C4modelInfrastructureNode"
        | "ArchiMateDevice" | "ArchiMateNEXTTechnologyDevice" => Some(Node3D),
        "Component" | "ArchiMateApplicationComponent" | "ArchiMateNEXTApplicationComponent" => {
            Some(Component)
        }
        "Package" | "Model" | "Subsystem" | "SoaMLCatalog" | "DirectoryC4modelContainer"
        | "CMMNCasePlanModel" | "RequirementModel" => Some(Package),
        "System" => Some(Group),
        "StorageC4modelContainer" | "BucketC4modelContainer" | "BPDataStore" | "DBView" => {
            if n == "DBView" {
                Some(Classifier)
            } else {
                Some(Cylinder)
            }
        }
        "BusC4modelContainer" => Some(Pipe),
        "UIC4modelContainer" => Some(Window),
        "MicroserviceC4modelContainer" | "BackendC4modelContainer" => Some(Hexagon),
        "Freehand" => Some(Freehand),
        "Rectangle" | "WFDRectangle" | "GraphicShape" => Some(Rect),
        "Oval" | "WFDOval" => Some(Ellipse),
        "Polygon" | "WFDPolygon" => Some(Hexagon),
        "ImageShape" => Some(Image),
        "Callout" => Some(Callout),
        "TextBox" | "TimeConstraint" | "WFAndroidRankingStar" => Some(Text),
        "Concurrent" => Some(DashedRoundRect),
        "UserStory" => Some(Note),
        "Part" | "Property" | "OCUnit" | "BSElement" => Some(if n == "OCUnit" {
            RoundRect
        } else {
            Rect
        }),
        "MindMapNode" => Some(Stadium),
        "PERTLane" => Some(PoolH),
        _ => None,
    };
    if let Some(s) = exact {
        return s;
    }
    // Events and gateways (BPMN, CMMN).
    if n.ends_with("BPStartEvent") {
        return EventStart;
    }
    if n.ends_with("BPIntermediateEvent") || n.contains("EventListener") {
        return EventIntermediate;
    }
    if n.ends_with("BPEndEvent") {
        return EventEnd;
    }
    if n.ends_with("BPGateway") {
        return Diamond;
    }
    if n == "CMMNEntryCriterion" || n == "CMMNExitCriterion" {
        return Diamond;
    }
    // Containers.
    if has(n, &["HorizontalSwimlane", "HorizontalBPPool", "CollaborationSwimLane", "BPPoolLane"]) {
        return PoolH;
    }
    if has(n, &["VerticalSwimlane", "VerticalBPPool"]) {
        return PoolV;
    }
    if has(
        n,
        &["CombinedFragment", "Frame", "InteractionOccurrence", "TimingFrame"],
    ) || n == "Interaction"
    {
        return if n.starts_with("WF") || n.starts_with("UI") {
            Window
        } else {
            Frame
        };
    }
    if has(n, &["Group", "Grouping", "SoftwareSystemScope", "PlanFragment"]) {
        return Group;
    }
    if has(
        n,
        &["Region", "StructuredActivity", "LoopNode", "ConditionalNode", "SequenceNode"],
    ) {
        return DashedRoundRect;
    }
    if n.contains("Stage") && n.starts_with("CMMN") {
        return Octagon;
    }
    if has(n, &["SubProcess", "CallActivity", "ChoreographySubProcess"]) {
        return SubProcess;
    }
    // Wireframe and UI controls.
    if n.starts_with("WF") || n.starts_with("UI") {
        return ui_shape(n);
    }
    // Notes and annotations.
    if has(n, &["NOTE", "BrainstormNote", "Rationale", "Problem", "Constraint"])
        && !n.contains("Block")
        && !n.contains("Property")
        && !n.contains("Parameter")
    {
        return Note;
    }
    if n.contains("TextAnnotation") {
        return Annotation;
    }
    if has(
        n,
        &["DataObject", "DataInput", "DataOutput", "CaseFileItem", "Deliverable", "Representation"],
    ) && !n.starts_with("ArchiMateNEXTApplication")
    {
        return Document;
    }
    if n.contains("Actor") || n.contains("Stakeholder") {
        return Actor;
    }
    if n == "UseCase" || has(n, &["Attribute"]) && n.starts_with("ChenERD") {
        return Ellipse;
    }
    if has(n, &["Collaboration", "ServiceContract", "ServicesArchitecture"]) && !n.contains("ArchiMate") {
        return DashedEllipse;
    }
    if has(n, &["Pin", "Port", "ExpansionNode", "ConstraintParameter"]) {
        return Pin;
    }
    if has(n, &["History"]) {
        return Circle;
    }
    // Data flow diagrams.
    if n.starts_with("YcDfd") || n.starts_with("YdDfd") {
        if n.ends_with("Process") {
            return Ellipse;
        }
    }
    if n.ends_with("DataStore") || n == "DataStoreNode" && false {
        return OpenRect;
    }
    if n.ends_with("Process") && has(n, &["Dfd", "DF"]) {
        return RoundRect;
    }
    if n.ends_with("ExternalEntity") {
        return Rect;
    }
    // EPC.
    if n == "EPCEvent" || n == "EPCProcessPath" {
        return Hexagon;
    }
    if n.starts_with("EPC") && n.ends_with("Operator") {
        return Circle;
    }
    if n == "EPCOrganizationUnit" || n == "EPCRole" {
        return Ellipse;
    }
    // ArchiMate.
    if n.starts_with("ArchiMate") {
        if n.ends_with("Service") {
            return Stadium;
        }
        if has(
            n,
            &["Process", "Function", "Interaction", "ValueStream", "WorkPackage", "Event", "CourseOfAction"],
        ) {
            return RoundRect;
        }
        if has(n, &["Meaning", "Value"]) && !n.contains("ValueStream") {
            return Ellipse;
        }
        if has(
            n,
            &["Driver", "Assessment", "Goal", "Outcome", "Principle", "Requirement", "Constraint"],
        ) {
            return Octagon;
        }
        if n.contains("Gap") {
            return Ellipse;
        }
        if n.contains("Artifact") {
            return Note;
        }
        if has(n, &["Interface"]) {
            return Rect;
        }
        return Rect;
    }
    if n.starts_with("C4model") {
        return RoundRect;
    }
    // Conversation and CMMN odds and ends.
    if n.contains("Conversation") && n != "ConversationParticipant" {
        return Hexagon;
    }
    if n == "CMMNMilestonePlanItem" {
        return Stadium;
    }
    if n == "CMMNPlanningTable" {
        return Rect;
    }
    // Class-like things with compartments.
    if has(
        n,
        &[
            "Class", "Interface", "Enumeration", "Primitive", "Stereotype", "Signal", "Block",
            "ValueType", "QuantityKind", "Unit", "InstanceSpecification", "DBTable", "Requirement",
            "TestCase", "Participant", "Agent", "Provider", "Consumer", "Capability", "Category",
            "MessageType", "FlowSpecification", "DeploymentSpecification", "Artifact",
            "InformationItem", "Glossary", "RestResource", "Milestone", "PERTTask", "BusinessRule",
        ],
    ) && !n.contains("Property")
    {
        return Classifier;
    }
    if has(n, &["Property", "BoundReference", "Role", "Occurrence"]) {
        return Rect;
    }
    // Tasks, actions, activities, states, functions.
    if has(
        n,
        &["Task", "Action", "Activity", "State", "Function", "Choreography", "Process"],
    ) {
        return RoundRect;
    }
    if n.starts_with("BMM") {
        if has(n, &["Vision", "Goal", "Objective", "Mission"]) {
            return Ellipse;
        }
        if has(n, &["Assessment", "Risk", "PotentialReward"]) {
            return Hexagon;
        }
        if has(n, &["Influencer", "Organization"]) {
            return Octagon;
        }
        return RoundRect;
    }
    if n.ends_with("Node") || n == "ObjectNode" {
        return Rect;
    }
    if n == "FactType" || n == "NARY" {
        return Rect;
    }
    Rect
}

fn ui_shape(n: &str) -> Shape {
    use Shape::*;
    if has(n, &["ScrollBar", "Slider", "SeekBar"]) {
        return Slider;
    }
    if has(n, &["Progress"]) {
        return Progress;
    }
    if has(n, &["CheckBox", "Switch", "Toggle"]) && !n.contains("ToggleButton") {
        return Checkbox;
    }
    if has(n, &["Radio"]) {
        return Radio;
    }
    if has(n, &["ComboBox", "Dropdown", "Picker", "Spinner"]) {
        return Combo;
    }
    if has(n, &["Button", "Submit", "Reset", "Badge"]) && !n.contains("ButtonGroup") {
        return Button;
    }
    if has(
        n,
        &["TextField", "Password", "TextInput", "TextArea", "SearchBar", "InputGroup", "FileInput", "Stepper"],
    ) {
        return Input;
    }
    if has(n, &["Label", "Toasts", "Annotation"]) {
        return if n.contains("Annotation") { Note } else { Text };
    }
    if has(
        n,
        &["List", "Table", "Tree", "GridView", "CollectionView"],
    ) {
        return List;
    }
    if has(
        n,
        &["Menu", "Toolbar", "Breadcrumb", "Segmented", "ButtonGroup", "PageControl", "TabbedHeader", "Tab"],
    ) {
        return Toolbar;
    }
    if has(n, &["Image"]) {
        return Image;
    }
    if has(n, &["Separator", "SplitBar"]) {
        return HLine;
    }
    Window
}

/// Creation sizes read from the original's shape-definition classes (see MECHANICS.md).
/// A shape starts at its creation size, or at its base size when no creation size is set
/// (rule in v.ceq.rw.a(lv, ro)). Element kinds without an entry here use `default_size`.
fn original_size(n: &str) -> Option<Vec2> {
    let v = |w: f32, h: f32| Some(Vec2::new(w, h));
    match n {
        "Class" => v(80.0, 40.0),                                   // v.dkf.au
        "BPTask" => v(50.0, 40.0),                                  // v.djn.td
        "BPSubProcess" => v(100.0, 40.0),                           // v.djn.qr
        _ if n.ends_with("BPGateway") => v(40.0, 40.0),             // v.djn.dm
        "InteractionLifeLine" => v(70.0, 150.0),                    // v.dmb.ka
        "CommunicationLifeLine" | "Part" | "WireflowNode" => v(70.0, 40.0), // v.dkj.r, v.dkm.al, v.dou.b
        "Node" => v(80.0, 50.0),                                    // v.dkz.ag
        "C4modelContainer" => v(140.0, 100.0),                      // v.djx.s
        "AcceptEventAction" => v(40.0, 40.0),                       // v.dif.d
        "ActivityParameterNode" => v(70.0, 30.0),                   // v.dif.ch
        "Collaboration2" => v(340.0, 220.0),                        // v.dnr.bs
        "ImageShape" => v(70.0, 70.0),                              // v.dkq.qf
        "BMMAsset" => v(120.0, 50.0),                               // v.djl.m
        "BMMExternalInfluencer" | "BMMInfluencingOrganization" => v(240.0, 60.0), // v.djl.an, v.djl.aw
        _ => None,
    }
}

fn default_size(shape: Shape, n: &str) -> Vec2 {
    use Shape::*;
    let v = |w: f32, h: f32| Vec2::new(w, h);
    match shape {
        Classifier => {
            if n.contains("Requirement") || n.contains("TestCase") {
                v(180.0, 90.0)
            } else {
                v(160.0, 100.0)
            }
        }
        Rect | RoundRect | Hexagon | Octagon | Subroutine | InternalStorage | Parallelogram
        | Trapezoid | ManualInput | Delay | Display | StoredData | Chevron | SendSignal
        | AcceptEvent | DoubleRect => v(130.0, 60.0),
        Stadium => v(130.0, 50.0),
        Ellipse | DashedEllipse | DoubleEllipse => v(140.0, 64.0),
        Diamond | DoubleDiamond => {
            if n.contains("BPGateway") || n.contains("Criterion") {
                if n.contains("Criterion") {
                    v(16.0, 24.0)
                } else {
                    v(44.0, 44.0)
                }
            } else if n.starts_with("Flowchart") || n.starts_with("ChenERD") {
                v(120.0, 70.0)
            } else {
                v(36.0, 36.0)
            }
        }
        AssociativeEntity => v(140.0, 70.0),
        TriangleDown | OffPage => v(60.0, 50.0),
        Hourglass => v(30.0, 40.0),
        Document | MultiDocument => v(120.0, 70.0),
        Cylinder => v(100.0, 80.0),
        Pipe => v(200.0, 50.0),
        Note => v(150.0, 70.0),
        Annotation => v(130.0, 50.0),
        Callout => v(150.0, 80.0),
        Text => v(130.0, 30.0),
        Package => v(200.0, 140.0),
        Component => v(160.0, 80.0),
        Node3D => v(190.0, 120.0),
        Frame => v(340.0, 220.0),
        Group | DashedRoundRect => v(320.0, 200.0),
        SubProcess => v(150.0, 80.0),
        OpenRect => v(140.0, 44.0),
        PoolH => v(640.0, 180.0),
        PoolV => v(220.0, 480.0),
        Lifeline => v(120.0, 320.0),
        ActorLifeline => v(40.0, 320.0),
        BoundaryLifeline | ControlLifeline | EntityLifeline => v(120.0, 320.0),
        Actor => v(40.0, 80.0),
        Person => v(140.0, 120.0),
        Boundary | Control | EntityIcon => v(56.0, 48.0),
        InitialDot => v(24.0, 24.0),
        Bullseye | CircleX | Circle | Cross => v(30.0, 30.0),
        // BPMN events: base size 20x20 set in their shared parent v.djn.df (no creation size),
        // which the original's saved projects also store.
        EventStart | EventIntermediate | EventEnd => v(20.0, 20.0),
        Dot | HollowDot => v(14.0, 14.0),
        Pin => v(16.0, 16.0),
        Bar => v(120.0, 8.0),
        Window => {
            if has(n, &["Phone", "IOS"]) {
                v(220.0, 380.0)
            } else {
                v(320.0, 220.0)
            }
        }
        Button => v(110.0, 34.0),
        Input => v(190.0, 32.0),
        Checkbox | Radio => v(130.0, 24.0),
        Combo => v(170.0, 32.0),
        List => v(190.0, 150.0),
        Toolbar => v(320.0, 34.0),
        Progress => v(190.0, 16.0),
        Slider => v(190.0, 22.0),
        Image => v(150.0, 110.0),
        HLine => v(220.0, 6.0),
        Freehand => v(120.0, 60.0),
    }
}

/// Fill colours: a calm, modern palette per diagram family and ArchiMate layer.
fn fill_for(n: &str, family: &str, shape: Shape) -> Color32 {
    use Shape::*;
    let rgb = Color32::from_rgb;
    match shape {
        InitialDot | Bullseye | Bar | Dot | Cross => return rgb(30, 41, 59),
        Text | Annotation | HollowDot | Freehand | HLine => return Color32::TRANSPARENT,
        Group | Frame | DashedRoundRect => return Color32::from_rgba_unmultiplied(148, 163, 184, 18),
        _ => {}
    }
    if n.contains("BrainstormNote") {
        return match n {
            _ if n.starts_with("Blue") => rgb(191, 219, 254),
            _ if n.starts_with("Green") => rgb(187, 247, 208),
            _ if n.starts_with("Orange") => rgb(254, 215, 170),
            _ if n.starts_with("Purple") => rgb(233, 213, 255),
            _ if n.starts_with("Red") => rgb(254, 202, 202),
            _ => rgb(254, 240, 138),
        };
    }
    if shape == Note {
        return rgb(254, 249, 195);
    }
    if n.starts_with("ArchiMate") {
        if has(n, &["Business", "Contract", "Product", "Representation"]) {
            return rgb(255, 245, 181);
        }
        if has(n, &["Application", "DataObject"]) {
            return rgb(181, 230, 255);
        }
        if has(
            n,
            &["Technology", "Infrastructure", "Node", "Device", "SystemSoftware", "Artifact", "Network",
              "CommunicationPath", "Equipment", "Facility", "Material", "Distribution"],
        ) {
            return rgb(201, 238, 190);
        }
        if has(
            n,
            &["Stakeholder", "Driver", "Assessment", "Goal", "Outcome", "Principle", "Requirement",
              "Constraint", "Meaning", "Value", "Motivation"],
        ) && !n.contains("ValueStream")
        {
            return rgb(220, 210, 255);
        }
        if has(n, &["Resource", "Capability", "CourseOfAction", "ValueStream", "Strategy"]) {
            return rgb(245, 222, 188);
        }
        if has(n, &["WorkPackage", "Deliverable", "Implementation", "Plateau", "Gap"]) {
            return rgb(255, 214, 224);
        }
        if n.contains("Location") {
            return rgb(255, 222, 180);
        }
        return rgb(235, 238, 245);
    }
    if n.starts_with("C4model") {
        return match n {
            "C4modelPerson" => rgb(30, 64, 175),
            _ if n.contains("SoftwareSystem") => rgb(59, 130, 246),
            _ if n.contains("Component") => rgb(147, 197, 253),
            _ if n.contains("Node") => rgb(241, 245, 249),
            _ => rgb(96, 165, 250),
        };
    }
    match family {
        // DefaultShapeBackground in the original: new Color(122, 207, 245) in v.ddg.r.<clinit>.
        "UML" => rgb(122, 207, 245),
        "SysML" => rgb(219, 234, 254),
        "Business" => {
            if has(n, &["Event"]) {
                rgb(220, 252, 231)
            } else if n.contains("Gateway") {
                rgb(254, 243, 199)
            } else {
                rgb(237, 233, 254)
            }
        }
        "Data" => rgb(204, 251, 241),
        "Software Architecture" => rgb(224, 242, 254),
        "Wireframes & UI" => rgb(255, 255, 255),
        _ => {
            if n.starts_with("Flowchart") {
                rgb(219, 234, 254)
            } else {
                rgb(241, 245, 249)
            }
        }
    }
}

fn keyword_for(n: &str) -> Option<String> {
    let k = match n {
        "InterfaceClass" | "StructuredInterface" | "SoaMLInterface" => "interface",
        "Enumeration" => "enumeration",
        "Primitive" => "primitive",
        "Stereotype" => "stereotype",
        "Requirement" => "requirement",
        "TestCase" => "testCase",
        "Artifact" | "ArchiMateArtifact" => "artifact",
        "DeploymentSpecification" => "deployment spec",
        "Subsystem" => "subsystem",
        "Model" => "model",
        "DeviceNode" => "device",
        "ExecutionEnvironmentNode" => "executionEnvironment",
        "SysMLSignal" => "signal",
        "SysMLValueType" => "valueType",
        "SysMLQuantityKind" => "quantityKind",
        "SysMLUnit" => "unit",
        "SysMLInterfaceBlock" => "interfaceBlock",
        "SysMLConstraintBlock" => "constraint",
        "SysMLFlowSpecification" => "flowSpecification",
        "SysMLView" => "view",
        "SysMLViewpoint" => "viewpoint",
        "DBTable" => "table",
        "DBView" => "view",
        "InformationItem" => "information",
        "SoaMLServiceInterface" => "serviceInterface",
        "SoaMLParticipant" | "SoaMLInternalParticipant" | "SoaMLExternalParticipant" => "participant",
        "SoaMLAgent" => "agent",
        "SoaMLProvider" => "provider",
        "SoaMLConsumer" => "consumer",
        "SoaMLCapability" => "capability",
        "SoaMLMessageType" => "messageType",
        "SoaMLCategory" => "category",
        "RestResource" => "REST resource",
        "C4modelSoftwareSystem" => "Software System",
        "C4modelComponent" => "Component",
        "C4modelPerson" => "Person",
        _ if n.ends_with("C4modelContainer") => "Container",
        _ if n.starts_with("SysML") && n.ends_with("Block") => "block",
        _ if n.ends_with("SysMLBlock") => "block",
        _ => return None,
    };
    if n.starts_with("C4model") {
        Some(format!("[{k}]"))
    } else {
        Some(format!("«{k}»"))
    }
}

/// A marker drawn inside a shape: `@name` is vector art from `shapes::marker`, anything else is text.
fn glyph_for(n: &str) -> Option<&'static str> {
    let g = if n.starts_with("ANDBP") || n.starts_with("Parallel") {
        "@plus"
    } else if n.starts_with("ORBP") {
        "@ring"
    } else if n.starts_with("DataBasedXOR") {
        "@cross"
    } else if n.starts_with("EventBasedXOR") {
        "@pentagon"
    } else if n.starts_with("ComplexBP") {
        "@asterisk"
    } else if n.starts_with("Message") && n.contains("BP") {
        "@envelope"
    } else if n.starts_with("Timer") || n.contains("TimerEvent") {
        "@clock"
    } else if n.starts_with("Error") {
        "@bolt"
    } else if n.starts_with("Signal") {
        "@triangle"
    } else if n.starts_with("Escalation") {
        "@escalation"
    } else if n.starts_with("Compensation") {
        "@rewind"
    } else if n.starts_with("Cancel") {
        "@cross"
    } else if n.starts_with("Terminate") && n.contains("BP") {
        "@disc"
    } else if n.starts_with("Link") && n.contains("BP") {
        "@arrow"
    } else if n.starts_with("Multiple") {
        "@pentagon"
    } else if n.starts_with("Rule") {
        "@rule"
    } else if n == "DeepHistory" {
        "H*"
    } else if n == "ShallowHistory" {
        "H"
    } else if n == "FlowchartOr" {
        "@plus"
    } else if n == "EPCAndOperator" {
        "@and"
    } else if n == "EPCOrOperator" {
        "@or"
    } else if n == "EPCXOROperator" {
        "XOR"
    } else if n == "WFAndroidRankingStar" {
        "@stars"
    } else if n == "CMMNUserEventListenerPlanItem" {
        "@person"
    } else {
        return None;
    };
    Some(g)
}

fn body_for(n: &str, shape: Shape) -> String {
    if shape != Shape::Classifier {
        return String::new();
    }
    match n {
        "Class" | "AssociationClass" | "StructuredClass" => "+ attribute : Type\n--\n+ operation() : void",
        "InterfaceClass" | "StructuredInterface" => "--\n+ operation() : void",
        "Enumeration" => "LITERAL_A\nLITERAL_B",
        "DBTable" => "PK  id : int\n    name : varchar(255)",
        "Requirement" => "id = \"REQ-1\"\ntext = \"The system shall …\"",
        _ if n.contains("Block") => "parts\n--\nvalues",
        _ => "",
    }
    .to_string()
}

pub fn classify(n: &str, family: &str) -> ElementSpec {
    let kind = if is_edge(n) {
        Kind::Edge(edge_style(n))
    } else {
        Kind::Node(node_shape(n))
    };
    let shape = match kind {
        Kind::Node(s) => s,
        Kind::Edge(_) => Shape::Rect,
    };
    ElementSpec {
        id: n.to_string(),
        label: label_for(n),
        kind,
        size: original_size(n).unwrap_or_else(|| default_size(shape, n)),
        fill: fill_for(n, family, shape),
        keyword: keyword_for(n),
        glyph: glyph_for(n),
        body: body_for(n, shape),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_diagram_has_a_node_to_place() {
        let c = Catalog::load();
        assert!(c.diagrams.len() >= 70);
        for d in &c.diagrams {
            assert!(
                d.elements.iter().any(|e| !c.elements[e].is_edge()),
                "{} has no nodes",
                d.name
            );
        }
    }

    #[test]
    fn known_kinds() {
        let c = Catalog::load();
        assert!(c.spec("Generalization").is_edge());
        assert!(c.spec("BPSequenceFlow").is_edge());
        assert!(!c.spec("ChenERDRelationship").is_edge());
        assert!(!c.spec("MessageBPStartEvent").is_edge());
        assert!(!c.spec("FlowchartOffPageLink").is_edge());
        assert_eq!(c.spec("Class").shape(), Shape::Classifier);
        assert_eq!(c.spec("UseCase").shape(), Shape::Ellipse);
        assert_eq!(label_for("ArchiMateNEXTBusinessActor"), "Actor");
        assert_eq!(label_for("UseCase"), "Use Case");
        // Search words from the original's new-diagram dialog.
        let found = |q: &str| c.diagrams.iter().filter(|d| Catalog::type_matches(d, q)).map(|d| d.name.as_str()).collect::<Vec<_>>();
        assert!(found("erd").contains(&"Entity Relationship Diagram"));
        assert!(found("stm").contains(&"State Machine Diagram"));
        assert_eq!(found("sysml").len(), 7);
        // Names starting with the search come first (the original's startsWith pick).
        for q in ["state", "act", "seq", "class"] {
            let top = c.search_types(q);
            assert!(top.first().is_some_and(|d| d.name.to_lowercase().starts_with(q)), "{q}: {:?}", top.first().map(|d| &d.name));
        }
        // Every search word belongs to a type the catalog has.
        let words = ["Entity Relationship Diagram", "Data Flow Diagram", "BPMN Business Process", "BPMN Conversation", "Block Definition Diagram", "Internal Block Diagram", "Parametric Diagram", "Requirement Diagram", "Sequence Diagram", "State Machine Diagram", "Activity Diagram", "Wireframe: iPhone", "Wireframe: iPad", "Business Motivation Model", "Process Map Diagram", "Breakdown Structure", "PERT Chart", "Wireflow Diagram"];
        assert!(words.iter().all(|w| c.diagram(w).is_some()), "renamed diagram type");
    }
}

