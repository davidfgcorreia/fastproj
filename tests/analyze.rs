use std::{fs, path::Path, process::Command};

use fastproj::{
    analyze::{Analysis, analyze},
    graph::{Certainty, LinkKey, LinkKind},
};
use serde::Deserialize;

const SHOP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/shop");
/// Uses file routes, a generated API client, nested routers and database models.
const BOARD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/board");
/// Next.js route handlers inside wrappers, `useSWR`, Prisma, Drizzle and Supabase.
const NOTES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/notes");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Truth {
    links: Vec<LinkKey>,
    unlinked: Vec<String>,
    guessed: Vec<RuntimePath>,
    must_not_appear: Vec<String>,
}

#[derive(Deserialize, PartialEq, Debug)]
struct RuntimePath {
    file: String,
    expression: String,
}

fn truth() -> Truth {
    truth_of(SHOP)
}

fn truth_of(repo: &str) -> Truth {
    let text = fs::read_to_string(Path::new(repo).join("truth.json")).unwrap();
    let mut truth: Truth = serde_json::from_str(&text).unwrap();
    truth.links.sort();
    truth
}

fn shop() -> Analysis {
    analyze(Path::new(SHOP)).unwrap()
}

fn links(analysis: &Analysis) -> Vec<LinkKey> {
    let mut keys: Vec<_> = analysis.architecture.links.iter().map(|link| link.key.clone()).collect();
    keys.sort();
    keys
}

#[test]
fn finds_exactly_the_links_in_the_answer_key() {
    for repo in [SHOP, BOARD, NOTES] {
        assert_eq!(links(&analyze(Path::new(repo)).unwrap()), truth_of(repo).links, "{repo}");
    }
}

#[test]
fn shows_endpoints_that_nothing_calls() {
    let graph = shop().architecture;
    let unlinked: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| !graph.links.iter().any(|link| link.key.from == node.id || link.key.to == node.id))
        .map(|node| node.id.to_string())
        .collect();
    assert_eq!(unlinked, truth().unlinked);
}

#[test]
fn ignores_requests_in_comments() {
    let json = serde_json::to_string(&shop()).unwrap();
    for text in truth().must_not_appear {
        assert!(!json.contains(&text), "{text}");
    }
}

#[test]
fn reports_browser_requests_whose_path_is_only_known_at_runtime() {
    let found: Vec<_> = shop()
        .architecture
        .unresolved
        .into_iter()
        .map(|call| RuntimePath { file: call.location.file, expression: call.expression.replace('`', "") })
        .collect();
    assert_eq!(found, truth().guessed);
}

#[test]
fn marks_a_link_as_guessed_when_the_host_is_only_known_at_runtime() {
    let guessed: Vec<_> = shop()
        .architecture
        .links
        .into_iter()
        .filter(|link| link.certainty == Certainty::Guessed)
        .map(|link| (link.key.to.to_string(), link.key.kind))
        .collect();
    assert_eq!(guessed, [("endpoint:POST /quote".to_owned(), LinkKind::Http)]);
}

#[test]
fn a_link_disappears_when_its_code_is_removed() {
    let copy = tempfile::tempdir().unwrap();
    let run = |program: &str, arguments: &[&str], directory: &Path| {
        let output = Command::new(program).args(arguments).current_dir(directory).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    };
    let files = run("git", &["ls-files", "--cached", "--others", "--exclude-standard"], Path::new(SHOP));
    for file in files.lines() {
        let target = copy.path().join(file);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(Path::new(SHOP).join(file), target).unwrap();
    }
    run("git", &["init", "-q"], copy.path());

    let file = copy.path().join("services/orders/app/main.py");
    let source = fs::read_to_string(&file).unwrap();
    let edited = source.replace("pricing_client.quote(order.quantity)", "order.quantity * 1000");
    assert_ne!(source, edited);
    fs::write(&file, edited).unwrap();

    let mut expected = truth().links;
    expected.retain(|link| link.to.to_string() != "endpoint:POST /quote");
    assert_eq!(links(&analyze(copy.path()).unwrap()), expected);
}

#[test]
fn a_table_covers_all_lines_of_its_definition() {
    let lines = |repo: &str, label: &str| {
        let nodes = analyze(Path::new(repo)).unwrap().architecture.nodes;
        let node = nodes.into_iter().find(|node| node.id.to_string() == format!("table:{label}")).unwrap();
        let text = fs::read_to_string(Path::new(repo).join(&node.location.file)).unwrap();
        text.lines().nth(node.end as usize - 1).unwrap().trim().to_owned()
    };
    // A new column has to mark its table as changed.
    assert_eq!(lines(NOTES, "note_tags"), "}");
    assert_eq!(lines(NOTES, "audit_log"), "});");
    assert_eq!(lines(NOTES, "uploads"), ");");
}

#[test]
fn a_table_includes_the_classes_its_columns_come_from() {
    let repo = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| fs::write(repo.path().join(file), text).unwrap();
    write("base.py", "from sqlmodel import SQLModel\n\nclass Stamped(SQLModel):\n    created_at: str\n");
    write(
        "models.py",
        "from base import Stamped\n\nclass ItemBase(Stamped):\n    title: str\n\n\
         class ItemCreate(ItemBase):\n    pass\n\nclass Item(ItemBase, table=True):\n    id: int\n",
    );
    assert!(Command::new("git").args(["init", "-q"]).current_dir(repo.path()).status().unwrap().success());
    let nodes = analyze(repo.path()).unwrap().architecture.nodes;
    let table = nodes.iter().find(|node| node.id.to_string() == "table:item").unwrap();
    let parts: Vec<_> = table.parts.iter().map(|p| (p.location.file.as_str(), p.location.line, p.end)).collect();
    // `ItemCreate` only describes what a request holds.
    assert_eq!(parts, [("models.py", 3, 4), ("base.py", 3, 4)]);
}

#[test]
fn a_page_is_only_linked_to_what_it_takes_from_a_hook() {
    let repo = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| fs::write(repo.path().join(file), text).unwrap();
    write(
        "api.py",
        "from fastapi import FastAPI\napp = FastAPI()\n\n@app.get('/me')\ndef me():\n    pass\n\n@app.post('/login')\ndef login():\n    pass\n\n@app.post('/leave')\ndef leave():\n    pass\n",
    );
    write(
        "useAuth.ts",
        "export const useAuth = () => {
  const user = useQuery({ queryFn: () => fetch('/me') });
  const login = async () => {
    await fetch('/login', { method: 'POST' });
  };
  const loginMutation = useMutation({
    mutationFn: login,
  });
  return {
    user,
    loginMutation,
    leave: () => fetch('/leave', { method: 'POST' }),
  };
};
",
    );
    write(
        "app.tsx",
        "import { useAuth } from './useAuth';
function Home() { const { user } = useAuth(); return <p>{user}</p>; }
function Enter() { const { loginMutation: enter } = useAuth(); return <p>{enter}</p>; }
function Exit() { const { leave } = useAuth(); return <p>{leave}</p>; }
function Everything() { const auth = useAuth(); return <p>{auth}</p>; }
export const routes = [
  { path: '/', component: Home },
  { path: '/enter', component: Enter },
  { path: '/exit', component: Exit },
  { path: '/all', component: Everything },
];
",
    );
    assert!(Command::new("git").args(["init", "-q"]).current_dir(repo.path()).status().unwrap().success());
    let found = links(&analyze(repo.path()).unwrap());
    let targets = |page: &str| {
        let from = format!("page:{page}");
        found.iter().filter(|link| link.from.to_string() == from).map(|link| link.to.to_string()).collect::<Vec<_>>()
    };
    let [me, login, leave] = ["GET /me", "POST /login", "POST /leave"].map(|label| format!("endpoint:{label}"));
    // The query runs on every page that calls the hook.
    assert_eq!(targets("/"), std::slice::from_ref(&me));
    assert_eq!(targets("/enter"), [me.clone(), login.clone()]);
    assert_eq!(targets("/exit"), [me.clone(), leave.clone()]);
    assert_eq!(targets("/all"), [me, leave, login]);
}
