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

pub fn sample_project(cat: &Catalog) -> Project {
    let mut p = Project { name: "Sample project".into(), diagrams: vec![], next_id: 0 };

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

    p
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
