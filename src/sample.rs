//! The project shown on first start, so the editor never opens empty.

use crate::catalog::Catalog;
use crate::model::{Diagram, Edge, Node, Project};

struct Builder<'a> {
    p: &'a mut Project,
    cat: &'a Catalog,
    d: Diagram,
}

impl<'a> Builder<'a> {
    fn new(p: &'a mut Project, cat: &'a Catalog, name: &str, kind: &str) -> Self {
        let id = p.new_id();
        Builder { p, cat, d: Diagram::new(id, name.into(), kind.into()) }
    }
    fn node(&mut self, elem: &str, name: &str, x: f32, y: f32, body: Option<&str>, size: Option<(f32, f32)>) -> u64 {
        let spec = self.cat.spec(elem);
        let id = self.p.new_id();
        let (w, h) = size.unwrap_or((spec.size.x, spec.size.y));
        self.d.nodes.push(Node {
            id,
            elem: elem.into(),
            name: name.into(),
            stereotype: String::new(),
            body: body.map(str::to_string).unwrap_or(spec.body),
            doc: String::new(),
            rect: [x, y, w, h],
            fill: None,
            props: vec![],
            link: None,
        });
        id
    }
    fn edge(&mut self, elem: &str, from: u64, to: u64, name: &str, labels: (&str, &str)) {
        let id = self.p.new_id();
        self.d.edges.push(Edge {
            id,
            elem: elem.into(),
            from,
            to,
            name: name.into(),
            doc: String::new(),
            from_label: labels.0.into(),
            to_label: labels.1.into(),
            route: vec![],
            label_offsets: Default::default(), style: None,
        });
    }
    fn finish(self) {
        self.p.diagrams.push(self.d);
    }
}

/// Bigger examples, written in PlantUML and laid out by the importer.
const LIBRARY_CLASSES: &str = "@startuml
abstract class Item {
  - id : String
  - title : String
  - year : int
  + isAvailable() : bool
}
class Book {
  - isbn : String
  - pages : int
}
class Magazine {
  - issue : int
}
class DVD {
  - minutes : int
}
class Copy {
  - barcode : String
  - shelf : String
  + checkOut(m : Member) : Loan
}
class Member {
  - name : String
  - email : String
  - joined : Date
  + borrow(c : Copy) : Loan
  + reserve(i : Item) : Reservation
}
class Loan {
  - start : Date
  - due : Date
  - returned : Date
  + isOverdue() : bool
  + fine() : Money
}
class Reservation {
  - placed : Date
  + notify() : void
}
class Librarian {
  - staffNo : String
  + approve(l : Loan) : void
}
class Branch {
  - name : String
  - address : String
}
interface Notifier {
  + send(to : Member, text : String) : void
}
class EmailNotifier {
  + send(to : Member, text : String) : void
}
enum LoanStatus {
  ACTIVE
  RETURNED
  OVERDUE
}
Item <|-- Book
Item <|-- Magazine
Item <|-- DVD
Item \"1\" *-- \"1..*\" Copy : copies
Branch \"1\" o-- \"*\" Copy : holds
Member \"1\" -- \"0..*\" Loan : borrows
Copy \"1\" -- \"0..*\" Loan
Member \"1\" -- \"0..*\" Reservation : places
Reservation \"*\" -- \"1\" Item
Librarian \"*\" -- \"1\" Branch : works at
Loan ..> LoanStatus
Notifier <|.. EmailNotifier
Reservation ..> Notifier : uses
@enduml";

const LOAN_SEQUENCE: &str = "@startuml
actor Member
boundary KioskUI
control LoanController
entity Catalog
entity LoanRepo
database Database
Member -> KioskUI : scanCard(cardNo)
KioskUI -> LoanController : identify(cardNo)
LoanController -> Database : findMember(cardNo)
Database --> LoanController : member
LoanController --> KioskUI : welcome(member)
Member -> KioskUI : scanItem(barcode)
KioskUI -> LoanController : borrow(barcode)
LoanController -> Catalog : findCopy(barcode)
Catalog -> Database : query(barcode)
Database --> Catalog : copy
Catalog --> LoanController : copy
LoanController -> LoanRepo : create(member, copy)
LoanRepo -> Database : insert(loan)
Database --> LoanRepo : ok
LoanRepo --> LoanController : loan
LoanController --> KioskUI : receipt(loan)
KioskUI --> Member : printReceipt()
@enduml";

const RETURN_ACTIVITY: &str = "@startuml
start
:Scan returned item;
if (Item found?) then (yes)
  :Close the loan;
  if (Returned late?) then (yes)
    :Calculate fine;
    :Add fine to member account;
  else (no)
  endif
  if (Item reserved?) then (yes)
    :Hold item for next member;
    :Send pickup notice;
  else (no)
    :Return item to shelf;
  endif
else (no)
  :Ask staff to check the item;
endif
:Print return receipt;
stop
@enduml";

/// Move each shape to where `at` says (by shape and position in the list), keeping its size.
fn place(d: &mut Diagram, at: impl Fn(&Node, usize) -> Option<(f32, f32)>) {
    for i in 0..d.nodes.len() {
        if let Some((x, y)) = at(&d.nodes[i], i) {
            d.nodes[i].rect[0] = x;
            d.nodes[i].rect[1] = y;
        }
    }
}

pub fn sample_project(cat: &Catalog) -> Project {
    let big = [
        ("Library system – classes", LIBRARY_CLASSES),
        ("Borrowing a book – sequence", LOAN_SEQUENCE),
        ("Returning a book – activity", RETURN_ACTIVITY),
    ];
    let mut p = crate::interop::plantuml_project("Sample project", &big, cat).expect("the bigger examples are valid PlantUML");
    let bigger = p.diagrams.len();
    // Tidier than the automatic layout: classes in three rows, the activity in two columns.
    let classes = [
        ("Librarian", 40.0, 40.0), ("Member", 300.0, 40.0), ("Reservation", 620.0, 40.0), ("Notifier", 840.0, 40.0),
        ("Branch", 70.0, 240.0), ("Loan", 340.0, 240.0), ("Item", 600.0, 240.0), ("EmailNotifier", 840.0, 240.0),
        ("LoanStatus", 60.0, 460.0), ("Copy", 280.0, 460.0), ("Book", 560.0, 460.0), ("Magazine", 710.0, 460.0), ("DVD", 850.0, 460.0),
    ];
    place(&mut p.diagrams[0], |n, _| classes.iter().find(|(name, _, _)| *name == n.name).map(|(_, x, y)| (*x, *y)));
    // In the importer's order: start, scan, found?, close, late?, fine, add fine, merge, reserved?,
    // hold, notice, shelf, merge, ask staff, merge, receipt, end.
    let steps = [
        (365.0, 20.0), (305.0, 90.0), (325.0, 200.0), (315.0, 290.0), (315.0, 400.0), (555.0, 470.0), (515.0, 570.0), (360.0, 680.0), (315.0, 770.0),
        (520.0, 850.0), (545.0, 950.0), (295.0, 850.0), (360.0, 1050.0), (770.0, 1130.0), (360.0, 1140.0), (295.0, 1220.0), (365.0, 1320.0),
    ];
    place(&mut p.diagrams[2], |_, i| steps.get(i).copied());
    p.diagrams[2].connectors = crate::model::ConnectorStyle::Rectilinear;

    let mut b = Builder::new(&mut p, cat, "Online shop – domain model", "Class Diagram");
    let customer = b.node("Class", "Customer", 80.0, 60.0, Some("- name : String\n- email : String\n--\n+ placeOrder() : Order"), Some((200.0, 120.0)));
    let order = b.node("Class", "Order", 420.0, 60.0, Some("- number : int\n- date : Date\n--\n+ total() : Money\n+ ship() : void"), Some((200.0, 135.0)));
    let line = b.node("Class", "OrderLine", 420.0, 290.0, Some("- quantity : int\n--\n+ subtotal() : Money"), Some((200.0, 105.0)));
    let product = b.node("Class", "Product", 760.0, 290.0, Some("- title : String\n- price : Money"), Some((190.0, 90.0)));
    let payable = b.node("InterfaceClass", "Payable", 760.0, 60.0, Some("--\n+ pay(amount : Money) : bool"), Some((190.0, 95.0)));
    let vip = b.node("Class", "VipCustomer", 80.0, 290.0, Some("- discount : Percent"), Some((200.0, 80.0)));
    let note = b.node("NOTE", "Orders over 100 € ship for free.", 80.0, 450.0, None, Some((200.0, 60.0)));
    b.edge("Association", customer, order, "places", ("1", "0..*"));
    b.edge("Composition", order, line, "", ("1", "1..*"));
    b.edge("Association", line, product, "", ("*", "1"));
    b.edge("Realization", order, payable, "", ("", ""));
    b.edge("Generalization", vip, customer, "", ("", ""));
    b.edge("Anchor", note, vip, "", ("", ""));
    b.finish();

    let mut b = Builder::new(&mut p, cat, "Checkout process", "BPMN Business Process");
    let pool = b.node("HorizontalBPPool", "Online shop", 40.0, 40.0, None, Some((900.0, 200.0)));
    let _ = pool;
    let start = b.node("BPStartEvent", "Cart ready", 110.0, 122.0, None, None);
    let pay = b.node("BPTask", "Take payment", 210.0, 110.0, None, Some((130.0, 60.0)));
    let gw = b.node("DataBasedXORBPGateway", "Paid?", 400.0, 118.0, None, None);
    let ship = b.node("BPTask", "Ship order", 510.0, 70.0, None, Some((130.0, 60.0)));
    let cancel = b.node("BPTask", "Cancel order", 510.0, 160.0, None, Some((130.0, 60.0)));
    let end = b.node("BPEndEvent", "Done", 720.0, 122.0, None, None);
    b.edge("BPSequenceFlow", start, pay, "", ("", ""));
    b.edge("BPSequenceFlow", pay, gw, "", ("", ""));
    b.edge("BPSequenceFlow", gw, ship, "yes", ("", ""));
    b.edge("BPSequenceFlow", gw, cancel, "no", ("", ""));
    b.edge("BPSequenceFlow", ship, end, "", ("", ""));
    b.edge("BPSequenceFlow", cancel, end, "", ("", ""));
    b.finish();

    let mut b = Builder::new(&mut p, cat, "Shopper use cases", "Use Case Diagram");
    let sys = b.node("System", "Online shop", 220.0, 40.0, None, Some((340.0, 300.0)));
    let _ = sys;
    let shopper = b.node("Actor", "Shopper", 80.0, 140.0, None, None);
    let browse = b.node("UseCase", "Browse catalog", 320.0, 80.0, None, None);
    let buy = b.node("UseCase", "Buy products", 320.0, 180.0, None, None);
    let login = b.node("UseCase", "Sign in", 320.0, 270.0, None, None);
    b.edge("Association", shopper, browse, "", ("", ""));
    b.edge("Association", shopper, buy, "", ("", ""));
    b.edge("Include", buy, login, "", ("", ""));
    b.finish();

    // An overview whose packages open the bigger diagrams.
    let mut b = Builder::new(&mut p, cat, "Library system – packages", "Package Diagram");
    let domain = b.node("Package", "Domain model", 300.0, 40.0, None, Some((200.0, 110.0)));
    let borrowing = b.node("Package", "Borrowing", 120.0, 240.0, None, Some((200.0, 110.0)));
    let returns = b.node("Package", "Returns", 480.0, 240.0, None, Some((200.0, 110.0)));
    b.edge("Dependency", borrowing, domain, "", ("", ""));
    b.edge("Dependency", returns, domain, "", ("", ""));
    b.finish();
    link(&mut p, "Library system – packages", "Domain model", "Library system – classes");
    link(&mut p, "Library system – packages", "Borrowing", "Borrowing a book – sequence");
    link(&mut p, "Library system – packages", "Returns", "Returning a book – activity");
    link(&mut p, "Shopper use cases", "Buy products", "Checkout process");

    // The small, hand-placed diagrams come first; the bigger ones follow.
    p.diagrams.rotate_left(bigger);
    p
}

/// Make the shape named `shape` in diagram `from` open diagram `to`.
fn link(p: &mut Project, from: &str, shape: &str, to: &str) {
    let to = p.diagrams.iter().find(|d| d.name == to).map(|d| d.id);
    let node = p.diagrams.iter_mut().filter(|d| d.name == from).flat_map(|d| d.nodes.iter_mut()).find(|n| n.name == shape);
    node.expect("the sample shape exists").link = Some(to.expect("the sample diagram exists"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{self, Palette};

    /// Every diagram type, with every one of its shapes placed and every connector used,
    /// draws without broken numbers. Also writes `target/gallery.vcraft` to look at by eye.
    #[test]
    fn every_diagram_type_draws() {
        let cat = Catalog::load();
        let mut p = Project { name: "Gallery".into(), diagrams: vec![], next_id: 0 };
        for dt in &cat.diagrams {
            let mut b = Builder::new(&mut p, &cat, &dt.name, &dt.name);
            let (nodes, edges): (Vec<&String>, Vec<&String>) = dt.elements.iter().partition(|e| !cat.spec(e).is_edge());
            let mut ids = vec![];
            for (i, e) in nodes.iter().enumerate() {
                let (x, y) = ((i % 6) as f32 * 230.0 + 40.0, (i / 6) as f32 * 200.0 + 40.0);
                let label = cat.spec(e).label;
                ids.push(b.node(e, &label, x, y, None, None));
            }
            for (i, e) in edges.iter().enumerate() {
                let a = ids[i % ids.len()];
                let z = ids[(i + 1) % ids.len()];
                b.edge(e, a, z, &cat.spec(e).label, ("1", "*"));
            }
            b.finish();
        }
        assert_eq!(p.diagrams.len(), cat.diagrams.len());
        for d in &p.diagrams {
            for pal in [Palette::light(), Palette::dark()] {
                let items = render::diagram_items(d, &cat, &pal);
                assert!(!items.is_empty(), "{} drew nothing", d.kind);
                let svg = render::to_svg(&items, d.bounds().unwrap().expand(40.0), eframe::egui::Color32::WHITE);
                let broken = ["NaN", "\"inf", " inf", ",inf", "-inf"].iter().any(|b| svg.contains(b));
                assert!(!broken, "{} has broken coordinates", d.kind);
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/gallery.vcraft");
        p.save(&out).unwrap();
    }
}
