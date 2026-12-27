//! 言語サーバー `yogolint lsp`。開いている文書を検査し、`textDocument/publishDiagnostics` で報告する。
//!
//! - 文書の内容はエディタから受け取る(保存前の内容を検査する)。変更は 300ms まとめてから検査する
//! - 設定・辞書・ベースラインは、ワークスペースのフォルダごとに読む(`--config` を指定すれば、それだけを使う)。
//!   フォルダに設定が無ければ、CLI と同じく親をたどる。型名は、読んだときにフォルダの対象ファイルの全てから集める。値の名前が型名で終われば名詞とみなすため
//! - 設定・辞書・ベースラインが変わったら(`workspace/didChangeWatchedFiles`)、読み直して開いている全文書を検査し直す
//! - 開いていないファイルは、頼まれたときだけ検査する(要求 `yogolint/checkWorkspace`)。大きなリポジトリでは重いため。
//!   一度頼まれたら、設定・辞書・ベースラインが変わるたびに全てのファイルを検査し直す(古い報告を残さないため)
//! - 未知語の一覧は、全てのファイルから数えて返す(要求 `yogolint/unknownWords`)。「問題」パネルの報告は変えない
//! - ベースラインは、加える件数と除く件数を先に返し(要求 `yogolint/baselineChanges`)、その件数を添えて頼まれたら書く
//!   (要求 `yogolint/recordBaseline`)。CI と同じ結果になるよう、保存してあるファイルから作る
//! - 設定とドメイン辞書のひな形を作り(要求 `yogolint/createFiles`)、標準辞書を参照用に書き出す
//!   (要求 `yogolint/exportDictionaries`)。場所は、CLI と同じ根
//! - ワークスペースにフォルダを加えたり外したりしたら(`workspace/didChangeWorkspaceFolders`)、その分を読み、
//!   開いている全文書を検査し直す
//! - 未知語の報告には、ドメイン辞書に加えるクイックフィックスを出す(`textDocument/codeAction`)。項目の文と
//!   書く場所だけを決め、書き込みはクライアントのコマンド `yogolint.addTerm` に任せる(辞書を編集中かもしれないため)
//! - ベースラインに記録した報告は、情報として出す(CI では報告しないが、エディタでは見えるようにする)
//! - 位置は UTF-16 の単位で送る(LSP の既定)

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionParams, CodeDescription, Command, Diagnostic, DiagnosticSeverity,
    DidChangeTextDocumentParams, DidChangeWorkspaceFoldersParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, InitializeParams, MessageType, NumberOrString, Position, PublishDiagnosticsParams,
    Range, ShowMessageParams, Uri, WorkspaceFolder,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use yogolint_core::extract::Extraction;
use yogolint_core::{Finding, Language, Linter, Rule, Severity};

use crate::baseline::Baseline;
use crate::files::Filter;
use crate::output::{FileFinding, Summary, message, summary_text};
use crate::scaffold::{DOMAIN_DICTIONARY_HEADER, create_files, reference_layers, write_references};
use crate::workspace::{
    BASELINE_FILE, CONFIG_FILE, DOMAIN_DICTIONARY_FILE, Extracted, OLD_BASELINE_FILE, REFERENCE_DICTIONARIES,
    Workspace, find_root, reported,
};

/// 文書の変更をまとめる時間
const CHANGE_DELAY: Duration = Duration::from_millis(300);
/// 設定・辞書・ベースラインの変更をまとめる時間。1回の保存を、監視と拡張の両方が知らせることがある
const RELOAD_DELAY: Duration = Duration::from_millis(100);
/// ドメイン辞書に項目を加える、クライアントのコマンド。initialize の `initializationOptions.addTermCommand` が
/// true のクライアントだけが持つ
const ADD_TERM_COMMAND: &str = "yogolint.addTerm";
/// クイックフィックスで選べる品詞: (辞書に書く名前, 表示)
const TERM_PARTS_OF_SPEECH: [(&str, &str); 3] = [("noun", "名詞"), ("verb", "動詞"), ("adjective", "形容詞")];
/// README の「規則」の節
const RULES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "#%E8%A6%8F%E5%89%87");

pub fn run(config_path: Option<&Path>) -> Result<()> {
    let (connection, io_threads) = Connection::stdio();
    let (id, params) = connection.initialize_start()?;
    let params: InitializeParams = serde_json::from_value(params).context("initialize の引数が不正")?;
    let supports_add_term = params
        .initialization_options
        .as_ref()
        .and_then(|options| options.get("addTermCommand")?.as_bool())
        .unwrap_or(false);
    let result = json!({
        "capabilities": {
            // 文書の内容を毎回全て受け取る
            "textDocumentSync": { "openClose": true, "change": 1 },
            "codeActionProvider": if supports_add_term { json!({ "codeActionKinds": ["quickfix"] }) } else { json!(false) },
            "workspace": { "workspaceFolders": { "supported": true, "changeNotifications": true } },
        },
        "serverInfo": { "name": "yogolint", "version": env!("CARGO_PKG_VERSION") },
    });
    connection.initialize_finish(id, result)?;

    let mut server = Server::new(&connection, project_roots(&params, config_path)?);
    server.show_load_errors()?;
    if watched_files_capability(&params, "dynamicRegistration") {
        server.watcher = Some(Watcher {
            supports_relative_patterns: watched_files_capability(&params, "relativePatternSupport"),
            registration: 0,
        });
        server.register_watchers()?;
    }
    server.main_loop()?;
    drop(server);
    drop(connection);
    io_threads.join()?;
    Ok(())
}

/// 検査の単位: (フォルダ, 設定ファイル)。設定ファイルが None なら、フォルダから親をたどって見つけた設定(無ければ既定値)
fn project_roots(params: &InitializeParams, config_path: Option<&Path>) -> Result<Vec<(PathBuf, Option<PathBuf>)>> {
    if let Some(path) = config_path {
        let path = path
            .canonicalize()
            .with_context(|| format!("設定 {} が無い", path.display()))?;
        let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
        return Ok(vec![(root, Some(path))]);
    }
    #[allow(deprecated)]
    let uris: Vec<&Uri> = match (&params.workspace_folders, &params.root_uri) {
        (Some(folders), _) if !folders.is_empty() => folders.iter().map(|folder| &folder.uri).collect(),
        (_, Some(root)) => vec![root],
        _ => vec![],
    };
    Ok(uris
        .into_iter()
        .filter_map(file_path)
        .map(|folder| (folder, None))
        .collect())
}

fn watched_files_capability(params: &InitializeParams, name: &str) -> bool {
    params
        .capabilities
        .workspace
        .as_ref()
        .and_then(|workspace| serde_json::to_value(workspace.did_change_watched_files).ok())
        .and_then(|watched| watched.get(name)?.as_bool())
        .unwrap_or(false)
}

fn file_path(uri: &Uri) -> Option<PathBuf> {
    url::Url::parse(uri.as_str()).ok()?.to_file_path().ok()
}

/// `path` の親のうち、リンクをたどった後が `directory` の物。無ければ `directory`。
/// 途中にシンボリックリンクがあるとき、リンクをたどった後のパスをクライアントに返すと、エディタが同じファイルを
/// 別の文書として開き、保存していない変更が食い違う
fn client_ancestor(path: &Path, directory: &Path) -> PathBuf {
    path.ancestors()
        .find(|ancestor| canonical(ancestor) == *directory)
        .unwrap_or(directory)
        .to_path_buf()
}

fn file_url(path: &Path) -> Result<String> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|()| anyhow::anyhow!("{} を URI にできない", path.display()))
}

/// 要求の引数を読んで処理し、結果か誤りの応答にする
fn respond<P: DeserializeOwned>(request: Request, handle: impl FnOnce(P) -> Result<Value>) -> Response {
    match serde_json::from_value(request.params) {
        Ok(params) => match handle(params) {
            Ok(result) => Response::new_ok(request.id, result),
            Err(error) => Response::new_err(request.id, ErrorCode::RequestFailed as i32, format!("{error:#}")),
        },
        Err(error) => Response::new_err(request.id, ErrorCode::InvalidParams as i32, error.to_string()),
    }
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// ワークスペースのフォルダ1つ分の設定・辞書・型名・ベースライン
struct Project {
    /// クライアントが使うパス。シンボリックリンクを含むことがある
    folder: PathBuf,
    /// `folder` のリンクをたどった後のパス
    root: PathBuf,
    config_path: Option<PathBuf>,
    /// 読めなければ、その理由
    state: Result<Loaded, String>,
}

struct Loaded {
    root: PathBuf,
    filter: Filter,
    linter: Linter,
    baseline: Option<Baseline>,
}

impl Project {
    /// 設定・辞書を読む。型名を集めるときに抽出した対象ファイルも返す
    fn load(folder: PathBuf, config_path: Option<PathBuf>) -> (Project, Vec<Extracted>) {
        let root = canonical(&folder);
        let (state, extracted) = match Loaded::load(&root, config_path.as_deref()) {
            Ok((loaded, extracted)) => (Ok(loaded), extracted),
            Err(error) => (Err(format!("{error:#}")), Vec::new()),
        };
        let project = Project {
            folder,
            root,
            config_path,
            state,
        };
        (project, extracted)
    }

    /// フォルダの中のファイルの URI を、クライアントが使うパスで作る
    fn file_uri(&self, path: &Path) -> Option<Uri> {
        let relative = path.strip_prefix(&self.root).ok()?;
        let url = url::Url::from_file_path(self.folder.join(relative)).ok()?;
        // url クレートは、URI の仕様で使えない文字の一部を残す(`[id].tsx` など)
        let text = ['[', ']', '|', '^', '\\']
            .iter()
            .fold(url.to_string(), |text, &character| {
                text.replace(character, &format!("%{:02X}", character as u32))
            });
        text.parse().ok()
    }
}

impl Loaded {
    fn load(root: &Path, config_path: Option<&Path>) -> Result<(Loaded, Vec<Extracted>)> {
        let workspace = match config_path {
            Some(path) => Workspace::load(Some(path))?,
            None => Workspace::load_directory(&find_root(root))?,
        };
        let (linter, extracted) = workspace.linter_with_type_names()?;
        let loaded = Loaded {
            root: workspace.root.clone(),
            filter: workspace.filter()?,
            linter,
            baseline: Baseline::read(&workspace.baseline_path())?,
        };
        Ok((loaded, extracted))
    }
}

struct Document {
    uri: Uri,
    path: PathBuf,
    version: i32,
    text: String,
}

/// 設定・辞書・ベースラインの監視の頼み方
struct Watcher {
    supports_relative_patterns: bool,
    /// 頼んだ回数。フォルダが変わるたびに頼み直すので、ID を分けるのに使う
    registration: usize,
}

struct Server<'a> {
    connection: &'a Connection,
    /// クライアントが監視を受け付けなければ None
    watcher: Option<Watcher>,
    projects: Vec<Project>,
    /// URI の文字列 → 文書
    documents: HashMap<String, Document>,
    /// 検査を待つ文書と、検査する時刻
    pending: HashMap<String, Instant>,
    /// 設定・辞書・ベースラインを読み直す時刻
    reload_at: Option<Instant>,
    /// 開いていないファイルも検査するか。`yogolint/checkWorkspace` を受けたら true
    checks_workspace: bool,
    /// 報告を送ってある、開いていないファイル
    published_files: HashMap<PathBuf, Uri>,
}

/// 未知語1つの出現回数と、最初に見つかった例
struct UnknownWord {
    count: usize,
    example: String,
    uri: Uri,
    range: Range,
}

/// ベースラインを記録し直したときの、件数の変化。利用者に示し、確かめた値を `yogolint/recordBaseline` で受け取る
#[derive(PartialEq, Serialize, Deserialize)]
struct BaselineCounts {
    /// ベースラインのパス
    baseline: String,
    /// ファイルがあるか
    #[serde(rename = "exists")]
    has_file: bool,
    /// もう報告されない記録の件数
    #[serde(rename = "removed")]
    removed_count: usize,
    /// 記録に無い報告の件数
    #[serde(rename = "added")]
    added_count: usize,
}

struct BaselineChange {
    counts: BaselineCounts,
    path: PathBuf,
    /// 今の報告を全て記録したベースライン
    full_baseline: Baseline,
    /// 直した分だけを除いたベースライン。ファイルが無ければ None
    pruned_baseline: Option<Baseline>,
}

#[derive(Deserialize)]
struct FolderParams {
    /// ワークスペースのフォルダの URI
    folder: Uri,
}

#[derive(Deserialize)]
struct RecordBaselineParams {
    /// `yogolint/baselineChanges` が返した値
    #[serde(flatten)]
    counts: BaselineCounts,
    /// 直した分だけを除くか。false なら、今の報告を全て記録する
    prune: bool,
}

/// 1ファイルの検査の結果
struct Diagnosis {
    diagnostics: Vec<Diagnostic>,
    /// ベースラインに記録の無い報告
    new_findings: Vec<FileFinding>,
    /// ベースラインに記録してある報告の件数
    recorded: usize,
}

impl<'a> Server<'a> {
    fn new(connection: &'a Connection, roots: Vec<(PathBuf, Option<PathBuf>)>) -> Server<'a> {
        Server {
            connection,
            watcher: None,
            projects: roots
                .into_iter()
                .map(|(folder, config_path)| Project::load(folder, config_path).0)
                .collect(),
            documents: HashMap::new(),
            pending: HashMap::new(),
            reload_at: None,
            checks_workspace: false,
            published_files: HashMap::new(),
        }
    }

    fn main_loop(&mut self) -> Result<()> {
        loop {
            let timeout = self
                .pending
                .values()
                .chain(self.reload_at.as_ref())
                .min()
                .map(|deadline| deadline.saturating_duration_since(Instant::now()))
                .unwrap_or(Duration::from_secs(3600));
            match self.connection.receiver.recv_timeout(timeout) {
                Ok(Message::Request(request)) => {
                    if self.connection.handle_shutdown(&request)? {
                        return Ok(());
                    }
                    self.answer_request(request)?;
                }
                Ok(Message::Notification(notification)) => {
                    if notification.method == "exit" {
                        return Ok(());
                    }
                    self.apply_notification(notification)?;
                }
                // client/registerCapability・client/unregisterCapability への応答
                Ok(Message::Response(_)) => {}
                Err(error) if error.is_timeout() => {}
                Err(_) => return Ok(()),
            }
            if self.reload_at.is_some_and(|deadline| deadline <= Instant::now()) {
                self.reload()?;
            }
            self.publish_due()?;
        }
    }

    fn answer_request(&mut self, request: Request) -> Result<()> {
        let response = match request.method.as_str() {
            "textDocument/codeAction" => match serde_json::from_value(request.params) {
                Ok(params) => Response::new_ok(request.id, self.quick_fixes(params)),
                Err(error) => Response::new_err(request.id, ErrorCode::InvalidParams as i32, error.to_string()),
            },
            "yogolint/checkWorkspace" => {
                self.checks_workspace = true;
                let summary = self.reload()?;
                // 検査できたフォルダが無ければ、読めない理由を `show_load_errors` が知らせている
                let is_checked = self.projects.iter().any(|project| project.state.is_ok());
                let message = is_checked.then(|| summary_text(&summary));
                Response::new_ok(request.id, json!({ "message": message }))
            }
            "yogolint/unknownWords" => Response::new_ok(request.id, json!({ "words": self.unknown_words()? })),
            "yogolint/baselineChanges" => {
                let changes = self.baseline_changes()?;
                Response::new_ok(
                    request.id,
                    json!({ "baselines": changes.map(|changes| {
                    changes.into_iter().map(|change| change.counts).collect::<Vec<_>>()
                }) }),
                )
            }
            "yogolint/recordBaseline" => respond(request, |params| {
                Ok(json!({ "message": self.record_baseline(params)? }))
            }),
            "yogolint/createFiles" => respond(request, |params: FolderParams| {
                let root = self.root_of(&params.folder)?;
                let created_files = create_files(&root)?;
                self.reload()?;
                Ok(json!({
                    "created": created_files,
                    "config": file_url(&root.join(CONFIG_FILE))?,
                    "dictionary": file_url(&root.join(DOMAIN_DICTIONARY_FILE))?,
                }))
            }),
            "yogolint/exportDictionaries" => respond(request, |params: FolderParams| {
                let directory = self.root_of(&params.folder)?.join(REFERENCE_DICTIONARIES);
                let paths = write_references(&directory, &reference_layers())?;
                Ok(json!({ "directory": file_url(&directory)?, "count": paths.len() }))
            }),
            _ => return self.reply_unsupported(request),
        };
        self.connection.sender.send(response.into())?;
        Ok(())
    }

    /// 文書の検査に使うドメイン辞書の場所。設定を読めていなければ None
    fn domain_dictionary_url(&self, uri: &Uri) -> Option<url::Url> {
        let path = file_path(uri)?;
        let project = &self.projects[self.project_index(&canonical(&path))?];
        let root = client_ancestor(&path, &project.state.as_ref().ok()?.root);
        url::Url::from_file_path(root.join(DOMAIN_DICTIONARY_FILE)).ok()
    }

    /// ワークスペースのフォルダの根を、クライアントが使うパスで返す。設定が読めなくても答える
    fn root_of(&self, folder: &Uri) -> Result<PathBuf> {
        // `--config` を指定していれば、フォルダに関わらず、その設定のあるフォルダ
        if let Some(project) = self.projects.iter().find(|project| project.config_path.is_some()) {
            return Ok(project.root.clone());
        }
        let path = file_path(folder).context("ファイルのフォルダではない")?;
        let root = canonical(&path);
        let is_open = self.projects.iter().any(|project| project.root == root);
        anyhow::ensure!(is_open, "{} はワークスペースのフォルダではない", path.display());
        Ok(client_ancestor(&path, &find_root(&root)))
    }

    /// 未知語をドメイン辞書に加えるクイックフィックス。語ごとに、品詞の数だけ出す
    fn quick_fixes(&self, params: CodeActionParams) -> Vec<CodeAction> {
        let is_requested = params.context.only.is_none_or(|kinds| {
            kinds
                .iter()
                .any(|kind| [CodeActionKind::EMPTY, CodeActionKind::QUICKFIX].contains(kind))
        });
        let dictionary = self.domain_dictionary_url(&params.text_document.uri);
        let Some(dictionary) = dictionary.filter(|_| is_requested) else {
            return Vec::new();
        };
        params
            .context
            .diagnostics
            .iter()
            .filter_map(|diagnostic| Some((diagnostic, unknown_word(diagnostic)?)))
            .flat_map(|(diagnostic, word)| {
                TERM_PARTS_OF_SPEECH.map(|(pos, label)| {
                    let title = format!("{word} を{label}としてドメイン辞書に加える");
                    CodeAction {
                        title: title.clone(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        diagnostics: Some(vec![diagnostic.clone()]),
                        command: Some(Command {
                            title,
                            command: ADD_TERM_COMMAND.to_string(),
                            arguments: Some(vec![new_term(dictionary.as_str(), word, pos)]),
                        }),
                        ..CodeAction::default()
                    }
                })
            })
            .collect()
    }

    /// 全てのファイルの未知語を、出現回数の多い順に返す。設定を読めたフォルダが無ければ None。
    /// ベースラインに記録した報告も数える(`yogolint words` と同じ)
    fn unknown_words(&mut self) -> Result<Option<Vec<Value>>> {
        let mut extracted = self.load_projects()?;
        if self.projects.iter().all(|project| project.state.is_err()) {
            return Ok(None);
        }
        // 開いている文書は、保存前の内容で数える
        for document in self.documents.values() {
            for (project, files) in self.projects.iter_mut().zip(&mut extracted) {
                let file = files.iter_mut().find(|(path, ..)| *path == document.path);
                if let (Ok(loaded), Some((_, language, text, extraction))) = (&mut project.state, file) {
                    *extraction = loaded
                        .linter
                        .extract(*language, &document.text)
                        .map_err(anyhow::Error::msg)?;
                    loaded.linter.add_type_names(extraction);
                    text.clone_from(&document.text);
                }
            }
        }
        // (ドメイン辞書, 語) → 件数と例。フォルダごとに辞書が違うことがある
        let mut counts: HashMap<(String, String), UnknownWord> = HashMap::new();
        for (index, files) in extracted.into_iter().enumerate() {
            let mut dictionary = None;
            for (path, language, text, extraction) in files {
                let project = &self.projects[index];
                let (Ok(loaded), Some(uri)) = (&project.state, project.file_uri(&path)) else {
                    continue;
                };
                if self.project_index(&path) != Some(index) {
                    continue;
                }
                let mut lines = None;
                for finding in loaded.linter.check_extraction(language, &text, &extraction) {
                    if finding.rule != Rule::UnknownWord || finding.severity == Severity::None {
                        continue;
                    }
                    if dictionary.is_none() {
                        dictionary = self.domain_dictionary_url(&uri).map(String::from);
                    }
                    let Some(dictionary) = &dictionary else {
                        continue;
                    };
                    let lines = lines.get_or_insert_with(|| LineIndex::new(&text));
                    counts
                        .entry((dictionary.clone(), finding.word.clone()))
                        .or_insert_with(|| UnknownWord {
                            count: 0,
                            example: finding.identifier.clone(),
                            uri: uri.clone(),
                            range: lines.range(&finding),
                        })
                        .count += 1;
                }
            }
        }
        let mut words: Vec<_> = counts.into_iter().collect();
        words.sort_by(|((a_dictionary, a_word), a), ((b_dictionary, b_word), b)| {
            (b.count, a_word, a_dictionary).cmp(&(a.count, b_word, b_dictionary))
        });
        let words = words.into_iter().map(|((dictionary, word), unknown)| {
            json!({
                "word": word,
                "count": unknown.count,
                "example": unknown.example,
                "uri": unknown.uri,
                "range": unknown.range,
                "terms": TERM_PARTS_OF_SPEECH.map(|(pos, label)| {
                    json!({ "label": label, "term": new_term(&dictionary, &word, pos) })
                }),
            })
        });
        Ok(Some(words.collect()))
    }

    /// ベースラインごとに、記録し直したときの変化を調べる。設定を読めたフォルダが無ければ None。
    /// CLI の `yogolint baseline` と同じく、根の下の対象ファイルを全て検査する
    fn baseline_changes(&mut self) -> Result<Option<Vec<BaselineChange>>> {
        let extracted = self.load_projects()?;
        let mut changes: Vec<BaselineChange> = Vec::new();
        for (project, files) in self.projects.iter().zip(&extracted) {
            let Ok(loaded) = &project.state else {
                continue;
            };
            let path = loaded.root.join(BASELINE_FILE);
            // 同じ根を持つフォルダが2つあっても、ベースラインは1つ
            if changes.iter().any(|change| change.path == path) {
                continue;
            }
            let findings = files
                .iter()
                .flat_map(|(path, language, text, extraction)| {
                    let findings = loaded.linter.check_extraction(*language, text, extraction);
                    findings.into_iter().map(|finding| FileFinding {
                        path: path.clone(),
                        finding,
                    })
                })
                .collect();
            let findings = reported(findings);
            let full_baseline = Baseline::from_findings(&loaded.root, &findings);
            let (pruned_baseline, removed_count, added_count) = match &loaded.baseline {
                Some(baseline) => {
                    let (pruned, removed_count, added_count) = baseline.pruned(&loaded.root, findings);
                    (Some(pruned), removed_count, added_count)
                }
                None => (None, 0, findings.len()),
            };
            changes.push(BaselineChange {
                counts: BaselineCounts {
                    baseline: path.display().to_string(),
                    has_file: pruned_baseline.is_some(),
                    removed_count,
                    added_count,
                },
                path,
                full_baseline,
                pruned_baseline,
            });
        }
        let is_loaded = self.projects.iter().any(|project| project.state.is_ok());
        Ok(is_loaded.then_some(changes))
    }

    /// ベースラインを書き、結果の文を返す。利用者が確かめた件数と違っていれば書かない
    fn record_baseline(&mut self, params: RecordBaselineParams) -> Result<String> {
        let changes = self.baseline_changes()?.unwrap_or_default();
        let change = changes
            .into_iter()
            .find(|change| change.counts == params.counts)
            .context("確かめた後で報告が変わったので、記録しなかった。もう一度実行する")?;
        let BaselineCounts {
            removed_count: removed,
            added_count: added,
            ..
        } = change.counts;
        let message = if params.prune {
            let pruned = change
                .pruned_baseline
                .context("ベースラインが無いので、直した分だけを除くことはできない")?;
            pruned.write(&change.path)?;
            format!(
                "{BASELINE_FILE} から、もう報告されない {removed} 件を除いた(残り {} 件)",
                pruned.finding_count()
            )
        } else {
            change.full_baseline.write(&change.path)?;
            format!(
                "{BASELINE_FILE} に {} 件の報告を記録した({added} 件を加え、{removed} 件を除いた)",
                change.full_baseline.finding_count()
            )
        };
        self.reload()?;
        Ok(message)
    }

    fn apply_notification(&mut self, notification: Notification) -> Result<()> {
        match notification.method.as_str() {
            "textDocument/didOpen" => {
                let params: DidOpenTextDocumentParams = serde_json::from_value(notification.params)?;
                let document = params.text_document;
                let key = document.uri.as_str().to_string();
                let Some(path) = file_path(&document.uri) else {
                    return Ok(());
                };
                self.documents.insert(
                    key.clone(),
                    Document {
                        uri: document.uri,
                        path: canonical(&path),
                        version: document.version,
                        text: document.text,
                    },
                );
                self.pending.remove(&key);
                self.publish(&key)?;
            }
            "textDocument/didChange" => {
                let params: DidChangeTextDocumentParams = serde_json::from_value(notification.params)?;
                let key = params.text_document.uri.as_str().to_string();
                if let Some(document) = self.documents.get_mut(&key) {
                    // 全体を送る設定なので、最後の変更が文書の全体
                    if let Some(change) = params.content_changes.into_iter().last() {
                        document.text = change.text;
                    }
                    document.version = params.text_document.version;
                    self.pending.insert(key, Instant::now() + CHANGE_DELAY);
                }
            }
            "textDocument/didClose" => {
                let params: DidCloseTextDocumentParams = serde_json::from_value(notification.params)?;
                let key = params.text_document.uri.as_str().to_string();
                self.pending.remove(&key);
                if let Some(document) = self.documents.remove(&key) {
                    self.publish_closed(document)?;
                }
            }
            "workspace/didChangeWatchedFiles" => self.reload_at = Some(Instant::now() + RELOAD_DELAY),
            "workspace/didChangeWorkspaceFolders" => {
                let params: DidChangeWorkspaceFoldersParams = serde_json::from_value(notification.params)?;
                let roots = |folders: Vec<WorkspaceFolder>| -> Vec<PathBuf> {
                    folders.iter().filter_map(|folder| file_path(&folder.uri)).collect()
                };
                self.update_folders(roots(params.event.removed), roots(params.event.added))?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 設定・辞書・ベースラインを読み直し、開いている全文書を検査し直す。ワークスペースの検査を頼まれていれば、
    /// 開いていないファイルも検査する。検査した件数を返す
    fn reload(&mut self) -> Result<Summary> {
        self.reload_at = None;
        let extracted = self.load_projects()?;
        let mut diagnoses = self.publish_all()?;
        if self.checks_workspace {
            diagnoses.extend(self.publish_unopened(extracted)?);
        }
        let files = diagnoses.len();
        let recorded = diagnoses.iter().map(|diagnosis| diagnosis.recorded).sum();
        let findings: Vec<FileFinding> = diagnoses
            .into_iter()
            .flat_map(|diagnosis| diagnosis.new_findings)
            .collect();
        let mut summary = Summary::new(&findings, files);
        summary.baselined = recorded;
        Ok(summary)
    }

    /// 設定・辞書・ベースラインを読み直す。フォルダごとの、抽出した対象ファイルを返す
    fn load_projects(&mut self) -> Result<Vec<Vec<Extracted>>> {
        let (projects, extracted) = std::mem::take(&mut self.projects)
            .into_iter()
            .map(|project| Project::load(project.folder, project.config_path))
            .unzip();
        self.projects = projects;
        self.show_load_errors()?;
        Ok(extracted)
    }

    /// 開いていないファイルを検査して報告を送る。前に送った報告のうち、もう無い物は消す
    fn publish_unopened(&mut self, extracted: Vec<Vec<Extracted>>) -> Result<Vec<Diagnosis>> {
        let opened: HashSet<PathBuf> = self.documents.values().map(|document| document.path.clone()).collect();
        let mut previous_files = std::mem::take(&mut self.published_files);
        let mut diagnoses = Vec::new();
        for (index, files) in extracted.into_iter().enumerate() {
            for (path, language, text, extraction) in files {
                // フォルダが重なっていれば、最も深いフォルダの設定で検査する。親で見つけた根の、フォルダの外のファイルは除く
                if opened.contains(&path) || self.project_index(&path) != Some(index) {
                    continue;
                }
                let project = &self.projects[index];
                let (Ok(loaded), Some(uri)) = (&project.state, project.file_uri(&path)) else {
                    continue;
                };
                let mut diagnosis = diagnose_extraction(loaded, &path, language, &text, &extraction);
                let had_diagnostics = previous_files.remove(&path).is_some();
                let diagnostics = std::mem::take(&mut diagnosis.diagnostics);
                if !diagnostics.is_empty() {
                    self.published_files.insert(path, uri.clone());
                }
                if !diagnostics.is_empty() || had_diagnostics {
                    self.send_diagnostics(uri, diagnostics, None)?;
                }
                diagnoses.push(diagnosis);
            }
        }
        for (path, uri) in previous_files {
            if !opened.contains(&path) {
                self.send_diagnostics(uri, Vec::new(), None)?;
            }
        }
        Ok(diagnoses)
    }

    /// 閉じた文書の報告を消す。ワークスペースの検査を頼まれていれば、保存してある内容の報告に替える
    fn publish_closed(&mut self, document: Document) -> Result<()> {
        self.published_files.remove(&document.path);
        let mut diagnostics = Vec::new();
        if self.checks_workspace
            && let Some(index) = self.project_index(&document.path)
            && let Ok(loaded) = &mut self.projects[index].state
            && let Ok(text) = fs::read_to_string(&document.path)
            && let Some(diagnosis) = diagnose(loaded, &document.path, &text)
        {
            diagnostics = diagnosis.diagnostics;
        }
        if !diagnostics.is_empty() {
            self.published_files.insert(document.path, document.uri.clone());
        }
        self.send_diagnostics(document.uri, diagnostics, None)
    }

    /// ワークスペースから外したフォルダと、加えたフォルダを反映する
    fn update_folders(&mut self, removed_folders: Vec<PathBuf>, added_folders: Vec<PathBuf>) -> Result<()> {
        // `--config` を指定していれば、フォルダに関わらずその設定だけを使う
        if self.projects.iter().any(|project| project.config_path.is_some()) {
            return Ok(());
        }
        let removed_roots: Vec<PathBuf> = removed_folders.iter().map(|folder| canonical(folder)).collect();
        self.projects.retain(|project| !removed_roots.contains(&project.root));
        for folder in added_folders {
            let root = canonical(&folder);
            if self.projects.iter().any(|project| project.root == root) {
                continue;
            }
            let (project, _) = Project::load(folder, None);
            self.show_load_error(&project)?;
            self.projects.push(project);
        }
        self.register_watchers()?;
        if self.checks_workspace {
            self.reload()?;
        } else {
            self.publish_all()?;
        }
        Ok(())
    }

    /// 開いている全文書を検査して報告を送る。対象のファイルの結果を返す
    fn publish_all(&mut self) -> Result<Vec<Diagnosis>> {
        self.pending.clear();
        let keys: Vec<String> = self.documents.keys().cloned().collect();
        let mut diagnoses = Vec::new();
        for key in keys {
            diagnoses.extend(self.publish(&key)?);
        }
        Ok(diagnoses)
    }

    fn publish_due(&mut self) -> Result<()> {
        let now = Instant::now();
        let due: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due {
            self.pending.remove(&key);
            self.publish(&key)?;
        }
        Ok(())
    }

    /// 文書を含むフォルダのうち、最も深いもの
    fn project_index(&self, path: &Path) -> Option<usize> {
        (0..self.projects.len())
            .filter(|&index| path.starts_with(&self.projects[index].root))
            .max_by_key(|&index| self.projects[index].root.components().count())
    }

    /// 文書を検査して報告を送る。検査の対象でなければ None を返す
    fn publish(&mut self, key: &str) -> Result<Option<Diagnosis>> {
        let Some(document) = self.documents.get(key) else {
            return Ok(None);
        };
        let project = self.project_index(&document.path);
        let mut diagnosis = match project.map(|index| &mut self.projects[index].state) {
            Some(Ok(loaded)) => diagnose(loaded, &document.path, &document.text),
            _ => None,
        };
        let diagnostics = diagnosis
            .as_mut()
            .map(|diagnosis| std::mem::take(&mut diagnosis.diagnostics))
            .unwrap_or_default();
        self.send_diagnostics(document.uri.clone(), diagnostics, Some(document.version))?;
        Ok(diagnosis)
    }

    fn send_diagnostics(&self, uri: Uri, diagnostics: Vec<Diagnostic>, version: Option<i32>) -> Result<()> {
        let params = PublishDiagnosticsParams {
            uri,
            diagnostics,
            version,
        };
        let notification = Notification::new("textDocument/publishDiagnostics".to_string(), params);
        self.connection.sender.send(notification.into())?;
        Ok(())
    }

    fn show_load_errors(&self) -> Result<()> {
        self.projects
            .iter()
            .try_for_each(|project| self.show_load_error(project))
    }

    fn show_load_error(&self, project: &Project) -> Result<()> {
        if let Err(error) = &project.state {
            let params = ShowMessageParams {
                typ: MessageType::ERROR,
                message: format!("yogolint: {error}"),
            };
            let notification = Notification::new("window/showMessage".to_string(), params);
            self.connection.sender.send(notification.into())?;
        }
        Ok(())
    }

    /// 設定・ドメイン辞書・ベースラインの変更を知らせてもらう。前に頼んだ監視があれば、取り消して頼み直す
    fn register_watchers(&mut self) -> Result<()> {
        let Some(watcher) = &mut self.watcher else {
            return Ok(());
        };
        let supports_relative_patterns = watcher.supports_relative_patterns;
        let registration_id = |number: usize| format!("yogolint/watch/{number}");
        let previous_id = (watcher.registration > 0).then(|| registration_id(watcher.registration));
        watcher.registration += 1;
        let id = registration_id(watcher.registration);
        let files = [CONFIG_FILE, DOMAIN_DICTIONARY_FILE, BASELINE_FILE, OLD_BASELINE_FILE];
        let mut watchers: Vec<_> = files
            .iter()
            .map(|file| json!({ "globPattern": format!("**/{file}") }))
            .collect();
        // 上の glob はワークスペースのフォルダの中だけに効く。親で見つけた根は、場所を示して頼む
        if supports_relative_patterns {
            for project in &self.projects {
                let root = find_root(&project.root);
                if project.config_path.is_some() || root == project.root {
                    continue;
                }
                if let Ok(base) = url::Url::from_directory_path(&root) {
                    watchers.extend(
                        files
                            .iter()
                            .map(|file| json!({ "globPattern": { "baseUri": base.as_str(), "pattern": file } })),
                    );
                }
            }
        }
        let request = Request::new(
            RequestId::from(id.clone()),
            "client/registerCapability".to_string(),
            json!({
                "registrations": [{
                    "id": id,
                    "method": "workspace/didChangeWatchedFiles",
                    "registerOptions": { "watchers": watchers },
                }]
            }),
        );
        self.connection.sender.send(request.into())?;
        // 新しい監視を頼んでから前の監視を取り消し、変更を見逃さないようにする
        if let Some(previous) = previous_id {
            let request = Request::new(
                RequestId::from(format!("{previous}/unregister")),
                "client/unregisterCapability".to_string(),
                // `unregisterations` は LSP の仕様どおりの綴り
                json!({ "unregisterations": [{ "id": previous, "method": "workspace/didChangeWatchedFiles" }] }),
            );
            self.connection.sender.send(request.into())?;
        }
        Ok(())
    }

    fn reply_unsupported(&self, request: Request) -> Result<()> {
        let response = Response::new_err(
            request.id,
            ErrorCode::MethodNotFound as i32,
            format!("未対応の要求: {}", request.method),
        );
        self.connection.sender.send(response.into())?;
        Ok(())
    }
}

/// 文書を検査する。対象外のファイル(言語・include・exclude・生成物のディレクトリ)なら None
fn diagnose(loaded: &mut Loaded, path: &Path, text: &str) -> Option<Diagnosis> {
    if loaded.filter.is_generated(path) {
        return None;
    }
    let language = loaded.filter.language(path, false)?;
    let extraction = match loaded.linter.extract(language, text) {
        Ok(extraction) => extraction,
        Err(error) => {
            eprintln!("yogolint: {} を解析できない: {error}", path.display());
            return None;
        }
    };
    loaded.linter.add_type_names(&extraction);
    Some(diagnose_extraction(loaded, path, language, text, &extraction))
}

fn diagnose_extraction(
    loaded: &Loaded,
    path: &Path,
    language: Language,
    text: &str,
    extraction: &Extraction,
) -> Diagnosis {
    let findings = loaded
        .linter
        .check_extraction(language, text, extraction)
        .into_iter()
        .map(|finding| FileFinding {
            path: path.to_path_buf(),
            finding,
        })
        .collect();
    let findings = reported(findings);
    let (new_findings, recorded) = match &loaded.baseline {
        Some(baseline) => baseline.split(&loaded.root, findings),
        None => (findings, Vec::new()),
    };
    let lines = LineIndex::new(text);
    let diagnostics = new_findings
        .iter()
        .map(|file_finding| diagnostic(&lines, &file_finding.finding, false))
        .chain(
            recorded
                .iter()
                .map(|file_finding| diagnostic(&lines, &file_finding.finding, true)),
        )
        .collect();
    Diagnosis {
        diagnostics,
        new_findings,
        recorded: recorded.len(),
    }
}

/// クライアントのコマンド `yogolint.addTerm` の引数。ドメイン辞書に加える項目
fn new_term(dictionary: &str, word: &str, pos: &str) -> Value {
    json!({
        "dictionary": dictionary,
        // 辞書が無いか空なら、初めに書く
        "header": DOMAIN_DICTIONARY_HEADER,
        "entry": format!("[[terms]]\nword = \"{word}\"\npos = \"{pos}\"\ndescription = \"\"\n"),
    })
}

/// 報告が未知語なら、その語。`diagnostic` が `data` に入れた物を読む
fn unknown_word(diagnostic: &Diagnostic) -> Option<&str> {
    let is_unknown = diagnostic.code == Some(NumberOrString::String(Rule::UnknownWord.as_str().to_string()));
    let word = diagnostic.data.as_ref()?.get("word")?.as_str()?;
    // 辞書の TOML にそのまま書くので、語に使わない文字があれば受け付けない
    (is_unknown && word.chars().all(char::is_alphanumeric)).then_some(word)
}

fn diagnostic(lines: &LineIndex, finding: &Finding, recorded: bool) -> Diagnostic {
    let severity = match finding.severity {
        _ if recorded => DiagnosticSeverity::INFORMATION,
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
        Severity::Info | Severity::None => DiagnosticSeverity::INFORMATION,
    };
    let mut text = message(finding);
    if recorded {
        text.push_str("(ベースラインに記録済み)");
    }
    Diagnostic {
        range: lines.range(finding),
        severity: Some(severity),
        code: Some(NumberOrString::String(finding.rule.as_str().to_string())),
        code_description: RULES_URL.parse().ok().map(|url| CodeDescription { href: url }),
        source: Some("yogolint".to_string()),
        message: text,
        data: (finding.rule == Rule::UnknownWord).then(|| json!({ "word": finding.word })),
        ..Diagnostic::default()
    }
}

/// バイト位置を LSP の位置(行と、行の中の UTF-16 の単位の位置)にする
struct LineIndex<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(text: &'a str) -> LineIndex<'a> {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(index, _)| index + 1))
            .collect();
        LineIndex { text, starts }
    }

    /// 報告の語の範囲
    fn range(&self, finding: &Finding) -> Range {
        Range {
            start: self.position(finding.location.start_byte),
            end: self.position(finding.location.end_byte),
        }
    }

    fn position(&self, byte: usize) -> Position {
        let line = self.starts.partition_point(|&start| start <= byte).saturating_sub(1);
        let character = self.text[self.starts[line]..byte].encode_utf16().count();
        Position {
            line: line as u32,
            character: character as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units() {
        let text = "fn a() {}\n/* 😀 */ struct OrderMgr;\r\nlet x;";
        let lines = LineIndex::new(text);
        assert_eq!(lines.position(0), Position { line: 0, character: 0 });
        let word_start = text.find("Mgr").unwrap();
        // 😀 は UTF-16 で 2 単位
        assert_eq!(lines.position(word_start), Position { line: 1, character: 21 });
        let x = text.find("x;").unwrap();
        assert_eq!(lines.position(x), Position { line: 2, character: 4 });
    }
}
