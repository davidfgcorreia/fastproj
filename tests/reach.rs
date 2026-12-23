//! Which pages can notice a change.

use fastproj::{
    graph::{Certainty, Link, LinkKey, LinkKind, NodeId},
    reach::{Reached, reached},
};

fn id(text: &str) -> NodeId {
    serde_json::from_value(text.into()).unwrap()
}

fn link(from: &str, kind: LinkKind, to: &str) -> Link {
    let key = LinkKey { from: id(from), to: id(to), kind };
    Link { key, certainty: Certainty::Proven, evidence: Vec::new(), shared: None, in_dialog: false }
}

/// `page why through...` for every page.
fn pages(links: &[Link], blocks: &[&str]) -> Vec<String> {
    let blocks: Vec<_> = blocks.iter().map(|block| id(block)).collect();
    let words = |Reached { page, why, through }: Reached| {
        let through: Vec<_> = through.iter().map(NodeId::to_string).collect();
        format!("{page} {why:?} {}", through.join(" "))
    };
    reached(links.iter(), &blocks).into_iter().map(words).collect()
}

#[test]
fn a_change_reaches_the_pages_that_use_it_or_show_its_data() {
    let links = [
        link("page:/cart", LinkKind::Renders, "component:Cart"),
        link("component:Cart", LinkKind::Http, "endpoint:POST /orders"),
        link("endpoint:POST /orders", LinkKind::Writes, "table:orders"),
        link("endpoint:GET /orders", LinkKind::Reads, "table:orders"),
        link("page:/orders", LinkKind::Http, "endpoint:GET /orders"),
        // A page that is made on the server.
        link("page:/print", LinkKind::Reads, "table:orders"),
        link("page:/about", LinkKind::Http, "endpoint:GET /about"),
        // Every endpoint looks up who is logged in.
        Link { shared: Some("login".to_owned()), ..link("endpoint:GET /about", LinkKind::Reads, "table:orders") },
    ];
    let post = "endpoint:POST /orders";
    assert_eq!(
        pages(&links, &[post]),
        [
            "page:/cart Uses endpoint:POST /orders component:Cart",
            "page:/print Data endpoint:POST /orders table:orders",
            "page:/orders Data endpoint:POST /orders table:orders endpoint:GET /orders",
        ]
    );
    assert_eq!(
        pages(&links, &["table:orders"]),
        [
            "page:/print Uses table:orders",
            "page:/orders Uses table:orders endpoint:GET /orders",
            "page:/cart Uses table:orders endpoint:POST /orders component:Cart",
        ]
    );
    // Reading does not change what others see.
    assert_eq!(pages(&links, &["endpoint:GET /orders"]), ["page:/orders Uses endpoint:GET /orders"]);
    assert_eq!(pages(&links, &["page:/cart", "component:Cart", "table:unknown"]), [""; 0]);
}

#[test]
fn an_endpoint_can_write_through_another_one() {
    let links = [
        link("endpoint:POST /checkout", LinkKind::Http, "endpoint:POST /orders"),
        link("endpoint:POST /orders", LinkKind::Writes, "table:orders"),
        link("page:/print", LinkKind::Reads, "table:orders"),
    ];
    let expected = ["page:/print Data endpoint:POST /checkout endpoint:POST /orders table:orders"];
    assert_eq!(pages(&links, &["endpoint:POST /checkout"]), expected);
}

#[test]
fn blocks_that_use_each_other_do_not_go_round_forever() {
    let links = [
        link("component:Tree", LinkKind::Renders, "component:Leaf"),
        link("component:Leaf", LinkKind::Renders, "component:Tree"),
        link("page:/", LinkKind::Renders, "component:Tree"),
    ];
    assert_eq!(pages(&links, &["component:Leaf"]), ["page:/ Uses component:Leaf component:Tree"]);
}
