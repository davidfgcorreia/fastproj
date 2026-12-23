use std::{fs, path::Path, process::Command, sync::Arc};

use fastproj::{
    analyze::{Analysis, analyze, memory::Known},
    graph::{Certainty, Graph, LinkKey, LinkKind},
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

fn shop() -> Arc<Known> {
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
    let graph = shop().architecture.clone();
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
    let json = serde_json::to_string(&*shop().analysis).unwrap();
    for text in truth().must_not_appear {
        assert!(!json.contains(&text), "{text}");
    }
}

#[test]
fn reports_browser_requests_whose_path_is_only_known_at_runtime() {
    let found: Vec<_> = shop()
        .architecture
        .unresolved
        .clone()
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
        .clone()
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
        let nodes = analyze(Path::new(repo)).unwrap().architecture.nodes.clone();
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
    let nodes = analyze(repo.path()).unwrap().architecture.nodes.clone();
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

/// The graph of a Next.js app with these files.
fn graph_of(files: &[(&str, &str)]) -> Graph {
    let repo = tempfile::tempdir().unwrap();
    let app = [("package.json", r#"{"dependencies":{"next":"15","react":"19"}}"#)];
    for (file, text) in app.iter().chain(files) {
        let path = repo.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    assert!(Command::new("git").args(["init", "-q"]).current_dir(repo.path()).status().unwrap().success());
    analyze(repo.path()).unwrap().architecture.clone()
}

/// `target certainty` for every link that starts at a block.
fn targets(graph: &Graph, from: &str) -> Vec<String> {
    let links = graph.links.iter().filter(|link| link.key.from.to_string() == from);
    links.map(|link| format!("{} {:?}", link.key.to, link.certainty)).collect()
}

const PRISMA: (&str, &str) = ("prisma/schema.prisma", "model Note {\n  id Int @id\n}\n");

#[test]
fn only_a_database_makes_links_to_tables() {
    let route = |body: &str| format!("export async function GET() {{\n  {body}\n  return Response.json({{}});\n}}\n");
    let (bucket, sdk, tween, query) = (
        route("await supabase.storage.from('Note').update('a.png', file);"),
        route("await apiClient.note.create({ text: 'x' });"),
        route("gsap.timeline().from(cards, { opacity: 0 });"),
        route("await db.select().from(cards); await this.prisma.note.findMany();"),
    );
    let graph = graph_of(&[
        PRISMA,
        ("db/schema.ts", "export const cards = pgTable('cards', {});\n"),
        ("app/api/bucket/route.ts", &bucket),
        ("app/api/sdk/route.ts", &sdk),
        ("app/api/tween/route.ts", &tween),
        ("app/api/query/route.ts", &query),
    ]);
    assert!(targets(&graph, "endpoint:GET /api/bucket").is_empty());
    assert_eq!(targets(&graph, "endpoint:GET /api/sdk"), ["table:Note Guessed"]);
    assert!(targets(&graph, "endpoint:GET /api/tween").is_empty());
    assert_eq!(targets(&graph, "endpoint:GET /api/query"), ["table:Note Proven", "table:cards Proven"]);
}

#[test]
fn packages_can_use_one_name_for_different_tables() {
    let route = "import { users } from '../../../db/schema';\nexport async function GET() {\n  return Response.json(await db.select().from(users));\n}\n";
    let graph = graph_of(&[
        ("apps/admin/package.json", r#"{"dependencies":{"next":"15"}}"#),
        ("apps/shop/package.json", r#"{"dependencies":{"next":"15"}}"#),
        ("apps/admin/db/schema.ts", "export const users = pgTable('admin_users', {});\n"),
        ("apps/shop/db/schema.ts", "export const users = pgTable('customers', {});\n"),
        ("apps/admin/app/api/admins/route.ts", route),
        ("apps/shop/app/api/customers/route.ts", route),
    ]);
    assert_eq!(targets(&graph, "endpoint:GET /api/admins"), ["table:admin_users Guessed"]);
    assert_eq!(targets(&graph, "endpoint:GET /api/customers"), ["table:customers Guessed"]);
}

#[test]
fn a_helper_only_proves_a_link_when_it_requests_this_app() {
    let page = |call: &str| format!("export default function Page() {{\n  {call};\n  return <p>x</p>;\n}}\n");
    let graph = graph_of(&[
        ("app/api/charges/route.ts", "export async function POST() { return Response.json({}); }\n"),
        (
            "lib/stripe.ts",
            "export function stripe(path: string, init: RequestInit) { return fetch('https://api.stripe.com' + path, init); }\n",
        ),
        ("lib/send.ts", "export const send = async (path: string, init: RequestInit) => fetch(path, init);\n"),
        ("app/pay/page.tsx", &page("stripe('/api/charges', { method: 'POST' })")),
        ("app/log/page.tsx", &page("console.log('/api/charges', { method: 'POST' })")),
        ("app/own/page.tsx", &page("send('/api/charges', { method: 'POST' })")),
        ("app/other/page.tsx", &page("enqueue('/api/charges', { method: 'POST' })")),
    ]);
    assert!(targets(&graph, "page:/pay").is_empty() && targets(&graph, "page:/log").is_empty());
    assert_eq!(targets(&graph, "page:/own"), ["endpoint:POST /api/charges Proven"]);
    assert_eq!(targets(&graph, "page:/other"), ["endpoint:POST /api/charges Guessed"]);
}

#[test]
fn a_table_is_where_its_model_is_and_includes_its_migrations() {
    let graph = graph_of(&[
        PRISMA,
        ("prisma/migrations/1/migration.sql", "CREATE TABLE \"Note\" (\n  \"id\" INTEGER\n);\n"),
        (
            "prisma/migrations/2/migration.sql",
            "ALTER TABLE \"Note\" ADD COLUMN \"text\" TEXT;\nALTER TABLE gone ADD x INT;\n",
        ),
    ]);
    assert_eq!(graph.nodes.len(), 1);
    assert_eq!(graph.nodes[0].location.file, "prisma/schema.prisma");
    let parts: Vec<_> = graph.nodes[0].parts.iter().map(|part| part.location.file.as_str()).collect();
    assert_eq!(parts, ["prisma/migrations/1/migration.sql", "prisma/migrations/2/migration.sql"]);
}

#[test]
fn what_a_block_does_itself_is_not_hidden_as_shared() {
    let route = |body: &str| {
        format!(
            "import {{ requireUser }} from '../../../lib/auth';\nimport {{ listNotes }} from '../../../lib/notes';\nexport async function GET() {{\n  await requireUser();\n  {body}\n  return Response.json({{}});\n}}\n"
        )
    };
    let (own, plain) = (route("await listNotes();"), route(""));
    let names: Vec<_> = (0..10).map(|index| format!("app/api/t{index}/route.ts")).collect();
    let mut files = vec![
        PRISMA,
        ("lib/auth.ts", "export async function requireUser() {\n  return prisma.note.findFirst();\n}\n"),
        ("lib/notes.ts", "export async function listNotes() {\n  return prisma.note.findMany();\n}\n"),
        ("app/api/notes/route.ts", own.as_str()),
    ];
    files.extend(names.iter().map(|name| (name.as_str(), plain.as_str())));
    let graph = graph_of(&files);
    let shared = |from: &str| {
        graph.links.iter().find(|link| link.key.from.to_string() == from).and_then(|link| link.shared.as_deref())
    };
    assert_eq!(shared("endpoint:GET /api/t1"), Some("requireUser"));
    assert_eq!(shared("endpoint:GET /api/notes"), None);
}

/// The links of a page that uses `useAuth` like this.
fn links_through_hook(hook: &str, uses: &str) -> Vec<String> {
    let page = format!(
        "import {{ useAuth }} from '../../lib/useAuth';\nexport default function Page() {{\n  {uses}\n  return <p>x</p>;\n}}\n"
    );
    let graph = graph_of(&[
        ("app/api/me/route.ts", "export async function GET() { return Response.json({}); }\n"),
        ("app/api/login/route.ts", "export async function POST() { return Response.json({}); }\n"),
        ("lib/useAuth.ts", hook),
        ("app/a/page.tsx", &page),
    ]);
    targets(&graph, "page:/a")
}

#[test]
fn a_hook_can_hand_out_its_functions_on_one_line() {
    let start = "export function useAuth() {\n  const user = useSWR('/api/me');\n  const login = async () => {\n    await \
                 fetch('/api/login', { method: 'POST' });\n  };\n";
    let (me, login) = ("endpoint:GET /api/me Proven", "endpoint:POST /api/login Proven");
    for result in ["  return { user, login };\n}\n", "  return {\n    user,\n    login,\n  };\n}\n"] {
        let hook = format!("{start}{result}");
        assert_eq!(links_through_hook(&hook, "const { user } = useAuth();"), [me]);
        for uses in [
            "const { user, login } = useAuth();",
            "const { login } = useAuth(), { user } = useAuth();",
            "const { user } = useAuth(); const all = useAuth();",
        ] {
            assert_eq!(links_through_hook(&hook, uses), [me, login], "{uses}");
        }
    }
}

#[test]
fn a_helper_with_a_host_in_front_is_judged_by_that_host() {
    for (body, call, expected) in [
        ("return fetch('http://localhost:3000' + path, init);", "send", Some("Proven")),
        ("return fetch(`http://localhost:3000${path}`, init);", "send", Some("Proven")),
        ("return fetch((process.env.URL ?? 'http://localhost:3000') + path, init);", "send", Some("Guessed")),
        ("return fetch(`${proto}://${window.location.host}${path}`, init);", "send", Some("Guessed")),
        ("path = 'https://api.stripe.com' + path;\n  return fetch(path, init);", "send", Some("Guessed")),
        ("return fetch('https://api.stripe.com' + path, init);", "send", None),
        ("return fetch(path, init);", "partner.send", Some("Guessed")),
    ] {
        let helper = format!("export async function send(path: string, init: RequestInit) {{\n  {body}\n}}\n");
        let page = format!(
            "export default function Page() {{\n  {call}('/api/login', {{ method: 'POST' }});\n  return <p>x</p>;\n}}\n"
        );
        let graph = graph_of(&[
            ("app/api/login/route.ts", "export async function POST() { return Response.json({}); }\n"),
            ("lib/send.ts", &helper),
            ("app/a/page.tsx", &page),
        ]);
        let expected: Vec<_> =
            expected.iter().map(|certainty| format!("endpoint:POST /api/login {certainty}")).collect();
        assert_eq!(targets(&graph, "page:/a"), expected, "{body}");
    }
}

/// A table library gets a list of columns, and a column draws a component.
#[test]
fn a_block_renders_what_is_in_the_columns_it_hands_to_a_table() {
    let graph = graph_of(&[
        ("src/Done.tsx", "export function Done() {\n  return <input type=\"checkbox\" />\n}\n"),
        (
            "src/columns.tsx",
            "import { Done } from \"./Done\"\n\nexport const columns = [\n  {\n    id: \"done\",\n    cell: () => (\n      <Done />\n    ),\n  },\n]\n",
        ),
        ("src/Table.tsx", "export function Table({ columns }) {\n  return <table>{columns.length}</table>\n}\n"),
        (
            "src/List.tsx",
            "import { Table } from \"./Table\"\nimport { columns } from \"./columns\"\n\nexport function List() {\n  return <Table columns={columns} />\n}\n",
        ),
        // Has columns of its own.
        (
            "src/Other.tsx",
            "import { Table } from \"./Table\"\n\nexport function Other() {\n  const columns = []\n  return <Table columns={columns} />\n}\n",
        ),
        (
            "src/App.tsx",
            "import { List } from \"./List\"\nimport { Other } from \"./Other\"\n\nexport function App() {\n  return <div><List /><Other /></div>\n}\n",
        ),
    ]);
    assert_eq!(targets(&graph, "component:List"), ["component:Done Guessed", "component:Table Proven"]);
    assert_eq!(targets(&graph, "component:Other"), ["component:Table Proven"]);
    // The proof is the line with the tag, not the function around it.
    let line = |from: &str, to: &str| {
        let link = graph.links.iter().find(|link| link.key.from.to_string() == from && link.key.to.to_string() == to);
        link.unwrap().evidence[0].location.line
    };
    assert_eq!([line("component:List", "component:Table"), line("component:Other", "component:Table")], [5, 5]);
}

#[test]
fn what_is_in_a_dialog_is_not_there_at_once() {
    let part =
        |name: &str| (format!("src/{name}.tsx"), format!("export function {name}() {{\n  return <p>a</p>\n}}\n"));
    let parts = ["Modal", "Inside", "Outside", "Both"].map(part);
    let mut files: Vec<_> = parts.iter().map(|(file, text)| (file.as_str(), text.as_str())).collect();
    files.push((
        "src/App.tsx",
        "import { Modal } from \"./Modal\"\nimport { Inside } from \"./Inside\"\nimport { Outside } from \"./Outside\"\nimport { Both } from \"./Both\"\n\nexport function App() {\n  return <div><Modal><div><Inside /><Both /></div></Modal><Outside /><Both /></div>\n}\nexport function Start() {\n  return <App />\n}\n",
    ));
    let graph = graph_of(&files);
    let links = graph.links.iter().filter(|link| link.key.from.to_string() == "component:App");
    let hidden: Vec<_> = links.filter(|link| link.in_dialog).map(|link| link.key.to.to_string()).collect();
    assert_eq!(hidden, ["component:Inside"]);
}

#[test]
fn a_tag_stands_for_the_component_that_its_file_leads_to() {
    let graph = graph_of(&[
        ("package.json", r#"{"dependencies":{"next":"15","react":"19"}}"#),
        (
            "app/a/[id]/page.tsx",
            "function Dialog() { fetch('/api/other', { method: 'POST' }); return <p />; }\nexport default function A() { return <Dialog />; }",
        ),
        (
            "app/b/page.tsx",
            "import Link from 'next/link';\nimport { useDialog } from '../../ui/dialog';\nexport default function B() { const { Dialog } = useDialog(); return <div><Link href='/' /><Dialog /></div>; }",
        ),
        (
            "ui/dialog.tsx",
            "export function Dialog() { fetch('/api/dialog', { method: 'POST' }); return <p />; }\nexport function useDialog() { return { Dialog }; }",
        ),
        ("ui/link.tsx", "export function Link() { return <svg />; }"),
        ("ui/icons.tsx", "import { Link } from './link';\nexport function Icons() { return <Link />; }"),
        (
            "app/c/page.tsx",
            "import { Icons } from '../../ui/icons';\nexport default function C() { return <Icons />; }",
        ),
        ("app/api/dialog/route.ts", "export async function POST() { return Response.json({}); }"),
        ("app/api/other/route.ts", "export async function POST() { return Response.json({}); }"),
    ]);
    let shown = |from: &str| {
        let links =
            graph.links.iter().filter(|link| link.key.kind == LinkKind::Renders && link.key.from.to_string() == from);
        links.map(|link| link.key.to.clone()).collect::<Vec<_>>()
    };
    let requested = |from: &[fastproj::graph::NodeId]| {
        from.iter().flat_map(|id| targets(&graph, &id.to_string())).collect::<Vec<_>>()
    };
    assert_eq!(
        requested(&shown("page:/b")),
        ["endpoint:POST /api/dialog Proven"],
        "and `Link` of Next.js is not the icon"
    );
    assert_eq!(requested(&shown("page:/a/:id")), ["endpoint:POST /api/other Proven"]);
    assert_eq!(shown("component:Icons").len(), 1);
    assert_ne!(shown("page:/a/:id"), shown("page:/b"));
}
