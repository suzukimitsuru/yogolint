//! `yogolint lsp` を起動し、標準入出力の JSON-RPC で話して確かめる。

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(20);

struct Client {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    next_id: i64,
}

impl Client {
    fn start(root: &Path) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_yogolint"))
            .arg("lsp")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = mpsc::channel();
        thread::spawn(move || {
            loop {
                let mut length = None;
                loop {
                    let mut line = String::new();
                    if stdout.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("Content-Length: ") {
                        length = value.parse::<usize>().ok();
                    }
                }
                let mut body = vec![0; length.unwrap()];
                stdout.read_exact(&mut body).unwrap();
                if sender.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        let mut client = Client {
            child,
            stdin,
            messages,
            next_id: 1,
        };
        let root_uri = uri(root);
        client.request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": root_uri,
                "initializationOptions": { "addTermCommand": true },
                "workspaceFolders": [{ "uri": root_uri, "name": "test" }],
                "capabilities": {
                    "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true, "relativePatternSupport": true } }
                },
            }),
        );
        client.notify("initialized", json!({}));
        client
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn send_request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// 応答が届くまでの報告の (URI, 規則) と、応答
    fn collect_until_response(&mut self, id: i64) -> (Vec<(String, Vec<String>)>, Value) {
        let mut published_codes = Vec::new();
        loop {
            let message = self.wait(|_| true);
            if message["method"] == "textDocument/publishDiagnostics" {
                let params = &message["params"];
                let file_uri = params["uri"].as_str().unwrap().to_string();
                published_codes.push((file_uri, codes(params["diagnostics"].as_array().unwrap())));
            } else if message["id"] == id && message.get("method").is_none() {
                return (published_codes, message);
            }
        }
    }

    /// 要求を送り、応答を待つ
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params);
        self.wait(|message| message["id"] == id && message.get("method").is_none())
    }

    fn wait(&mut self, matches: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = self
                .messages
                .recv_timeout(WAIT)
                .expect("サーバーから待つ通知が届かない");
            if matches(&message) {
                return message;
            }
        }
    }

    /// 文書の報告を待つ
    fn diagnostics(&mut self, file_uri: &str) -> Vec<Value> {
        let message = self.wait(|message| {
            message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == file_uri
        });
        message["params"]["diagnostics"].as_array().unwrap().clone()
    }

    fn open(&mut self, file_uri: &str, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": file_uri, "languageId": "rust", "version": 1, "text": text } }),
        );
    }

    fn update_document(&mut self, file_uri: &str, version: i32, text: &str) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": file_uri, "version": version },
                "contentChanges": [{ "text": text }],
            }),
        );
    }

    fn stop(mut self) {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        let status = self.child.wait().unwrap();
        assert!(status.success(), "{status}");
    }
}

fn uri(path: &Path) -> String {
    let path = path.canonicalize().unwrap();
    url_from_path(&path)
}

fn url_from_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text).to_string();
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = directory.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    directory
}

fn codes(diagnostics: &[Value]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn reports_open_document_with_utf16_ranges_and_rechecks_changes() {
    let directory = project(&[("src/lib.rs", "fn load() {}\n")]);
    let file_uri = uri(&directory.path().join("src/lib.rs"));
    let mut client = Client::start(directory.path());

    // 保存前の内容を検査する。😀 は UTF-16 で 2 単位
    client.open(&file_uri, "fn load() {}\n/* 😀 */ struct OrderMgr;\n");
    let diagnostics = client.diagnostics(&file_uri);
    assert_eq!(codes(&diagnostics), ["denied-word"]);
    let diagnostic = &diagnostics[0];
    assert_eq!(
        diagnostic["range"],
        json!({ "start": { "line": 1, "character": 21 }, "end": { "line": 1, "character": 24 } })
    );
    assert_eq!(diagnostic["severity"], 2);
    assert_eq!(diagnostic["source"], "yogolint");
    assert!(
        diagnostic["codeDescription"]["href"]
            .as_str()
            .unwrap()
            .contains("github.com")
    );

    client.update_document(&file_uri, 2, "fn load() {}\n");
    assert!(client.diagnostics(&file_uri).is_empty());

    client.notify("textDocument/didClose", json!({ "textDocument": { "uri": file_uri } }));
    assert!(client.diagnostics(&file_uri).is_empty());
    client.stop();
}

#[test]
fn reports_typescript_documents() {
    let directory = project(&[("src/order.ts", ""), ("src/view.tsx", "")]);
    let typescript_uri = uri(&directory.path().join("src/order.ts"));
    let tsx_uri = uri(&directory.path().join("src/view.tsx"));
    let mut client = Client::start(directory.path());

    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": typescript_uri, "languageId": "typescript", "version": 1,
            "text": "export class OrderMgr {}\n" } }),
    );
    assert_eq!(codes(&client.diagnostics(&typescript_uri)), ["denied-word"]);
    // 大文字で始まる関数はコンポーネントとして型の規則で検査する(先頭語の品詞を問わない)
    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": tsx_uri, "languageId": "typescriptreact", "version": 1,
            "text": "export function OrderView() {\n  return <div />;\n}\n" } }),
    );
    assert!(client.diagnostics(&tsx_uri).is_empty());
    client.stop();
}

#[test]
fn reports_python_documents() {
    let directory = project(&[("src/order.py", "")]);
    let python_uri = uri(&directory.path().join("src/order.py"));
    let mut client = Client::start(directory.path());

    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": python_uri, "languageId": "python", "version": 1,
            "text": "class OrderMgr:\n    pass\n\n# yogolint-disable-next-line info\norder_info = 1\n" } }),
    );
    assert_eq!(codes(&client.diagnostics(&python_uri)), ["denied-word"]);
    client.stop();
}

#[test]
fn reports_java_documents() {
    let directory = project(&[("src/Order.java", "")]);
    let java_uri = uri(&directory.path().join("src/Order.java"));
    let mut client = Client::start(directory.path());

    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": java_uri, "languageId": "java", "version": 1,
            "text": "class OrderMgr {\n    // yogolint-disable-next-line info\n    int orderInfo;\n}\n" } }),
    );
    assert_eq!(codes(&client.diagnostics(&java_uri)), ["denied-word"]);
    client.stop();
}

#[test]
fn baseline_findings_have_lowest_severity() {
    let directory = project(&[("src/lib.rs", "struct OrderMgr;\n")]);
    let output = Command::new(env!("CARGO_BIN_EXE_yogolint"))
        .arg("baseline")
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    let file_uri = uri(&directory.path().join("src/lib.rs"));
    let mut client = Client::start(directory.path());

    client.open(&file_uri, "struct OrderMgr;\nstruct UserMgr;\n");
    let diagnostics = client.diagnostics(&file_uri);
    let summary: Vec<(u64, u64, bool)> = diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic["range"]["start"]["line"].as_u64().unwrap(),
                diagnostic["severity"].as_u64().unwrap(),
                diagnostic["message"].as_str().unwrap().contains("ベースライン"),
            )
        })
        .collect();
    // 記録した OrderMgr は情報(3)、新しい UserMgr は警告(2)
    assert_eq!(summary, [(1, 2, false), (0, 3, true)]);
    client.stop();
}

#[test]
fn reloads_dictionaries_and_skips_excluded_files() {
    let directory = project(&[
        ("src/lib.rs", "fn load(kingaku: u32) {}\n"),
        ("src/generated/out.rs", "fn load(kingaku: u32) {}\n"),
        ("node_modules/order/index.ts", "function load(kingaku: number) {}\n"),
    ]);
    let file_uri = uri(&directory.path().join("src/lib.rs"));
    let generated_uri = uri(&directory.path().join("src/generated/out.rs"));
    let mut client = Client::start(directory.path());
    // 設定・辞書の変更を知らせてもらうよう登録する
    let registration = client.wait(|message| message["method"] == "client/registerCapability");
    let id = registration["id"].clone();
    client.send(json!({ "jsonrpc": "2.0", "id": id, "result": null }));

    client.open(&file_uri, "fn load(kingaku: u32) {}\n");
    assert_eq!(codes(&client.diagnostics(&file_uri)), ["unknown-word"]);

    fs::write(
        directory.path().join("yogolint.toml"),
        "exclude = [\"**/generated/**\"]\n",
    )
    .unwrap();
    fs::create_dir_all(directory.path().join(".yogolint/dicts")).unwrap();
    fs::write(
        directory.path().join(".yogolint/dicts/domain.toml"),
        "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"kingaku\"\npos = \"noun\"\ndescription = \"金額\"\n",
    )
    .unwrap();
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&directory.path().join("yogolint.toml")), "type": 1 }] }),
    );
    assert!(client.diagnostics(&file_uri).is_empty());

    client.open(&generated_uri, "fn load(shukka: u32) {}\n");
    assert!(client.diagnostics(&generated_uri).is_empty());

    // 設定に無くても、node_modules などの中は検査しない
    let module_uri = uri(&directory.path().join("node_modules/order/index.ts"));
    client.open(&module_uri, "function load(shukka: number) {}\n");
    assert!(client.diagnostics(&module_uri).is_empty());
    client.stop();
}

#[test]
fn uses_root_in_parent_directories() {
    let directory = project(&[
        (
            ".yogolint/dicts/domain.toml",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"kingaku\"\npos = \"noun\"\n",
        ),
        ("app/src/lib.rs", ""),
    ]);
    let file_uri = uri(&directory.path().join("app/src/lib.rs"));
    // 下位のフォルダを開く
    let mut client = Client::start(&directory.path().join("app"));
    let registration = client.wait(|message| message["method"] == "client/registerCapability");
    let watchers = registration["params"]["registrations"][0]["registerOptions"]["watchers"].to_string();
    // 開いたフォルダの外にある根のファイルも監視する
    assert!(
        watchers.contains("baseUri") && watchers.contains("\"yogolint.toml\""),
        "{watchers}"
    );
    client.open(&file_uri, "fn load(kingaku: u32, shukka: u32) {}\n");
    let diagnostics = client.diagnostics(&file_uri);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0]["message"].as_str().unwrap().contains("shukka"));
    client.stop();
}

#[test]
fn offers_to_add_unknown_words_to_the_domain_dictionary() {
    let directory = project(&[("src/lib.rs", "")]);
    let file_uri = uri(&directory.path().join("src/lib.rs"));
    let mut client = Client::start(directory.path());
    client.open(&file_uri, "struct OrderMgr;\nfn load(shukka: u32) {}\n");
    let diagnostics = client.diagnostics(&file_uri);
    assert_eq!(codes(&diagnostics), ["denied-word", "unknown-word"]);
    let mut quick_fixes = |diagnostics: &[Value], requested_kinds: Value| {
        let mut context = json!({ "diagnostics": diagnostics });
        if !requested_kinds.is_null() {
            context["only"] = requested_kinds;
        }
        let params = json!({
            "textDocument": { "uri": file_uri },
            "range": diagnostics[0]["range"],
            "context": context,
        });
        let response = client.request("textDocument/codeAction", params);
        response["result"].as_array().unwrap().clone()
    };
    let actions = quick_fixes(&diagnostics, Value::Null);
    let titles: Vec<&str> = actions.iter().map(|action| action["title"].as_str().unwrap()).collect();
    assert_eq!(
        titles,
        [
            "shukka を名詞としてドメイン辞書に加える",
            "shukka を動詞としてドメイン辞書に加える",
            "shukka を形容詞としてドメイン辞書に加える"
        ]
    );
    // 未知語でない報告と、クイックフィックス以外を求められたときは出さない
    assert!(quick_fixes(&diagnostics[..1], Value::Null).is_empty());
    assert!(quick_fixes(&diagnostics, json!(["refactor"])).is_empty());
    assert_eq!(quick_fixes(&diagnostics, json!(["quickfix"])).len(), 3);

    let argument = &actions[0]["command"]["arguments"][0];
    let path = directory
        .path()
        .canonicalize()
        .unwrap()
        .join(".yogolint/dicts/domain.toml");
    assert_eq!(argument["dictionary"], url_from_path(&path));
    // 引数の文をつないで書けば、辞書として読め、報告が消える
    let text = format!(
        "{}\n{}",
        argument["header"].as_str().unwrap(),
        argument["entry"].as_str().unwrap()
    );
    assert!(text.contains("word = \"shukka\"\npos = \"noun\"\n"), "{text}");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    client.notify("workspace/didChangeWatchedFiles", json!({ "changes": [] }));
    assert_eq!(codes(&client.diagnostics(&file_uri)), ["denied-word"]);
    client.stop();
}

#[cfg(unix)]
#[test]
fn quick_fix_keeps_the_path_used_by_the_client() {
    let directory = project(&[("order/src/lib.rs", "")]);
    let root = directory.path().canonicalize().unwrap();
    std::os::unix::fs::symlink(root.join("order"), root.join("link")).unwrap();
    // シンボリックリンクのパスで開いた文書には、同じパスの辞書を返す
    let file_uri = url_from_path(&root.join("link/src/lib.rs"));
    let mut client = Client::start(&root.join("order"));
    client.open(&file_uri, "fn load(shukka: u32) {}\n");
    let diagnostics = client.diagnostics(&file_uri);
    let response = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": file_uri },
            "range": diagnostics[0]["range"],
            "context": { "diagnostics": diagnostics },
        }),
    );
    assert_eq!(
        response["result"][0]["command"]["arguments"][0]["dictionary"],
        url_from_path(&root.join("link/.yogolint/dicts/domain.toml"))
    );
    client.stop();
}

#[test]
fn checks_all_files_on_request() {
    let directory = project(&[
        ("src/lib.rs", "struct OrderMgr;\n"),
        ("src/[id].ts", "function load(shukka: number) {}\n"),
        ("src/fine.rs", "fn load() {}\n"),
        ("generated/skip.rs", "struct UserMgr;\n"),
        ("yogolint.toml", "exclude = [\"generated/**\"]\n"),
    ]);
    let root = directory.path().canonicalize().unwrap();
    let source_uri = uri(&root.join("src/lib.rs"));
    let page_uri = uri(&root.join("src/[id].ts")).replace('[', "%5B").replace(']', "%5D");
    let mut client = Client::start(directory.path());
    client.open(&source_uri, "fn load() {}\n");
    assert!(client.diagnostics(&source_uri).is_empty());

    // 開いていないファイルも報告する。開いている文書は、保存前の内容で数える
    let id = client.send_request("yogolint/checkWorkspace", Value::Null);
    let (published_codes, response) = client.collect_until_response(id);
    assert_eq!(
        response["result"]["message"],
        "3 ファイル: エラー 0 件、警告 1 件、情報 0 件"
    );
    let reported: Vec<_> = published_codes.iter().filter(|(_, codes)| !codes.is_empty()).collect();
    assert_eq!(reported, [&(page_uri.clone(), vec!["unknown-word".to_string()])]);

    // 開いていないファイルの報告からも、辞書に加えられる
    let response = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": page_uri },
            "range": { "start": { "line": 0, "character": 14 }, "end": { "line": 0, "character": 20 } },
            "context": { "diagnostics": [{
                "range": { "start": { "line": 0, "character": 14 }, "end": { "line": 0, "character": 20 } },
                "message": "", "code": "unknown-word", "data": { "word": "shukka" },
            }] },
        }),
    );
    assert_eq!(response["result"].as_array().unwrap().len(), 3);

    // 閉じた文書は、保存してある内容の報告に替える
    client.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": source_uri } }),
    );
    assert_eq!(codes(&client.diagnostics(&source_uri)), ["denied-word"]);

    // 辞書が変われば、開いていないファイルも検査し直す
    fs::create_dir_all(root.join(".yogolint/dicts")).unwrap();
    fs::write(
        root.join(".yogolint/dicts/domain.toml"),
        "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"shukka\"\npos = \"noun\"\n",
    )
    .unwrap();
    client.notify("workspace/didChangeWatchedFiles", json!({ "changes": [] }));
    assert!(client.diagnostics(&page_uri).is_empty());
    assert_eq!(codes(&client.diagnostics(&source_uri)), ["denied-word"]);

    // 消したファイルの報告は、検査し直すと消える
    fs::remove_file(root.join("src/lib.rs")).unwrap();
    let id = client.send_request("yogolint/checkWorkspace", Value::Null);
    let (published_codes, response) = client.collect_until_response(id);
    assert_eq!(published_codes, [(source_uri, vec![])]);
    assert_eq!(
        response["result"]["message"],
        "2 ファイル: エラー 0 件、警告 0 件、情報 0 件"
    );
    client.stop();
}

#[test]
fn lists_unknown_words_by_count() {
    let dictionary = "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"nyuka\"\npos = \"noun\"\n";
    let directory = project(&[
        ("src/lib.rs", "fn load(nyuka: u32, zaiko: u32) {}\n"),
        ("src/stock.rs", "/* 😀 */ struct ShukkaDate;\nstruct ZaikoDate;\n"),
        ("src/open.rs", ""),
        ("inner/.yogolint/dicts/domain.toml", dictionary),
        ("inner/src/lib.rs", "fn load(nyuka: u32, zaiko: u32) {}\n"),
    ]);
    let root = directory.path().canonicalize().unwrap();
    let mut client = Client::start(&root);
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [{ "uri": uri(&root.join("inner")), "name": "inner" }], "removed": [] } }),
    );
    // 開いている文書は、保存前の内容で数える
    let open_uri = uri(&root.join("src/open.rs"));
    client.open(&open_uri, "struct ShukkaCode;\nstruct ShukkaName;\n");
    client.diagnostics(&open_uri);

    let id = client.send_request("yogolint/unknownWords", Value::Null);
    let (published_codes, response) = client.collect_until_response(id);
    // 「問題」パネルの報告は変えない
    assert!(published_codes.is_empty(), "{published_codes:?}");
    let words = response["result"]["words"].as_array().unwrap();
    let outer_url = url_from_path(&root.join(".yogolint/dicts/domain.toml"));
    let inner_url = url_from_path(&root.join("inner/.yogolint/dicts/domain.toml"));
    let summary: Vec<_> = words
        .iter()
        .map(|word| {
            (
                word["word"].as_str().unwrap(),
                word["count"].as_i64().unwrap(),
                word["terms"][0]["term"]["dictionary"].as_str().unwrap(),
            )
        })
        .collect();
    // 多い順、同じなら語の順。フォルダの辞書ごとに分けて数える
    assert_eq!(
        summary,
        [
            ("shukka", 3, outer_url.as_str()),
            ("zaiko", 2, outer_url.as_str()),
            ("nyuka", 1, outer_url.as_str()),
            ("zaiko", 1, inner_url.as_str()),
        ]
    );
    assert_eq!(words[2]["example"], "nyuka");
    assert_eq!(words[2]["uri"], uri(&root.join("src/lib.rs")));
    assert_eq!(
        words[2]["range"],
        json!({ "start": { "line": 0, "character": 8 }, "end": { "line": 0, "character": 13 } })
    );
    let labels: Vec<_> = words[0]["terms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|term| term["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["名詞", "動詞", "形容詞"]);
    client.stop();
}

#[test]
fn records_the_baseline_after_confirmation() {
    let directory = project(&[("src/lib.rs", "struct OrderMgr;\nstruct UserMgr;\n")]);
    let root = directory.path().canonicalize().unwrap();
    let source = root.join("src/lib.rs");
    let path = root.join(".yogolint/baseline.json");
    let source_uri = uri(&source);
    let mut client = Client::start(&root);
    // ベースラインは、保存前の内容でなく、保存してあるファイルから作る
    client.open(&source_uri, "struct BookMgr;\nstruct OrderMgr;\n");
    assert_eq!(client.diagnostics(&source_uri).len(), 2);
    let changes = |client: &mut Client| {
        let response = client.request("yogolint/baselineChanges", Value::Null);
        let baselines = response["result"]["baselines"].as_array().unwrap().clone();
        assert_eq!(baselines.len(), 1);
        baselines[0].clone()
    };
    let counts = |change: &Value| {
        (
            change["exists"] == true,
            change["removed"].clone(),
            change["added"].clone(),
        )
    };
    let record = |client: &mut Client, change: &Value, prune: bool| {
        let mut params = change.clone();
        params["prune"] = json!(prune);
        client.request("yogolint/recordBaseline", params)
    };

    // 調べるだけでは書かない。無いベースラインから、直した分だけを除くことはできない
    let change = changes(&mut client);
    assert_eq!(counts(&change), (false, json!(0), json!(2)));
    assert!(record(&mut client, &change, true)["error"].is_object());
    assert!(!path.exists());

    let id = client.send_request("yogolint/recordBaseline", {
        let mut params = change.clone();
        params["prune"] = json!(false);
        params
    });
    // 書いたら、開いている文書を検査し直す。記録した OrderMgr は情報になる
    let diagnostics = client.diagnostics(&source_uri);
    let severities: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| diagnostic["severity"].as_i64().unwrap())
        .collect();
    assert_eq!(severities, [2, 3]);
    let (_, response) = client.collect_until_response(id);
    assert_eq!(
        response["result"]["message"],
        ".yogolint/baseline.json に 2 件の報告を記録した(2 件を加え、0 件を除いた)"
    );
    let recorded = fs::read_to_string(&path).unwrap();
    // CLI で記録しても同じ内容になる
    let status = Command::new(env!("CARGO_BIN_EXE_yogolint"))
        .arg("baseline")
        .current_dir(&root)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), recorded);

    // 1つ直し、1つ足す
    let old = changes(&mut client);
    assert_eq!(counts(&old), (true, json!(0), json!(0)));
    fs::write(&source, "struct OrderMgr;\nstruct StockMgr;\n").unwrap();
    // 確かめた件数と違っていれば書かない
    let response = record(&mut client, &old, false);
    assert!(
        response["error"]["message"]
            .as_str()
            .unwrap()
            .contains("報告が変わった")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), recorded);

    let change = changes(&mut client);
    assert_eq!(counts(&change), (true, json!(1), json!(1)));
    let response = record(&mut client, &change, true);
    assert_eq!(
        response["result"]["message"],
        ".yogolint/baseline.json から、もう報告されない 1 件を除いた(残り 1 件)"
    );
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("OrderMgr") && !text.contains("StockMgr"), "{text}");
    client.stop();
}

#[test]
fn creates_files_and_exports_dictionaries_at_the_root() {
    let directory = project(&[("src/lib.rs", "")]);
    let root = directory.path().canonicalize().unwrap();
    let folder = json!({ "folder": uri(&root) });
    let mut client = Client::start(&root);
    let response = client.request("yogolint/createFiles", folder.clone());
    let result = &response["result"];
    assert_eq!(
        result["created"],
        json!(["yogolint.toml", ".yogolint/dicts/domain.toml"])
    );
    let config = root.join("yogolint.toml");
    assert_eq!(result["config"], url_from_path(&config));
    assert_eq!(
        result["dictionary"],
        url_from_path(&root.join(".yogolint/dicts/domain.toml"))
    );
    // 作ったままのファイルを、誤り無く読める
    let status = Command::new(env!("CARGO_BIN_EXE_yogolint"))
        .arg("check")
        .current_dir(&root)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());

    // 既にあるファイルは変えない。設定が読めなくても、根は分かる
    fs::write(&config, "unknown = 1\n").unwrap();
    let response = client.request("yogolint/createFiles", folder);
    assert_eq!(response["result"]["created"], json!([]));
    assert_eq!(fs::read_to_string(&config).unwrap(), "unknown = 1\n");
    // 開いていないフォルダには作らない
    let outside = project(&[]);
    let response = client.request("yogolint/createFiles", json!({ "folder": uri(outside.path()) }));
    assert!(response["error"].is_object());
    assert!(!outside.path().join("yogolint.toml").exists());
    client.stop();

    // 親に設定があれば、そこが根になる
    fs::write(&config, "").unwrap();
    let mut client = Client::start(&root.join("src"));
    let response = client.request(
        "yogolint/exportDictionaries",
        json!({ "folder": uri(&root.join("src")) }),
    );
    let general = root.join(".yogolint/dicts/general");
    assert_eq!(
        response["result"],
        json!({ "directory": url_from_path(&general), "count": 6 })
    );
    assert!(
        fs::metadata(general.join("deny.toml"))
            .unwrap()
            .permissions()
            .readonly()
    );
    client.stop();
}

#[test]
fn checks_each_file_with_the_deepest_folder() {
    let directory = project(&[
        ("src/lib.rs", "struct ShukkaDate;\n"),
        ("inner/src/lib.rs", "struct ShukkaDate;\n"),
        (
            "inner/.yogolint/dicts/domain.toml",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"shukka\"\npos = \"noun\"\n",
        ),
    ]);
    let mut client = Client::start(directory.path());
    let id = client.send_request("yogolint/checkWorkspace", Value::Null);
    let (published_codes, _) = client.collect_until_response(id);
    assert_eq!(published_codes.len(), 2);

    // 内側のフォルダを加えると、内側のファイルはその辞書で検査し直す
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [{ "uri": uri(&directory.path().join("inner")), "name": "inner" }], "removed": [] } }),
    );
    let inner_uri = uri(&directory.path().join("inner/src/lib.rs"));
    assert!(client.diagnostics(&inner_uri).is_empty());
    client.stop();
}

#[test]
fn follows_added_and_removed_folders() {
    let first = project(&[("src/lib.rs", "")]);
    let second = project(&[
        (
            ".yogolint/dicts/domain.toml",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"kingaku\"\npos = \"noun\"\n",
        ),
        ("src/lib.rs", ""),
    ]);
    let file_uri = uri(&second.path().join("src/lib.rs"));
    let folder = json!({ "uri": uri(second.path()), "name": "second" });
    let mut client = Client::start(first.path());
    client.open(&file_uri, "fn load(kingaku: u32, shukka: u32) {}\n");
    // ワークスペースの外の文書は検査しない
    assert!(client.diagnostics(&file_uri).is_empty());

    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [folder], "removed": [] } }),
    );
    // 監視を頼み直し、前の監視を取り消す
    let registration = client.wait(|message| message["method"] == "client/registerCapability");
    let id = registration["params"]["registrations"][0]["id"].clone();
    let removal = client.wait(|message| message["method"] == "client/unregisterCapability");
    assert_ne!(removal["params"]["unregisterations"][0]["id"], id);
    // 加えたフォルダの辞書で検査する
    let diagnostics = client.diagnostics(&file_uri);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0]["message"].as_str().unwrap().contains("shukka"));

    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [], "removed": [folder] } }),
    );
    assert!(client.diagnostics(&file_uri).is_empty());
    client.stop();
}

#[test]
fn reports_invalid_config_and_keeps_running() {
    let directory = project(&[
        ("yogolint.toml", "unknown-key = 1\n"),
        ("src/lib.rs", "struct OrderMgr;\n"),
    ]);
    let file_uri = uri(&directory.path().join("src/lib.rs"));
    let mut client = Client::start(directory.path());
    let message = client.wait(|message| message["method"] == "window/showMessage");
    assert_eq!(message["params"]["type"], 1);

    client.open(&file_uri, "struct OrderMgr;\n");
    assert!(client.diagnostics(&file_uri).is_empty());

    fs::write(directory.path().join("yogolint.toml"), "").unwrap();
    client.notify("workspace/didChangeWatchedFiles", json!({ "changes": [] }));
    assert_eq!(codes(&client.diagnostics(&file_uri)), ["denied-word"]);
    client.stop();
}
