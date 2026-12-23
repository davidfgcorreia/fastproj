//! Needs Chrome, or a browser that Playwright downloaded.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

use fastproj::{
    browser::{Browser, ObstacleKind},
    demo::Demo,
    front::{Front, Session},
    gallery::Tour,
    graph::{Graph, Location, Node, NodeId, NodeKind},
    report::{App, Loaded, Look, PageSpeed, Side, blocks_to_photograph, measure},
    review,
};

const PAGE: &str = r#"<!doctype html><title>Shop</title>
<label>Name <input id="name"></label>
<label for="size">Size</label><select id="size"><option value="s">Small</option><option value="l">Large</option></select>
<button onclick="setTimeout(() => { out.textContent = `${document.querySelector('#name').value} wants ${size.value}`; if (size.value === 's') throw Error('out of stock'); }, 200)">Order now</button>
<p id="out"></p>"#;

/// Serves the same page at every path.
fn serve(status: &'static str, page: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            thread::spawn(move || {
                let _ = stream.read(&mut [0; 4096]);
                let head = "content-type: text/html\r\nconnection: close\r\ncontent-length:";
                let _ = write!(stream, "HTTP/1.1 {status}\r\n{head} {}\r\n\r\n{page}", page.len());
            });
        }
    });
    url
}

fn demo(size: &str, expected: &str) -> Demo {
    let steps = format!(
        r#"{{ "start": [{{ "do": "visit", "path": "/" }}], "steps": [
            {{ "do": "fill", "field": "Name", "value": "Ada" }},
            {{ "do": "fill", "field": "Name", "value": "Grace" }},
            {{ "do": "fill", "field": "Size", "value": "{size}" }},
            {{ "do": "click", "text": "order now", "why": "Send the order" }},
            {{ "do": "see", "text": "{expected}" }}
        ] }}"#
    );
    serde_json::from_str(&steps).unwrap()
}

#[test]
fn a_demo_uses_the_page_like_a_person_and_keeps_pictures() {
    let pictures = tempfile::tempdir().unwrap();
    let mut browser = Browser::open().unwrap();
    let recording = demo("Large", "Grace wants l").play(&mut browser, &serve("200 OK", PAGE), pictures.path()).unwrap();
    assert_eq!(recording.problem(), None);
    assert_eq!((recording.steps.len(), recording.errors.len()), (6, 0));
    assert!(recording.steps[4].at.is_some());
    assert!(std::fs::read(pictures.path().join("5.jpg")).unwrap().starts_with(&[0xff, 0xd8]));
}

#[test]
fn a_demo_that_fails_says_what_the_page_shows() {
    let pictures = tempfile::tempdir().unwrap();
    let mut browser = Browser::open().unwrap();
    let recording = demo("Small", "Thank you").play(&mut browser, &serve("200 OK", PAGE), pictures.path()).unwrap();
    let problem = recording.problem().unwrap();
    for part in ["Step 6 failed", "Thank you", "Order now", "Grace wants s", "out of stock"] {
        assert!(problem.contains(part), "{part} is missing from: {problem}");
    }
}

/// Plays one page and says whether the demo passed.
fn passes(page: &'static str, steps: &str) -> bool {
    let steps = format!(r#"{{ "start": [{{ "do": "visit", "path": "/" }}], "steps": [{steps}] }}"#);
    let demo: Demo = serde_json::from_str(&steps).unwrap();
    let pictures = tempfile::tempdir().unwrap();
    let mut browser = Browser::open().unwrap();
    let url = serve("200 OK", page);
    demo.play(&mut browser, &url, pictures.path()).unwrap().problem().is_none()
}

fn wrong(cases: &[(&'static str, &str)], expected: bool) -> Vec<String> {
    thread::scope(|scope| {
        let playing: Vec<_> = cases.iter().map(|(page, steps)| (page, scope.spawn(|| passes(page, steps)))).collect();
        let results = playing.into_iter().map(|(page, passed)| (page, passed.join().unwrap()));
        results.filter(|(_, passed)| *passed != expected).map(|(page, _)| (*page).to_owned()).collect()
    })
}

#[test]
fn a_demo_only_passes_on_what_a_person_can_see_and_do() {
    let see = r#"{ "do": "see", "text": "Saved" }"#;
    let pay = r#"{ "do": "click", "text": "Pay" }"#;
    let name = r#"{ "do": "fill", "field": "Name", "value": "Ada" }"#;
    let cases = [
        ("<p style='opacity:0'>Saved</p>", see),
        ("<div style='opacity:0'><p>Saved</p></div>", see),
        ("<p style='position:absolute;left:-9999px'>Saved</p>", see),
        ("<div style='height:0;overflow:hidden'><p>Saved</p></div>", see),
        ("<p>Saved</p><div style='position:fixed;inset:0;background:white'>Error</div>", see),
        ("<div>x<p style='visibility:hidden'>Saved</p></div>", see),
        ("<select><option>Small<option>Saved</select>", see),
        ("<div>a <select><option>Small<option>Saved</select></div>", see),
        ("<p>x</p>", r#"{ "do": "see", "text": " " }"#),
        ("<input name=q>", r#"{ "do": "fill", "field": "q", "value": "Saved" }, { "do": "see", "text": "Saved" }"#),
        ("<button>Pay</button><div style='position:fixed;inset:0;background:#fff8'></div>", pay),
        ("<button style='opacity:0'>Pay</button>", pay),
        ("<button style='pointer-events:none'>Pay</button>", pay),
        ("<fieldset disabled><button>Pay</button></fieldset>", pay),
        ("<div role=status>Pay now closed</div>", pay),
        ("<button>Repay all debts</button>", pay),
        ("<label>Name <input disabled></label>", name),
        ("<label>Name <input readonly value=Bob></label>", name),
        ("<label>Name <select><option>S<option>M</select></label>", name),
        ("<label>Name <input></label><div style='position:fixed;inset:0;background:#fff8'></div>", name),
    ];
    assert_eq!(wrong(&cases, false), [""; 0], "these passed");
}

#[test]
fn a_demo_finds_what_is_there() {
    let see = r#"{ "do": "see", "text": "Saved" }"#;
    let cases = [
        ("Saved", see),
        ("<p><b>All</b> sa<i>ved</i></p>", see),
        ("<p style='pointer-events:none'>Saved</p>", see),
        ("<p>Saved</p><div style='position:fixed;inset:0;background:#0003'></div>", see),
        ("<div style='height:3000px'></div><p>Saved</p>", see),
        ("<input value=Saved>", see),
        ("<select><option>Small<option selected>Saved</select>", see),
        (
            "<x-a></x-a><script>document.querySelector('x-a').attachShadow({mode:'open'}).innerHTML='<p>Saved</p>'</script>",
            see,
        ),
        (
            "<a target=_blank href='/two'>Docs</a><script>if(location.pathname=='/two')document.body.innerHTML='<p>Saved</p>'</script>",
            r#"{ "do": "click", "text": "Docs" }, { "do": "see", "text": "Saved" }"#,
        ),
        // The right button comes later, next to a wrong one that contains the word.
        (
            "<button onclick='document.body.innerHTML=`Wrong`'>Save nothing</button><script>setTimeout(()=>{let b=document.createElement('button');b.textContent='Save';b.onclick=()=>document.body.append('Saved');document.body.append(b)},800)</script>",
            r#"{ "do": "click", "text": "Save" }, { "do": "see", "text": "Saved" }"#,
        ),
        (
            "<div contenteditable aria-label=Note style='width:200px' oninput='out.textContent=innerText==`new`?`Saved`:innerText'>old</div><p id=out></p>",
            r#"{ "do": "fill", "field": "Note", "value": "new" }, { "do": "see", "text": "Saved" }"#,
        ),
        (
            "<label>Name * <input oninput='out.textContent=value==`Ada`?`Saved`:value'></label><p id=out></p>",
            r#"{ "do": "fill", "field": "Name", "value": "Ada" }, { "do": "see", "text": "Saved" }"#,
        ),
    ];
    assert_eq!(wrong(&cases, true), [""; 0], "these failed");
}

fn compare(mut before: Option<App>, after: &mut App) -> Vec<PageSpeed> {
    let pictures = tempfile::tempdir().unwrap();
    measure(&[("/stats".to_owned(), false)], before.as_mut(), after, None, pictures.path()).unwrap()
}

#[test]
fn a_page_that_looks_different_is_noticed_also_below_the_window() {
    let app = |page| App::enter(&serve("200 OK", page), None).unwrap();
    let look = |before, after| compare(Some(app(before)), &mut app(after))[0].look;
    let page = "<h1>Stats</h1><div style='height:1500px'></div><p>Old words</p>";
    assert_eq!(look(page, page), Look::Same);
    assert_eq!(look(page, "<h1>Stats</h1><div style='height:1500px'></div><p>New words</p>"), Look::Different);
    let app_layout = |words: &str| -> &'static str {
        let main = "<main style='height:100vh;overflow:auto'><h1>Stats</h1><div style='height:1500px'></div>";
        Box::leak(format!("<body style='margin:0'>{main}{words}</main>").into_boxed_str())
    };
    assert_eq!(look(app_layout("old"), app_layout("old")), Look::Same);
    assert_eq!(look(app_layout("old"), app_layout("new")), Look::Different);
    let endless = |words: &str| -> &'static str {
        Box::leak(format!("<h1>Stats</h1><div style='height:9500px'></div>{words}").into_boxed_str())
    };
    assert_eq!(look(endless("old"), endless("new")), Look::Different);
    let list = |color: &str| -> &'static str {
        let rows = format!("<p style='height:900px'></p><p style='color:{color}'>Row</p>");
        Box::leak(format!("<h1>Stats</h1><div style='height:300px;overflow-y:auto'>{rows}</div>").into_boxed_str())
    };
    // The picture does not show it, so at least the report has to say so.
    assert!(compare(Some(app(list("red"))), &mut app(list("green")))[0].is_cut);
    assert!(!compare(Some(app(page)), &mut app(page))[0].is_cut);
    let clock = "<h1></h1><script>document.querySelector('h1').textContent = Math.random()</script>";
    assert_eq!(look(clock, clock), Look::Unsteady);
    assert_eq!(compare(None, &mut app(page))[0].look, Look::Unknown);
}

#[test]
fn a_page_says_what_makes_it_hard_to_use() {
    let app = |page| App::enter(&serve("200 OK", page), None).unwrap();
    let old =
        "<title>Stats</title><meta name=viewport content='width=device-width'><p style='color:#aaa'>Old and pale</p>";
    let new = "<title>Stats</title><meta name=viewport content='width=device-width'>
        <p style='color:#aaa'>Old and pale</p><p style='color:oklch(0.8 0 0)'>New and pale</p>
        <h1 style='color:#888'>Large text needs less</h1>
        <p style='color:#fff;background:linear-gradient(#000,#333)'>On something else</p>
        <div style='background:#000'><p style='color:#fff'>On black</p></div>
        <button disabled style='color:#ccc'>Not for now</button>
        <button><svg width=16 height=16></svg></button><button aria-label=Close><svg width=16 height=16></svg></button>
        <input name=q><label>Name <input></label><input placeholder=Search>
        <img width=20 height=20 src='data:,'><img alt='' width=20 height=20 src='data:,'>
        <div style='width:600px;height:9px;background:#00f'></div>
        <div style='overflow-x:auto'><div style='width:900px;height:9px'></div></div>";
    let page = &compare(Some(app(old)), &mut app(new))[0];
    let mut found: Vec<_> =
        page.obstacles.iter().map(|it| (it.obstacle.kind, it.was_there, it.is_only_on_phone)).collect();
    let expected = [
        (ObstacleKind::Contrast, true, false),
        (ObstacleKind::Contrast, false, false),
        (ObstacleKind::Name, false, false),
        (ObstacleKind::Label, false, false),
        (ObstacleKind::Picture, false, false),
        (ObstacleKind::Cut, false, true),
    ];
    for one in expected {
        let place = found.iter().position(|other| *other == one);
        found.remove(place.unwrap_or_else(|| panic!("{one:?} is missing in {:?}", page.obstacles)));
    }
    assert!(found.is_empty(), "{:?}", page.obstacles);
    assert_eq!(page.phone_look, Look::Different);
}

#[test]
fn a_page_that_does_not_work_has_no_speed() {
    let works = "<h1>Stats</h1>";
    let app = |status, page| App::enter(&serve(status, page), None).unwrap();
    let after = |status, page| {
        let pages = compare(Some(app("200 OK", works)), &mut app(status, page));
        assert!(matches!(pages[0].before, Loaded::Shown(_)));
        pages.into_iter().next().unwrap().after
    };
    let bounce = "<script>if(location.pathname=='/stats')location.replace('/login')</script><h1>Log in</h1>";
    assert!(matches!(after("200 OK", works), Loaded::Shown(_)));
    for (status, page, expected) in [
        ("200 OK", "<script>throw Error('boom')</script>", "boom"),
        ("500 Oops", "<h1>Error</h1>", "500"),
        ("200 OK", bounce, "/login"),
    ] {
        match after(status, page) {
            Loaded::Failed { problem } => assert!(problem.contains(expected), "{problem}"),
            other => panic!("{other:?}"),
        }
    }
    let unknown = compare(None, &mut app("200 OK", works));
    assert_eq!(unknown[0].before, Loaded::Unknown);
}

#[test]
fn a_slower_page_is_noticed_and_the_same_page_is_not() {
    let quick = "<h1>Stats</h1>";
    let slow = "<script>let end=performance.now()+250;while(performance.now()<end);</script><h1>Stats</h1>";
    let app = |page| App::enter(&serve("200 OK", page), None).unwrap();
    let speeds = |after| {
        let pages = compare(Some(app(quick)), &mut app(after));
        match (pages[0].before.clone(), pages[0].after.clone()) {
            (Loaded::Shown(before), Loaded::Shown(after)) => (before.range, after.range),
            other => panic!("{other:?}"),
        }
    };
    // The screen calls a page slower when even its fastest load took this much longer than every load before.
    let noticeable = 20.0;
    let (before, after) = speeds(slow);
    assert!(after.0 >= before.1 + noticeable, "{before:?} {after:?}");
    let (before, after) = speeds(quick);
    assert!(after.0 < before.1 + noticeable && before.0 < after.1 + noticeable, "{before:?} {after:?}");
}

#[test]
fn a_live_page_takes_over_the_session_of_the_demo() {
    let page = r#"<button onclick="localStorage.user = 'Ada </script>'; sessionStorage.tab = 'one'; document.cookie = 'sid=7; path=/'; location.reload()">Sign in</button>
        <p id="out"></p><script>out.textContent = `At ${location.pathname}: ${localStorage.user} ${sessionStorage.tab} ${document.cookie}`</script>"#;
    let app = serve("200 OK", page);
    let front = Front::open(app.rsplit(':').next().unwrap().parse().unwrap()).unwrap();
    let url = format!("http://127.0.0.1:{}", front.port);
    assert!(front.entry().is_none(), "there is nothing to take over yet");

    let demo: Demo = serde_json::from_str(
        r#"{ "steps": [
            { "do": "visit", "path": "/" }, { "do": "click", "text": "Sign in" }, { "do": "see", "text": "sid=7" }
        ] }"#,
    )
    .unwrap();
    let mut first = Browser::open().unwrap();
    demo.rush(&mut first, &url);
    front.share(Session::of(&mut first, &url).unwrap());

    let entry = front.entry().unwrap();
    let mut second = Browser::open().unwrap();
    let mut shown = |address: &str| {
        second.visit(address).unwrap();
        thread::sleep(Duration::from_millis(500));
        second.run("() => location.origin + ' ' + document.body.innerText", &[]).unwrap().as_str().unwrap().to_owned()
    };
    assert!(shown(&format!("{url}/items")).contains("At /items: undefined undefined"), "a new visitor");
    let inside = shown(&format!("{entry}?to=/items"));
    assert!(inside.contains("At /items: Ada </script> one sid=7"), "{inside}");
    for outside in ["https://example.com/", "//example.com/"] {
        assert!(shown(&format!("{entry}?to={outside}")).starts_with(&url), "{outside}");
    }
}

#[test]
fn a_change_that_only_shows_with_data_is_noticed() {
    let page = |extra: &str| -> &'static str {
        let text = format!(
            "<button onclick=\"localStorage.n=1;location.reload()\">Add</button><p id=o></p>
             <script>if (localStorage.n) o.innerHTML = 'An item{extra}'</script>"
        );
        Box::leak(text.into_boxed_str())
    };
    let app = |page| App::enter(&serve("200 OK", page), None).unwrap();
    let demo: Demo = serde_json::from_str(
        r#"{ "steps": [{ "do": "visit", "path": "/stats" }, { "do": "click", "text": "Tags" }, { "do": "click", "text": "Add" }, { "do": "see", "text": "An item" }] }"#,
    )
    .unwrap();
    for (extra, expected) in [("", Look::Same), (" <b>tag</b>", Look::Different)] {
        let pictures = tempfile::tempdir().unwrap();
        let paths = [("/stats".to_owned(), false)];
        let pages =
            measure(&paths, Some(&mut app(page(""))), &mut app(page(extra)), Some(&demo), pictures.path()).unwrap();
        assert_eq!((pages[0].look, pages[0].filled_look), (Look::Same, expected));
    }
}

#[test]
fn the_old_version_gets_the_same_data_when_only_the_way_there_is_new() {
    const LIST: &str = "<button onclick=\"localStorage.n=1;location.reload()\">Add</button><p id=o></p>
        <script>if (localStorage.n) o.innerHTML = 'An item'; if (location.pathname === '/home') document.body.innerHTML = 'Home';</script>";
    const LINKED: &str =
        "<a href=/list>Open the list</a><button onclick=\"localStorage.n=1;location.reload()\">Add</button><p id=o></p>
        <script>if (localStorage.n) o.innerHTML = 'An item'</script>";
    let demo: Demo = serde_json::from_str(
        r#"{ "start": [{ "do": "visit", "path": "/home" }], "steps": [{ "do": "click", "text": "Open the list" }, { "do": "click", "text": "Add" }, { "do": "see", "text": "An item" }] }"#,
    )
    .unwrap();
    let app = |page| {
        let url = serve("200 OK", page);
        let mut browser = Browser::open().unwrap();
        browser.visit(&format!("{url}/home")).unwrap();
        (browser, url)
    };
    let (mut new, new_url) = app(LINKED);
    let route = demo.fill(&mut new, &new_url, Duration::from_secs(3), &[]);
    assert_eq!(route, ["/list", "/list", "/list"]);
    let (mut old, old_url) = app(LIST);
    demo.fill(&mut old, &old_url, Duration::from_millis(500), &route);
    assert_eq!(old.run("() => document.querySelector('p').textContent", &[]).unwrap(), "An item");
}

/// What React leaves in a page: a tree that says which component drew which element.
const REACT_PAGE: &str = r#"<button id=open aria-haspopup=dialog style="width:80px;height:30px">Add</button>
<ul id=list style="width:300px;height:90px;margin:0;padding:0"><li>One</li></ul><div id=place></div>
<script>
const list = document.getElementById("list"), open = document.getElementById("open"), place = document.getElementById("place");
function Rows() {} function AddRow() {} function Unknown() {}
const host = (stateNode, sibling) => ({ stateNode, sibling });
const rows = { type: Rows, child: host(list) };
const add = { type: { render: AddRow }, child: host(open), sibling: rows };
document.body.__reactContainer$x = { stateNode: { current: { child: { type: Unknown, child: add } } } };
open.onclick = () => {
  place.innerHTML = '<div role=dialog style="width:400px;height:200px">New row</div>';
  add.child = host(open, host(place.firstChild));
};
</script>"#;

#[test]
fn what_changed_is_photographed_in_the_version_that_has_it() {
    let node = |kind, label: &str, line: u32| Node {
        id: NodeId::new(kind, label),
        kind,
        label: label.to_owned(),
        language: "tsx".to_owned(),
        location: Location { file: "a.tsx".to_owned(), line },
        end: line,
        parts: Vec::new(),
    };
    let page = || node(NodeKind::Page, "/", 9);
    let rows = || node(NodeKind::Component, "Rows", 1);
    let before = Graph { nodes: vec![page(), rows(), node(NodeKind::Component, "Gone", 2)], ..Graph::default() };
    let after = Graph { nodes: vec![page(), rows(), node(NodeKind::Component, "AddRow", 5)], ..Graph::default() };
    let review = review::compare(before, after, Vec::new());
    let wanted =
        |side| blocks_to_photograph(&review, side).nodes.iter().map(|node| node.id.to_string()).collect::<Vec<_>>();
    assert_eq!(wanted(Side::Before), ["component:Gone"]);
    assert_eq!(wanted(Side::After), ["component:AddRow"]);

    let folder = tempfile::tempdir().unwrap();
    let app = || App::enter(&serve("200 OK", REACT_PAGE), None).unwrap();
    let mut graph = blocks_to_photograph(&review, Side::After);
    graph.nodes.push(page());
    let pictures = app().photograph(&graph, folder.path(), &|| false).unwrap();
    assert_eq!(pictures.keys().collect::<Vec<_>>(), ["component:AddRow", "page:/"]);
    // A run that was stopped does not wait for its pictures.
    assert!(app().photograph(&graph, folder.path(), &|| true).unwrap().is_empty());
}

#[test]
fn components_are_photographed_where_the_app_shows_them() {
    let node = |kind, label: &str| Node {
        id: NodeId::new(kind, label),
        kind,
        label: label.to_owned(),
        language: "tsx".to_owned(),
        location: Location { file: "a.tsx".to_owned(), line: 1 },
        end: 1,
        parts: Vec::new(),
    };
    let components = ["Rows", "AddRow", "Absent"].map(|name| node(NodeKind::Component, name));
    let graph = Graph { nodes: [vec![node(NodeKind::Page, "/")], components.to_vec()].concat(), ..Graph::default() };
    let folder = tempfile::tempdir().unwrap();
    let url = serve("200 OK", REACT_PAGE);
    let mut tour = Tour::new(Browser::open().unwrap(), &url, &graph, folder.path(), Duration::from_secs(60), &|| false);
    tour.run(&graph).unwrap();
    let size = |id: &str| tour.pictures.get(id).map(|picture| (picture.width, picture.height));
    assert_eq!(size("page:/"), Some((1280.0, 800.0)));
    assert_eq!(size("component:Rows"), Some((300.0, 90.0)));
    // The dialog, and not the small button that opens it.
    assert_eq!(size("component:AddRow"), Some((400.0, 200.0)));
    assert_eq!(size("component:Absent"), None);
    for picture in tour.pictures.values() {
        assert!(folder.path().join(format!("{}.jpg", picture.file)).metadata().unwrap().len() > 0);
    }
}

#[test]
fn what_the_user_points_at_is_read_and_drawn_as_it_is() {
    let page = r#"<!doctype html><script>localStorage.runs = Number(localStorage.runs ?? 0) + 1</script>
        <style>button { margin: 40px; width: 200px; height: 80px }</style>
        <div id="list" style="height: 100px; overflow: auto"><p style="height: 900px">Long</p></div>
        <input id="name"><input id="code" type="password"><button class="add" value="typed">Add <b>item</b></button>
        <script>
          function AddItem() {}
          function ItemsPage() {}
          document.querySelector("button").__reactFiber$x = { type: "button", return: { type: AddItem, return: { type: { render: ItemsPage }, return: null } } };
        </script>"#;
    let app = serve("200 OK", page);
    let front = Front::open(app.rsplit(':').next().unwrap().parse().unwrap()).unwrap();
    let url = format!("http://127.0.0.1:{}", front.port);
    let mut browser = Browser::open().unwrap();
    // The test is in the place of fastproj here, so the page tells itself.
    browser.visit(&format!("{url}/__fastproj/point?to=/items&for={url}")).unwrap();
    let ready = "() => !!document.getElementById('app').contentDocument?.querySelector('button')?.__reactFiber$x";
    while browser.run(ready, &[]).unwrap() != true {
        thread::sleep(Duration::from_millis(20));
    }
    let start = "() => {
        const inside = document.getElementById('app').contentDocument;
        inside.getElementById('name').value = 'Ada';
        inside.getElementById('code').value = 'hunter2';
        inside.getElementById('list').scrollTop = 300;
        addEventListener('message', ({ data }) => { if (data.type === 'picked') window.told = data; });
        postMessage({ fastproj: true, type: 'pick' }, '*');
        const { x, y } = inside.querySelector('b').getBoundingClientRect();
        return new Promise((done) => setTimeout(() => done([x + 3, y + 3]), 100));
    }";
    let place = browser.run(start, &[]).unwrap();
    browser.click(place[0].as_f64().unwrap(), place[1].as_f64().unwrap()).unwrap();
    let told = browser.run("() => new Promise((done) => setTimeout(() => done(window.told), 200))", &[]).unwrap();
    assert_eq!(told["pick"]["path"], "/items");
    assert_eq!(told["pick"]["components"], serde_json::json!(["AddItem", "ItemsPage"]));
    assert!(told["pick"]["markup"].as_str().unwrap().starts_with("<b>"), "{}", told["pick"]);
    let html = told["page"]["html"].as_str().unwrap();
    assert!(html.contains("Ada") && !html.contains("hunter2") && !html.contains("<script"), "{html}");

    let runs = "() => localStorage.runs";
    let before = browser.run(runs, &[]).unwrap();
    let page = serde_json::from_value(told["page"].clone()).unwrap();
    let picture = fastproj::point::draw(&format!("{url}{}", fastproj::front::BLANK), &page).unwrap();
    assert!(picture.read().unwrap().len() > 1000);
    assert_eq!(browser.run(runs, &[]).unwrap(), before);
    // The frame around it is pink, and the inner list is where it was scrolled to.
    let pink = "async (data) => {
        const image = new Image();
        image.src = `data:image/jpeg;base64,${data}`;
        await image.decode();
        const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
        const context = canvas.getContext('2d');
        context.drawImage(image, 0, 0);
        const { data: dots } = context.getImageData(0, 0, image.width, image.height);
        let count = 0;
        for (let i = 0; i < dots.length; i += 4) if (dots[i] > 190 && dots[i + 1] < 90 && dots[i + 2] > 80) count += 1;
        return count;
    }";
    let count = browser.run(pink, &[serde_json::to_value(&picture).unwrap()]).unwrap();
    assert!(count.as_u64().unwrap() > 100, "{count}");
}
