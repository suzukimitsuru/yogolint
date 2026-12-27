//! tree-sitter で定義名を抽出する。文法同梱の tags.scm と、自前の names.scm を使う。

use std::collections::HashMap;

use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator};

use crate::Kind;

/// 対応する言語。TypeScript は文法が2つ(`.tsx` は JSX を含む)なので2つに分けるが、設定の名前は同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    TypeScript,
    Tsx,
    Python,
    Java,
}

impl Language {
    pub const ALL: [Language; 5] = [
        Language::Rust,
        Language::TypeScript,
        Language::Tsx,
        Language::Python,
        Language::Java,
    ];

    /// 設定 `languages` に書く名前
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "rust",
            Language::TypeScript | Language::Tsx => "typescript",
            Language::Python => "python",
            Language::Java => "java",
        }
    }

    pub fn from_name(name: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|language| language.name() == name)
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &["rs"],
            Language::TypeScript => &["ts", "mts", "cts"],
            Language::Tsx => &["tsx"],
            Language::Python => &["py"],
            Language::Java => &["java"],
        }
    }

    pub fn from_extension(extension: &str) -> Option<Language> {
        Language::ALL
            .into_iter()
            .find(|language| language.extensions().contains(&extension))
    }

    /// 行コメントの書き出し(抑止コメントの検出に使う)
    pub fn line_comment(self) -> &'static str {
        match self {
            Language::Rust | Language::TypeScript | Language::Tsx | Language::Java => "//",
            Language::Python => "#",
        }
    }

    /// 名前が外部で決まる定義か(定義でなく参照に当たるので検査しない)。
    /// Rust では trait 実装(`impl Trait for X`)の中のメソッド・関連型・関連定数。
    /// TypeScript は `is_external_typescript_name`、Python は `is_external_python_name`、
    /// Java は `is_external_java_name` を参照。
    fn is_external_name(self, name: Node, source: &str) -> bool {
        match self {
            Language::Java => is_external_java_name(name, source),
            Language::TypeScript | Language::Tsx => is_external_typescript_name(name, source),
            Language::Python => is_external_python_name(name, source),
            Language::Rust => {
                let Some(list) = name.parent().and_then(|parent| parent.parent()) else {
                    return false;
                };
                list.kind() == "declaration_list"
                    && list.parent().is_some_and(|parent| {
                        parent.kind() == "impl_item" && parent.child_by_field_name("trait").is_some()
                    })
            }
        }
    }

    /// テスト関数か。Rust では `#[test]`・`#[tokio::test]` などの属性が付いた関数。
    /// TypeScript のテストは `it("...", () => {})` のように名前を文字列で書くので、テスト関数は無い。
    /// Python では pytest・unittest が集める `test` で始まる関数・メソッド(`test_parse`・`testParse`)。
    /// Web フレームワークの route に登録する関数(`@app.route("/")`・`@router.get("/")`)も同じに扱う。
    /// 名前はエンドポイントの名前(Flask の `url_for("index")`)で、`index` とも `create` とも書くため
    /// Java では JUnit の `@Test`・`@ParameterizedTest` などを付けたメソッドと、JUnit 3 の `test` で始まるメソッド。
    fn is_test_function(self, name: Node, source: &str) -> bool {
        match self {
            Language::TypeScript | Language::Tsx => false,
            Language::Java => {
                let Some(method) = name.parent().filter(|parent| parent.kind() == "method_declaration") else {
                    return false;
                };
                let text = &source[name.byte_range()];
                let junit3 = text
                    .strip_prefix("test")
                    .is_some_and(|rest| rest.starts_with(|letter: char| letter.is_ascii_uppercase()));
                junit3
                    || java_annotations(method, source).any(|annotation| {
                        matches!(
                            annotation,
                            "Test" | "ParameterizedTest" | "RepeatedTest" | "TestFactory" | "TestTemplate"
                        )
                    })
            }
            Language::Python => {
                let text = &source[name.byte_range()];
                let Some(function) = name.parent().filter(|parent| parent.kind() == "function_definition") else {
                    return false;
                };
                let test = text.strip_prefix("test").is_some_and(|rest| {
                    rest.is_empty()
                        || rest.starts_with('_')
                        || rest.starts_with(|letter: char| letter.is_ascii_uppercase())
                });
                test || python_decorators(function, source).any(is_route_decorator)
            }
            Language::Rust => {
                let Some(function) = name.parent().filter(|candidate| candidate.kind() == "function_item") else {
                    return false;
                };
                let mut sibling = function.prev_named_sibling();
                while let Some(node) = sibling {
                    match node.kind() {
                        "attribute_item" if is_test_attribute(&source[node.byte_range()]) => return true,
                        "attribute_item" | "line_comment" | "block_comment" => {}
                        _ => break,
                    }
                    sibling = node.prev_named_sibling();
                }
                false
            }
        }
    }

    /// 捕捉名で決めた種別を、言語の慣習で直す。TypeScript で大文字で始まる関数は、
    /// React などのコンポーネントかコンストラクタ関数で、名前は名詞句なので型として検査する
    fn adjust_kind(self, kind: Kind, name: &str) -> Kind {
        match self {
            Language::TypeScript | Language::Tsx
                if kind == Kind::Function
                    && name
                        .trim_start_matches(['_', '$', '#'])
                        .starts_with(|letter: char| letter.is_ascii_uppercase()) =>
            {
                Kind::Type
            }
            _ => kind,
        }
    }

    /// 名前の有効範囲(その節点の開始位置)。宣言の無い言語(Python)で、代入し直した名前を1度だけ検査するのに使う。
    /// 宣言のある言語は None。Python では、名前を囲む関数・lambda・クラス・モジュール。
    /// インスタンス属性(`self.total = 0`)はクラス。関数名・クラス名は、それを囲む側の有効範囲に属する
    fn definition_scope(self, name: Node) -> Option<usize> {
        if self != Language::Python {
            return None;
        }
        let parent = name.parent()?;
        let instance_attribute = parent.kind() == "attribute";
        let is_definition_name = matches!(parent.kind(), "function_definition" | "class_definition")
            && parent.child_by_field_name("name") == Some(name);
        let mut node = if is_definition_name {
            parent.parent()
        } else {
            Some(parent)
        };
        while let Some(current) = node {
            let scope = if instance_attribute {
                current.kind() == "class_definition"
            } else {
                matches!(
                    current.kind(),
                    "function_definition" | "lambda" | "class_definition" | "module"
                )
            };
            if scope {
                return Some(current.start_byte());
            }
            node = current.parent();
        }
        // クラスの外の self.x は、ファイル全体を有効範囲とする
        Some(0)
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Language::Python => tree_sitter_python::LANGUAGE.into(),
            Language::Java => tree_sitter_java::LANGUAGE.into(),
        }
    }

    fn query_source(self) -> String {
        match self {
            Language::Rust => {
                format!(
                    "{}\n{}",
                    tree_sitter_rust::TAGS_QUERY,
                    include_str!("../queries/rust/names.scm")
                )
            }
            Language::TypeScript | Language::Tsx => {
                format!(
                    "{}\n{}",
                    tree_sitter_typescript::TAGS_QUERY,
                    include_str!("../queries/typescript/names.scm")
                )
            }
            // 同梱の tags.scm はモジュール直下の代入を全て定数として捕捉するので使わない
            Language::Python => include_str!("../queries/python/names.scm").to_string(),
            // 同梱の tags.scm はクラス・インタフェース・メソッドしか持たないので使わない
            Language::Java => include_str!("../queries/java/names.scm").to_string(),
        }
    }
}

/// 言語ごとの命名の慣習。品詞の規則の既定値に使う(設定 `[rules]` の `allow` で上書きできる)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamingConvention {
    /// 関数名の先頭語に置ける品詞(規則 function-first-word-part-of-speech)
    pub function_head_pos: &'static [&'static str],
    /// 関数名の先頭語なら、避ける同義語でも許し、品詞も問わない語
    pub function_head_words: &'static [&'static str],
    /// 標準ライブラリの用語と、その品詞。標準辞書で避ける同義語に当たっても許す
    pub standard_terms: &'static [(&'static str, &'static [&'static str])],
    /// 型名の末尾語に置ける品詞(規則 type-last-word-part-of-speech)
    pub type_ending_pos: &'static [&'static str],
    /// 値の名前の末尾語に置ける品詞(規則 value-last-word-part-of-speech)
    pub value_ending_pos: &'static [&'static str],
    /// 定数名の末尾語に置ける品詞(規則 constant-last-word-part-of-speech)
    pub constant_ending_pos: &'static [&'static str],
}

impl Language {
    /// 命名の慣習
    pub fn naming(self) -> NamingConvention {
        match self {
            // getter は get_ を付けずにフィールド名を使い(Rust API Guidelines の C-GETTER)、フィールド名は
            // どの品詞でも始まりうる(in_bounds、only_matching)。コンストラクタは new や empty、コンビネータは
            // and_then や or のように書く。そのため関数名の先頭語の品詞は問わない(名詞＋動詞の語順の規則は残す)。
            // 値の名前は前置詞で終わってもよい(started_at、引数の from / to)。
            // 標準ライブラリの用語は、標準辞書の同義語と意味が違うので許す
            // (Drop は remove でなくデストラクタ、Clone は Copy と別、Ordering::Acquire / Release、
            // 原子操作の load / store、io::Seek、fmt::Display)
            Language::Rust => NamingConvention {
                function_head_pos: &crate::config::PARTS_OF_SPEECH,
                function_head_words: &["new"],
                standard_terms: &[
                    ("drop", &["verb"]),
                    ("clone", &["verb"]),
                    ("acquire", &["verb"]),
                    ("release", &["verb", "noun"]),
                    ("store", &["verb", "noun"]),
                    ("seek", &["verb"]),
                    ("display", &["verb", "noun"]),
                ],
                type_ending_pos: &["noun"],
                value_ending_pos: &["noun", "preposition"],
                constant_ending_pos: &["noun"],
            },
            // getter は `get` を付けたアクセサで書けるので(フィールドとして検査する)、関数名は動詞か
            // 述語接頭辞で始める。ミドルウェアが次を呼ぶ関数の引数は `next` と書く(Express・Koa・Hono)
            Language::TypeScript | Language::Tsx => NamingConvention {
                function_head_pos: &["verb", "prefix"],
                function_head_words: &[],
                standard_terms: &[("next", &["noun"])],
                type_ending_pos: &["noun"],
                value_ending_pos: &["noun", "preposition"],
                constant_ending_pos: &["noun"],
            },
            // getter は `@property` で書け(フィールドとして検査する)、関数名は動詞か述語接頭辞で始める
            // (PEP 8 は関数名の品詞を決めていない)。デコレーターの中で包む関数は `decorator`・`wrapper`、
            // スクリプトの入口は `main` と書く(`if __name__ == "__main__": main()`)
            Language::Python => NamingConvention {
                function_head_pos: &["verb", "prefix"],
                function_head_words: &["decorator", "wrapper", "main"],
                standard_terms: &[],
                type_ending_pos: &["noun"],
                value_ending_pos: &["noun", "preposition"],
                constant_ending_pos: &["noun"],
            },
            // 属性を返すメソッドは名詞句で書く(Effective Java の項目 68、JDK の `size()`・`hashCode()`、
            // record が作る `name()`)。静的ファクトリは前置詞で書く(`List.of`)ので、関数名の先頭語は検査しない。
            // JDK の用語: `Iterator.next()`、`AtomicInteger.incrementAndGet()`。
            // インタフェースと注釈は形容詞で書く(`Comparable`・`Runnable`・`@Nullable`)
            Language::Java => NamingConvention {
                function_head_pos: &crate::config::PARTS_OF_SPEECH,
                function_head_words: &[],
                standard_terms: &[
                    ("next", &["noun"]),
                    ("increment", &["verb", "noun"]),
                    ("decrement", &["verb", "noun"]),
                ],
                type_ending_pos: &["noun", "adjective"],
                value_ending_pos: &["noun", "preposition"],
                constant_ending_pos: &["noun"],
            },
        }
    }
}

/// 抽出した定義名1件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub kind: Kind,
    pub start_byte: usize,
    pub end_byte: usize,
    /// 0 始まりの行
    pub row: usize,
    /// 行内のバイト位置
    pub column_byte: usize,
    /// テスト関数(`#[test]` など)か。テスト名は文で書くので、品詞位置の検査から外す
    pub is_test: bool,
    /// Java の注釈の型(`@interface`)か。注釈は宣言に付ける指示や条件で、動詞や前置詞で書く
    /// (JDK の `@Override`・`@SuppressWarnings`、Gson の `@Since`)ので、品詞位置の検査から外す
    pub is_annotation: bool,
    /// 1文字の名前のクロージャの引数・ローカル変数で、宣言した行から最後に使う行までの行数。
    /// 他の名前は None
    pub local_lines: Option<usize>,
}

/// 構文エラーで読めなかった行の範囲(0 始まり。最後の行を含む)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadLines {
    pub first_row: usize,
    pub last_row: usize,
    /// 最初の行の中の位置(バイト)
    pub column_byte: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Extraction {
    pub definitions: Vec<Definition>,
    /// 構文エラー内にあって検査しなかった定義の数
    pub skipped_in_error: usize,
    /// 構文エラーのため、定義を1つも読めなかった行(マージの衝突の印が残った所など)の最初の範囲
    pub unread_lines: Option<UnreadLines>,
    /// 最初の構文エラーの位置 (row, column_byte)
    pub first_error: Option<(usize, usize)>,
}

/// 言語ごとの構文解析器とクエリ。
pub struct Extractor {
    language: Language,
    parser: Parser,
    query: Query,
    name_capture: u32,
    /// 捕捉番号 → 種別
    kinds: Vec<Option<Kind>>,
}

impl Extractor {
    pub fn new(language: Language) -> Result<Extractor, String> {
        let grammar = language.grammar();
        let mut parser = Parser::new();
        parser.set_language(&grammar).map_err(|error| error.to_string())?;
        let query = Query::new(&grammar, &language.query_source()).map_err(|error| error.to_string())?;
        let name_capture = query
            .capture_index_for_name("name")
            .ok_or("query has no @name capture")?;
        let kinds = query
            .capture_names()
            .iter()
            .map(|name| Kind::from_capture_name(name))
            .collect();
        Ok(Extractor {
            language,
            parser,
            query,
            name_capture,
            kinds,
        })
    }

    /// 1ファイルを1回だけ構文解析し、全種別の定義名を取る。同じ位置の重複捕捉は1件にまとめる。
    pub fn extract(&mut self, source: &str) -> Extraction {
        let Some(tree) = self.parser.parse(source, None) else {
            return Extraction::default();
        };
        let root = tree.root_node();
        let mut extraction = Extraction {
            first_error: root.has_error().then(|| first_error(root)).flatten(),
            ..Default::default()
        };
        // 名前ノードの開始位置 → (パターン番号, 定義, 名前の有効範囲)
        let mut found: HashMap<usize, (usize, Definition, Option<usize>)> = HashMap::new();
        let mut skipped: HashMap<usize, ()> = HashMap::new();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&self.query, root, source.as_bytes());
        while let Some(found_match) = matches.next() {
            let mut name_node = None;
            let mut kind = None;
            for capture in found_match.captures() {
                if capture.index == self.name_capture {
                    name_node = Some(capture.node);
                } else if let Some(Some(capture_kind)) = self.kinds.get(capture.index as usize) {
                    kind = Some(*capture_kind);
                }
            }
            let (Some(node), Some(kind)) = (name_node, kind) else {
                continue;
            };
            if inside_error(node) {
                skipped.insert(node.start_byte(), ());
                continue;
            }
            if self.language.is_external_name(node, source) {
                continue;
            }
            let name = &source[node.byte_range()];
            let kind = self.language.adjust_kind(kind, name);
            let definition = Definition {
                name: name.to_string(),
                kind,
                start_byte: node.start_byte(),
                end_byte: node.end_byte(),
                row: node.start_position().row,
                column_byte: node.start_position().column,
                is_test: kind == Kind::Function && self.language.is_test_function(node, source),
                is_annotation: node
                    .parent()
                    .is_some_and(|parent| parent.kind() == "annotation_type_declaration"),
                local_lines: (name.trim_matches('_').len() == 1 && matches!(kind, Kind::Value | Kind::Constant))
                    .then(|| local_scope(node))
                    .flatten()
                    .map(|scope| last_used_row(node, scope, source) - node.start_position().row + 1),
            };
            let pattern = found_match.pattern_index;
            let scope = self.language.definition_scope(node);
            match found.get(&definition.start_byte) {
                Some((existing, _, _)) if *existing <= pattern => {}
                _ => {
                    found.insert(definition.start_byte, (pattern, definition, scope));
                }
            }
        }
        let mut found: Vec<(Definition, Option<usize>)> = found
            .into_values()
            .map(|(_, definition, scope)| (definition, scope))
            .collect();
        found.sort_by_key(|(definition, _)| definition.start_byte);
        // 宣言の無い言語(Python)では、同じ有効範囲で同じ名前に代入し直すたびに捕捉するので、最初の1件だけを残す
        let mut seen = std::collections::HashSet::new();
        let definitions: Vec<Definition> = found
            .into_iter()
            .filter(|(definition, scope)| scope.is_none_or(|scope| seen.insert((scope, definition.name.clone()))))
            .map(|(definition, _)| definition)
            .collect();
        extraction.definitions = definitions;
        extraction.skipped_in_error = skipped.len();
        if root.has_error() && skipped.is_empty() {
            extraction.unread_lines = find_unread_conflict(source, &extraction.definitions)
                .or_else(|| find_unread_lines(root, extraction.definitions.is_empty()));
        }
        extraction
    }
}

/// TypeScript で名前が外部で決まる定義か。
/// - コンストラクタ(`constructor`)と、`override` を付けたメンバー(基底クラスが名前を決める)
/// - オブジェクトリテラルのメソッド(`{ activate() {} }`)。受け取る側が名前を決める
/// - `declare` の中(外部のライブラリや大域の宣言を書き写したもの)
/// - 多重定義のシグネチャ(`function f(a: string): void;`)とその引数。名前は実装の側で検査する
fn is_external_typescript_name(name: Node, source: &str) -> bool {
    let Some(definition) = name.parent() else {
        return false;
    };
    if definition.kind() == "method_definition" {
        if &source[name.byte_range()] == "constructor" {
            return true;
        }
        if definition.parent().is_some_and(|parent| parent.kind() == "object") {
            return true;
        }
    }
    if matches!(definition.kind(), "method_definition" | "public_field_definition") {
        let mut cursor = definition.walk();
        if definition
            .children(&mut cursor)
            .any(|child| child.kind() == "override_modifier")
        {
            return true;
        }
    }
    let mut ancestor = Some(definition);
    while let Some(node) = ancestor {
        if node.kind() == "ambient_declaration" || is_overload_signature(node, source) {
            return true;
        }
        ancestor = node.parent();
    }
    false
}

/// 後ろに同じ名前の関数・メソッドが続くシグネチャか(多重定義の宣言)
fn is_overload_signature(node: Node, source: &str) -> bool {
    if !matches!(node.kind(), "function_signature" | "method_signature") {
        return false;
    }
    let name_of = |node: Node| {
        node.child_by_field_name("name")
            .map(|name| source[name.byte_range()].to_string())
    };
    // `export function f(): void;` は export_statement に包まれる
    let declaration = match node.parent() {
        Some(parent) if parent.kind() == "export_statement" => parent,
        _ => node,
    };
    let mut sibling = declaration.next_named_sibling();
    while let Some(following) = sibling {
        if following.kind() != "comment" {
            let following = match following.kind() {
                "export_statement" => following.child_by_field_name("declaration").unwrap_or(following),
                _ => following,
            };
            return matches!(
                following.kind(),
                "function_declaration" | "function_signature" | "method_definition" | "method_signature"
            ) && name_of(following).is_some()
                && name_of(following) == name_of(node);
        }
        sibling = following.next_named_sibling();
    }
    false
}

/// Python で名前が外部で決まる定義か。
/// - 前後に `__` の付いた名前(`__init__`・`__eq__`・`__all__`)。言語が決める
/// - メソッドの第1引数の慣習の名前 `self`・`cls`
/// - pytest の組み込みのフィクスチャを受け取る引数(`monkeypatch`・`tmp_path`・`capsys`)。名前は pytest が決める
/// - `@override` を付けたメソッドの名前(基底クラスが名前を決める)
/// - `@overload` を付けた多重定義のシグネチャとその引数。名前は実装の側で検査する
/// - 前後に `_` を1つずつ付けた名前、unittest・pytest の準備と後片付けの関数(`setUp`)、
///   pytest のフック(`pytest_configure`)、ファイルのように振る舞うクラスのメソッド(`fileno`・`isatty`)、
///   演算子のメソッドの相手 `other`
/// - 属性を同じ名前で取り出しただけの変数(`append = result.append`)。名前は属性の側で決まる
fn is_external_python_name(name: Node, source: &str) -> bool {
    let text = &source[name.byte_range()];
    if text.len() > 4 && text.starts_with("__") && text.ends_with("__") {
        return true;
    }
    // 前後に `_` を1つずつ付けた名前(IPython の `_repr_html_`、enum の `_missing_`)。ライブラリが決める
    if text.len() > 2 && text.starts_with('_') && text.ends_with('_') && !text.starts_with("__") {
        return true;
    }
    let Some(parent) = name.parent() else {
        return false;
    };
    // 代入の左辺(`append = ...`、`self.write = ...`)
    let target = if parent.kind() == "attribute" { parent } else { name };
    if let Some(assignment) = target.parent().filter(|node| node.kind() == "assignment")
        && assignment.child_by_field_name("left") == Some(target)
    {
        let attribute = assignment
            .child_by_field_name("right")
            .filter(|right| right.kind() == "attribute")
            .and_then(|right| right.child_by_field_name("attribute"));
        if attribute.is_some_and(|attribute| &source[attribute.byte_range()] == text) {
            return true;
        }
    }
    let parameter = matches!(
        parent.kind(),
        "parameters" | "typed_parameter" | "default_parameter" | "typed_default_parameter"
    );
    if parameter && (matches!(text, "self" | "cls") || BUILTIN_FIXTURES.contains(&text)) {
        return true;
    }
    // 名前を持つ関数(関数名そのもの、または引数の名前)
    let mut node = Some(parent);
    let function = loop {
        match node {
            Some(current) if current.kind() == "function_definition" => break current,
            Some(current) if matches!(current.kind(), "class_definition" | "lambda" | "block" | "module") => {
                return false;
            }
            Some(current) => node = current.parent(),
            None => return false,
        }
    };
    let has_decorator = |wanted: &str| {
        python_decorators(function, source).any(|decorator| decorator.rsplit('.').next() == Some(wanted))
    };
    let is_function_name = function.child_by_field_name("name") == Some(name);
    let in_class = function
        .parent()
        .and_then(|parent| {
            if parent.kind() == "decorated_definition" {
                parent.parent()
            } else {
                Some(parent)
            }
        })
        .and_then(|block| block.parent())
        .is_some_and(|parent| parent.kind() == "class_definition");
    if is_function_name {
        return has_decorator("override")
            || has_decorator("overload")
            || PYTHON_HOOK_FUNCTIONS.contains(&text)
            || text.starts_with("pytest_")
            || (in_class && PYTHON_PROTOCOL_METHODS.contains(&text));
    }
    // 演算子のメソッドの相手(`def __eq__(self, other)`)と、ファイルの作法のメソッドの引数(`seek(offset, whence)`)
    let function_name = function
        .child_by_field_name("name")
        .map(|name| &source[name.byte_range()]);
    let special_method =
        function_name.is_some_and(|name| name.len() > 4 && name.starts_with("__") && name.ends_with("__"));
    let protocol = in_class && function_name.is_some_and(|name| PYTHON_PROTOCOL_METHODS.contains(&name));
    has_decorator("overload") || (parameter && ((text == "other" && special_method) || protocol))
}

/// 関数に付いたデコレーター。`@` と呼び出しの引数と注釈を除いた名前(`app.route`・`functools.cache`)
fn python_decorators<'a>(function: Node<'a>, source: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    let definition = function
        .parent()
        .filter(|parent| parent.kind() == "decorated_definition");
    let mut decorators = Vec::new();
    if let Some(definition) = definition {
        let mut cursor = definition.walk();
        for child in definition.children(&mut cursor) {
            if child.kind() == "decorator" {
                decorators.push(child);
            }
        }
    }
    decorators.into_iter().map(move |decorator| {
        let text = source[decorator.byte_range()].trim_start_matches('@').trim_start();
        let end = text
            .find(|letter: char| !(letter.is_alphanumeric() || letter == '_' || letter == '.'))
            .unwrap_or(text.len());
        &text[..end]
    })
}

/// Web フレームワークの route に登録するデコレーター(Flask・FastAPI・Quart・Sanic の `@app.route`・`@router.get`)
fn is_route_decorator(decorator: &str) -> bool {
    decorator.split_once('.').is_some_and(|_| {
        let last_name = decorator.rsplit('.').next().unwrap_or(decorator);
        matches!(
            last_name,
            "route" | "get" | "post" | "put" | "patch" | "delete" | "head" | "options" | "websocket"
        )
    })
}

/// unittest・pytest が名前で呼ぶ準備と後片付けの関数。ほかに `pytest_` で始まる pytest のフック(`pytest_configure`)
const PYTHON_HOOK_FUNCTIONS: &[&str] = &[
    "setUp",
    "tearDown",
    "setUpClass",
    "tearDownClass",
    "setUpModule",
    "tearDownModule",
    "asyncSetUp",
    "asyncTearDown",
    "setup_method",
    "teardown_method",
    "setup_class",
    "teardown_class",
    "setup_module",
    "teardown_module",
    "setup_function",
    "teardown_function",
];

/// ファイルのように振る舞うクラスが持つメソッド(io.IOBase の名前)。呼ぶ側が名前を決める
const PYTHON_PROTOCOL_METHODS: &[&str] = &[
    "close",
    "closed",
    "detach",
    "fileno",
    "flush",
    "isatty",
    "read",
    "read1",
    "readable",
    "readall",
    "readinto",
    "readinto1",
    "readline",
    "readlines",
    "seek",
    "seekable",
    "tell",
    "truncate",
    "writable",
    "write",
    "writelines",
];

/// Java で名前が外部で決まる定義か。
/// - `@Override` を付けたメソッド(基底クラス・インタフェースが名前を決める)
/// - 無名クラスのメソッド(`new Runnable() { public void run() {} }`)。実装するインタフェースが名前を決める
/// - 入口の `public static void main(String[] args)`。JVM が名前を決める
/// - 使わない例外の `ignored`・`ignore`・`expected`(`catch (IOException ignored)`)と、使わない変数・引数の
///   `ignored`・`ignore`・`unused`(`JsonToken unused = reader.peek();`)。IntelliJ・Error Prone が未使用の警告を外す名前
fn is_external_java_name(name: Node, source: &str) -> bool {
    let text = &source[name.byte_range()];
    match name.parent().map(|parent| parent.kind()) {
        Some("catch_formal_parameter") => return matches!(text, "ignored" | "ignore" | "expected"),
        Some("variable_declarator" | "formal_parameter" | "resource" | "enhanced_for_statement") => {
            return matches!(text, "ignored" | "ignore" | "unused");
        }
        _ => {}
    }
    let Some(method) = name.parent().filter(|parent| parent.kind() == "method_declaration") else {
        return false;
    };
    if method.child_by_field_name("name") != Some(name) {
        return false;
    }
    if java_annotations(method, source).any(|annotation| annotation == "Override") {
        return true;
    }
    let is_in_anonymous_class = method
        .parent()
        .filter(|body| body.kind() == "class_body")
        .and_then(|body| body.parent())
        .is_some_and(|parent| parent.kind() == "object_creation_expression");
    let entry = &source[name.byte_range()] == "main"
        && java_modifiers(method).is_some_and(|modifiers| {
            source[modifiers.byte_range()]
                .split_whitespace()
                .any(|word| word == "static")
        });
    is_in_anonymous_class || entry
}

/// 宣言の修飾子(`public static`・注釈)の節点
fn java_modifiers(declaration: Node) -> Option<Node> {
    let mut cursor = declaration.walk();
    declaration
        .children(&mut cursor)
        .find(|child| child.kind() == "modifiers")
}

/// 宣言に付いた注釈の最後の名前(`@org.junit.Test` → `Test`)
fn java_annotations<'a>(declaration: Node<'a>, source: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    let mut names = Vec::new();
    if let Some(modifiers) = java_modifiers(declaration) {
        let mut cursor = modifiers.walk();
        for child in modifiers.children(&mut cursor) {
            if matches!(child.kind(), "marker_annotation" | "annotation")
                && let Some(name) = child.child_by_field_name("name")
            {
                let text = &source[name.byte_range()];
                names.push(text.rsplit('.').next().unwrap_or(text));
            }
        }
    }
    names.into_iter()
}

/// pytest の組み込みのフィクスチャ。テスト関数・フィクスチャは、この名前の引数で受け取る
const BUILTIN_FIXTURES: &[&str] = &[
    "cache",
    "capfd",
    "capfdbinary",
    "caplog",
    "capsys",
    "capsysbinary",
    "doctest_namespace",
    "monkeypatch",
    "pytestconfig",
    "pytester",
    "record_property",
    "record_testsuite_property",
    "record_xml_attribute",
    "recwarn",
    "request",
    "testdir",
    "tmp_path",
    "tmp_path_factory",
    "tmpdir",
    "tmpdir_factory",
];

/// `#[test]`・`#[tokio::test]`・`#[test_case(..)]` のように、属性の最後の名前が test で始まるか。
/// `#[cfg(test)]` は含めない。
/// クロージャの引数・ローカル変数の有効範囲の節点。外から見える名前(関数の引数・フィールド・大域の名前)は None
fn local_scope(name: Node) -> Option<Node> {
    let mut child = name;
    while let Some(node) = child.parent() {
        let in_body = || {
            node.child_by_field_name("body")
                .is_some_and(|body| body.id() == child.id())
        };
        match node.kind() {
            // Python はブロックごとの有効範囲を持たない
            "block" if node.parent().is_some_and(|parent| is_python_statement(parent.kind())) => {}
            // TypeScript の namespace の中の名前は外から見える
            "statement_block"
                if node
                    .parent()
                    .is_some_and(|parent| matches!(parent.kind(), "internal_module" | "module")) =>
            {
                return None;
            }
            "block"
            | "statement_block"
            | "constructor_body"
            | "for_expression"
            | "for_in_statement"
            | "enhanced_for_statement"
            | "if_expression"
            | "while_expression"
            | "match_arm"
            | "catch_clause"
            | "try_with_resources_statement"
            | "switch_body"
            | "switch_block"
            | "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => return Some(node),
            // Python の for 文は、囲む関数を有効範囲とする
            "for_statement" if node.child_by_field_name("left").is_none() => return Some(node),
            // 名前を付けて定義した関数(`const load = (c) => {}`)の引数は、関数の引数と同じに扱う
            "arrow_function" | "function_expression" | "generator_function" => {
                let is_named = node
                    .parent()
                    .is_some_and(|parent| matches!(parent.kind(), "variable_declarator" | "public_field_definition"));
                return (in_body() || !is_named).then_some(node);
            }
            "closure_expression" | "lambda" | "lambda_expression" => return Some(node),
            // Python のインスタンス属性(`self.total = 0`)
            "attribute" => return None,
            // Python のローカル変数。他の言語は、先に本体のブロックに当たる
            "function_definition" => return in_body().then_some(node),
            // 関数の引数、型の中の名前、フィールド、大域の名前
            "function_item"
            | "function_signature_item"
            | "function_declaration"
            | "generator_function_declaration"
            | "function_signature"
            | "function_type"
            | "constructor_type"
            | "method_definition"
            | "method_signature"
            | "abstract_method_signature"
            | "call_signature"
            | "construct_signature"
            | "method_declaration"
            | "constructor_declaration"
            | "record_declaration"
            | "class_definition"
            | "class_body"
            | "interface_body"
            | "enum_body"
            | "enum_variant_list"
            | "annotation_type_body"
            | "field_declaration_list"
            | "declaration_list"
            | "object_type" => return None,
            _ => {}
        }
        child = node;
    }
    None
}

/// Python の、ブロックを持つ文か(他の言語の `block` と節点の名前が同じなので、親の種類で見分ける)
fn is_python_statement(kind: &str) -> bool {
    matches!(
        kind,
        "function_definition"
            | "class_definition"
            | "if_statement"
            | "elif_clause"
            | "else_clause"
            | "for_statement"
            | "while_statement"
            | "with_statement"
            | "try_statement"
            | "except_clause"
            | "except_group_clause"
            | "finally_clause"
            | "case_clause"
    )
}

/// 有効範囲の中で、同じ名前を最後に使う行。内側で同じ名前を宣言し直した所も使う所に数える
fn last_used_row(name: Node, scope: Node, source: &str) -> usize {
    let text = &source[name.byte_range()];
    let mut last_row = name.start_position().row;
    let mut nodes = vec![scope];
    while let Some(node) = nodes.pop() {
        if node.end_position().row <= last_row {
            continue;
        }
        let is_used = match node.kind() {
            "identifier" | "shorthand_property_identifier" => {
                &source[node.byte_range()] == text && !is_member_name(node)
            }
            // Rust の書式の文字列の中の名前(`println!("{a}")`)
            "string_content" => {
                let content = &source[node.byte_range()];
                [format!("{{{text}}}"), format!("{{{text}:")]
                    .iter()
                    .any(|argument| content.contains(argument))
            }
            _ => false,
        };
        if is_used {
            last_row = node.end_position().row;
        }
        let mut cursor = node.walk();
        nodes.extend(node.children(&mut cursor));
    }
    last_row
}

/// 値の属性の名前(`order.a`)か、呼び出しの引数の名前(`load(a=1)`)か。変数を使う所ではない
fn is_member_name(node: Node) -> bool {
    node.parent().is_some_and(|parent| {
        let field = match parent.kind() {
            "attribute" => "attribute",
            "field_access" => "field",
            "keyword_argument" | "method_invocation" => "name",
            _ => return false,
        };
        parent.child_by_field_name(field) == Some(node)
    })
}

fn is_test_attribute(text: &str) -> bool {
    let attribute_body = text.trim().trim_start_matches("#[").trim_end_matches(']');
    let path = attribute_body.split(['(', '=', ' ']).next().unwrap_or_default();
    let last_name = path.rsplit("::").next().unwrap_or_default();
    last_name == "test" || last_name.starts_with("test_")
}

fn inside_error(node: Node) -> bool {
    let mut current_node = Some(node);
    while let Some(node) = current_node {
        if node.is_error() || node.is_missing() {
            return true;
        }
        current_node = node.parent();
    }
    false
}

/// マージの衝突の印(`<<<<<<< ` から `>>>>>>> `)に挟まれ、定義を1つも読めなかった最初の範囲。
/// 印は演算子としても読めるので、構文木には小さなエラーしか残らないことがある
fn find_unread_conflict(source: &str, definitions: &[Definition]) -> Option<UnreadLines> {
    let mut first_row = None;
    for (row, line) in source.lines().enumerate() {
        if line.starts_with("<<<<<<< ") {
            first_row = Some(row);
        } else if line.starts_with(">>>>>>> ")
            && let Some(first_row) = first_row.take()
            && !definitions
                .iter()
                .any(|definition| (first_row..=row).contains(&definition.row))
        {
            return Some(UnreadLines {
                first_row,
                last_row: row,
                column_byte: 0,
            });
        }
    }
    None
}

/// 構文エラーで読めなかった行の最初の範囲。文の一部だけのエラーは、周りの定義を読めるので数えない。
/// 2行以上にわたるエラーを当てる。定義を1つも読めなかったファイルでは、文全体のエラーなら1行でも当てる
fn find_unread_lines(root: Node, has_no_definitions: bool) -> Option<UnreadLines> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() {
            let (start, end) = (node.start_position(), node.end_position());
            // 行末の改行まで含むエラーは、次の行の先頭で終わる
            let last_row = if end.column == 0 {
                end.row.saturating_sub(1).max(start.row)
            } else {
                end.row
            };
            let is_whole_statement = node == root || node.parent() == Some(root);
            if last_row > start.row || (has_no_definitions && is_whole_statement) {
                return Some(UnreadLines {
                    first_row: start.row,
                    last_row,
                    column_byte: start.column,
                });
            }
            continue;
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).filter(Node::has_error).collect();
        stack.extend(children.into_iter().rev());
    }
    None
}

fn first_error(node: Node) -> Option<(usize, usize)> {
    if node.is_error() || node.is_missing() {
        return Some((node.start_position().row, node.start_position().column));
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|child| child.has_error())
        .find_map(first_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_lines_count_to_the_last_use() {
        let lines = |language: Language, source: &str| {
            Extractor::new(language)
                .unwrap()
                .extract(source)
                .definitions
                .into_iter()
                .filter(|definition| definition.name.len() == 1)
                .map(|definition| (definition.name, definition.local_lines))
                .collect::<Vec<_>>()
        };
        let assert_lines = |language, source, expected: &[(&str, Option<usize>)]| {
            let expected: Vec<_> = expected
                .iter()
                .map(|(name, lines)| (name.to_string(), *lines))
                .collect();
            assert_eq!(lines(language, source), expected, "{source}");
        };
        let rust = Language::Rust;
        assert_lines(
            rust,
            "fn f(a: u8) {\n let b = a;\n g(|c| c + 1);\n for d in b {\n  g(d)\n }\n}",
            &[("f", None), ("a", None), ("b", Some(3)), ("c", Some(1)), ("d", Some(2))],
        );
        // 閉じ括弧の位置は数えない。書式の文字列の中の名前と、マクロの引数は数える
        assert_lines(
            rust,
            "fn load() {\n let a = 1;\n\n println!(\"{a}\");\n let b = 1;\n\n\n assert!(b);\n\n}",
            &[("a", Some(3)), ("b", Some(4))],
        );
        assert_lines(
            rust,
            "struct S { a: u8 }\nenum E { B }\nconst C: u8 = 1;\ntrait Load { fn load(d: u8); }",
            &[
                ("S", None),
                ("a", None),
                ("E", None),
                ("B", None),
                ("C", None),
                ("d", None),
            ],
        );
        assert_lines(rust, "fn load() { if let a = g() { g(a) } }", &[("a", Some(1))]);

        let typescript = Language::TypeScript;
        assert_lines(
            typescript,
            "const a = 1;\nlist.map((b) => b);\nlist.map(c => {\n const d = c;\n return { d };\n});",
            &[("a", None), ("b", Some(1)), ("c", Some(2)), ("d", Some(2))],
        );
        // 名前を付けた関数の引数と、型の中の名前は外から見える
        assert_lines(
            typescript,
            "const load = (a: number) => a;\nfunction save(b: number) { type T = { c: number; d(e: number): void }; }",
            &[
                ("a", None),
                ("b", None),
                ("T", None),
                ("c", None),
                ("d", None),
                ("e", None),
            ],
        );
        assert_lines(
            typescript,
            "namespace Order { export const a = 1; }\ntry { load(); } catch (e) { save(e); }",
            &[("a", None), ("e", Some(1))],
        );

        let python = Language::Python;
        assert_lines(
            python,
            "a = 1\nclass Order:\n    b = 1\n    def load(self, c):\n        if c:\n            d = c\n\n        self.e = d\n        return [f for f in c]\n",
            &[
                ("a", None),
                ("b", None),
                ("c", None),
                ("d", Some(3)),
                ("e", None),
                ("f", Some(1)),
            ],
        );
        // 属性の名前と、呼び出しの引数の名前は使う所に数えない
        assert_lines(
            python,
            "def load():\n    a = 1\n    save(a)\n\n    order.a = save(a=1)\n    g(lambda v: v)\n",
            &[("a", Some(2)), ("v", Some(1))],
        );

        assert_lines(
            Language::Java,
            "class Order {\n int a;\n void load(int b) {\n  int c = b;\n  list.forEach(d -> save(d));\n  for (int e : list) {\n   save(e);\n  }\n  try { save(c); } catch (Error f) { }\n }\n}\nrecord Item(int g) {}",
            &[
                ("a", None),
                ("b", None),
                ("c", Some(6)),
                ("d", Some(1)),
                ("e", Some(2)),
                ("f", Some(1)),
                ("g", None),
            ],
        );
    }

    fn names(source: &str) -> Vec<(String, Kind)> {
        let mut extractor = Extractor::new(Language::Rust).unwrap();
        extractor
            .extract(source)
            .definitions
            .into_iter()
            .map(|definition| (definition.name, definition.kind))
            .collect()
    }

    #[test]
    fn extracts_all_kinds() {
        let source = r#"
const MAX_RETRY_COUNT: u32 = 3;
struct Order { order_id: u64 }
enum Status { Active }
trait Repository { fn find_order(&self, id: u64); }
impl Order {
    fn total_price(&self, rate: f64) -> f64 {
        let mut sum = 0.0;
        for item_count in 0..3 { sum += item_count as f64; }
        let apply = |value: f64| value * rate;
        apply(sum)
    }
}
"#;
        let found = names(source);
        let expected = [
            ("MAX_RETRY_COUNT", Kind::Constant),
            ("Order", Kind::Type),
            ("order_id", Kind::Value),
            ("Status", Kind::Type),
            ("Active", Kind::Constant),
            ("Repository", Kind::Type),
            ("find_order", Kind::Function),
            ("id", Kind::Value),
            ("total_price", Kind::Function),
            ("rate", Kind::Value),
            ("sum", Kind::Value),
            ("item_count", Kind::Value),
            ("apply", Kind::Value),
            ("value", Kind::Value),
        ];
        let expected: Vec<(String, Kind)> = expected.iter().map(|(name, kind)| (name.to_string(), *kind)).collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn skips_names_decided_by_traits() {
        let source = r#"
trait Shape { fn area(&self) -> f64; }
impl Iterator for Circle {
    type Item = u8;
    const LIMIT: u8 = 1;
    fn next(&mut self, step_count: u8) -> Option<u8> { None }
}
impl Circle { fn radius(&self) -> f64 { 0.0 } }
"#;
        let found: Vec<String> = names(source).into_iter().map(|(name, _)| name).collect();
        assert_eq!(found, ["Shape", "area", "step_count", "radius"]);
    }

    #[test]
    fn marks_test_functions() {
        let source = "#[test]\n#[ignore]\nfn parses_empty_input() {}\n#[tokio::test]\nasync fn fetches_value() {}\n#[cfg(test)]\nfn build_fixture() {}\n";
        let mut extractor = Extractor::new(Language::Rust).unwrap();
        let tests: Vec<(String, bool)> = extractor
            .extract(source)
            .definitions
            .into_iter()
            .map(|definition| (definition.name, definition.is_test))
            .collect();
        assert_eq!(
            tests,
            [
                ("parses_empty_input".to_string(), true),
                ("fetches_value".to_string(), true),
                ("build_fixture".to_string(), false)
            ]
        );
    }

    fn typescript_names(language: Language, source: &str) -> Vec<(String, Kind)> {
        let mut extractor = Extractor::new(language).unwrap();
        extractor
            .extract(source)
            .definitions
            .into_iter()
            .map(|definition| (definition.name, definition.kind))
            .collect()
    }

    #[test]
    fn extracts_typescript_definitions() {
        let source = r#"
const MAX_RETRY = 3;
let userName = "a", [firstItem] = pair, { shortProp, longProp: renamedProp } = obj;
export function fetchUser(userId: number, retryCount?: number, ...restArgs: string[]): void {}
const loadOrder = async (orderId: number) => {};
items.map(item => item);
for (const entry of entries) {}
try {} catch (caughtError) {}
class OrderService extends BaseService {
  #secretKey = 1;
  constructor(private readonly orderRepo: Repo) { super(); }
  get totalPrice(): number { return 0; }
  override render(): void {}
  async findOrder(): Promise<void> {}
}
interface Repository { findById(id: number): void; itemCount: number; }
type OrderId = number;
enum Status { Active, Inactive = 2 }
const handlers = { onClick() {} };
"#;
        let expected = [
            ("MAX_RETRY", Kind::Constant),
            ("userName", Kind::Value),
            ("firstItem", Kind::Value),
            ("renamedProp", Kind::Value),
            ("fetchUser", Kind::Function),
            ("userId", Kind::Value),
            ("retryCount", Kind::Value),
            ("restArgs", Kind::Value),
            ("loadOrder", Kind::Function),
            ("orderId", Kind::Value),
            ("item", Kind::Value),
            ("entry", Kind::Value),
            ("caughtError", Kind::Value),
            ("OrderService", Kind::Type),
            ("#secretKey", Kind::Value),
            ("orderRepo", Kind::Value),
            ("totalPrice", Kind::Value),
            ("findOrder", Kind::Function),
            ("Repository", Kind::Type),
            ("findById", Kind::Function),
            ("id", Kind::Value),
            ("itemCount", Kind::Value),
            ("OrderId", Kind::Type),
            ("Status", Kind::Type),
            ("Active", Kind::Constant),
            ("Inactive", Kind::Constant),
            ("handlers", Kind::Value),
        ];
        let expected: Vec<(String, Kind)> = expected.iter().map(|(name, kind)| (name.to_string(), *kind)).collect();
        assert_eq!(typescript_names(Language::TypeScript, source), expected);
    }

    #[test]
    fn skips_typescript_overloads_and_declarations() {
        let source = r#"
export function parse(text: string): number;
export function parse(text: number): number;
export function parse(input: any): number { return 0; }
declare function externalApi(arg: number): void;
declare global { interface Window { appState: number } }
class Reader { read(size: number): void; read(): void; read(size?: number) {} }
"#;
        let found: Vec<String> = typescript_names(Language::TypeScript, source)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(found, ["parse", "input", "Reader", "read", "size"]);
    }

    #[test]
    fn extracts_tsx_components() {
        let source = "export function OrderList({ orders }: Props) {\n  const totalCount = orders.length;\n  return <ul>{orders.map((order) => <li key={order.id}>{order.name}</li>)}</ul>;\n}\n";
        assert_eq!(
            typescript_names(Language::Tsx, source),
            [
                ("OrderList".to_string(), Kind::Type),
                ("totalCount".to_string(), Kind::Value),
                ("order".to_string(), Kind::Value)
            ]
        );
    }

    fn python_definitions(source: &str) -> Vec<(String, Kind, bool)> {
        let mut extractor = Extractor::new(Language::Python).unwrap();
        extractor
            .extract(source)
            .definitions
            .into_iter()
            .map(|definition| (definition.name, definition.kind, definition.is_test))
            .collect()
    }

    fn python_names(source: &str) -> Vec<(String, Kind)> {
        python_definitions(source)
            .into_iter()
            .map(|(name, kind, _)| (name, kind))
            .collect()
    }

    #[test]
    fn extracts_python_definitions() {
        let source = r#"
MAX_RETRY = 3
user_name = "a"
JsonValue = dict[str, object]
type OrderId = int
first_item, (second_item, third_item) = pair
order_count = 1
order_count = 2

def fetch_user(user_id, retry_count=1, *rest_args, timeout: float = 1.0, **options):
    for entry in entries:
        pass
    with open(path) as handle:
        pass
    try:
        pass
    except ValueError as caught_error:
        pass
    totals = [item for item in items]
    if (match_count := len(totals)) > 0:
        pass
    callback = lambda event: event

class OrderService(BaseService):
    status_label: str = "open"

    def __init__(self, order_repo):
        self.order_repo = order_repo
        self.order_repo = None

    @property
    def total_price(self):
        return 0

    @classmethod
    def find_order(cls):
        pass
"#;
        let expected = [
            ("MAX_RETRY", Kind::Constant),
            ("user_name", Kind::Value),
            ("JsonValue", Kind::Type),
            ("OrderId", Kind::Type),
            ("first_item", Kind::Value),
            ("second_item", Kind::Value),
            ("third_item", Kind::Value),
            ("order_count", Kind::Value),
            ("fetch_user", Kind::Function),
            ("user_id", Kind::Value),
            ("retry_count", Kind::Value),
            ("rest_args", Kind::Value),
            ("timeout", Kind::Value),
            ("options", Kind::Value),
            ("entry", Kind::Value),
            ("handle", Kind::Value),
            ("caught_error", Kind::Value),
            ("totals", Kind::Value),
            ("item", Kind::Value),
            ("match_count", Kind::Value),
            ("callback", Kind::Value),
            ("event", Kind::Value),
            ("OrderService", Kind::Type),
            ("status_label", Kind::Value),
            ("order_repo", Kind::Value),
            ("order_repo", Kind::Value),
            ("total_price", Kind::Value),
            ("find_order", Kind::Function),
        ];
        let expected: Vec<(String, Kind)> = expected.iter().map(|(name, kind)| (name.to_string(), *kind)).collect();
        assert_eq!(python_names(source), expected);
    }

    #[test]
    fn skips_python_names_decided_elsewhere() {
        let source = r#"
from typing import overload, override

class Reader(Base):
    __slots__ = ()
    next = __next__

    @overload
    def read(self, size: int) -> bytes: ...
    def read(self, size=-1):
        append = self.chunks.append
        self.write = stream.write

    @override
    def render_page(self, page_number):
        pass

    def __eq__(self, other):
        pass

    def seek(self, offset, whence=0):
        pass

    def fileno(self):
        pass

    def setUp(self):
        pass

    def _repr_html_(self):
        pass

def test_parse(monkeypatch, tmp_path):
    pass

def pytest_configure(config):
    pass

def seek(target_offset):
    pass
"#;
        let found: Vec<String> = python_names(source).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            found,
            [
                "Reader",
                "next",
                "page_number",
                "test_parse",
                "config",
                "seek",
                "target_offset"
            ]
        );
    }

    #[test]
    fn reads_python_framework_functions() {
        let source = r#"
@pytest.fixture
def app():
    pass

@app.route("/")
def index():
    pass

@router.get("/orders")
async def order_list():
    pass

def test_creates_order():
    pass

def testing_helper():
    pass

def decorator(function):
    pass
"#;
        let found = python_definitions(source);
        let expected = [
            ("app", Kind::Value, false),
            ("index", Kind::Function, true),
            ("order_list", Kind::Function, true),
            ("test_creates_order", Kind::Function, true),
            ("testing_helper", Kind::Function, false),
            ("decorator", Kind::Function, false),
            ("function", Kind::Value, false),
        ];
        let expected: Vec<(String, Kind, bool)> = expected
            .iter()
            .map(|(name, kind, test)| (name.to_string(), *kind, *test))
            .collect();
        assert_eq!(found, expected);
    }

    /// (名前, 種別, テスト関数か, 注釈の型か)
    fn java_definitions(source: &str) -> Vec<(String, Kind, bool, bool)> {
        let mut extractor = Extractor::new(Language::Java).unwrap();
        extractor
            .extract(source)
            .definitions
            .into_iter()
            .map(|definition| {
                (
                    definition.name,
                    definition.kind,
                    definition.is_test,
                    definition.is_annotation,
                )
            })
            .collect()
    }

    fn java_names(source: &str) -> Vec<(String, Kind)> {
        java_definitions(source)
            .into_iter()
            .map(|(name, kind, _, _)| (name, kind))
            .collect()
    }

    #[test]
    fn extracts_java_definitions() {
        let source = r#"
class OrderService<T> extends BaseService {
    static final int MAX_RETRY = 3, MIN_RETRY = 1;
    private String userName;
    OrderService(int orderId) {}
    void run(String label, int... restArgs) {
        var total = 1;
        for (String item : items) {}
        try (var reader = open()) {} catch (IOException caught) {}
        orders.forEach(entry -> {});
        pairs.forEach((key, value) -> {});
        if (shape instanceof Circle circle) {}
    }
}
interface OrderRepository { int LIMIT = 1; void save(); }
enum Status { ACTIVE; }
record Point(int px, int py) {}
@interface Retry { int count() default 3; }
"#;
        let expected = [
            ("OrderService", Kind::Type),
            ("MAX_RETRY", Kind::Constant),
            ("MIN_RETRY", Kind::Constant),
            ("userName", Kind::Value),
            ("orderId", Kind::Value),
            ("run", Kind::Function),
            ("label", Kind::Value),
            ("restArgs", Kind::Value),
            ("total", Kind::Value),
            ("item", Kind::Value),
            ("reader", Kind::Value),
            ("caught", Kind::Value),
            ("entry", Kind::Value),
            ("key", Kind::Value),
            ("value", Kind::Value),
            ("circle", Kind::Value),
            ("OrderRepository", Kind::Type),
            ("LIMIT", Kind::Constant),
            ("save", Kind::Function),
            ("Status", Kind::Type),
            ("ACTIVE", Kind::Constant),
            ("Point", Kind::Type),
            ("px", Kind::Value),
            ("py", Kind::Value),
            ("Retry", Kind::Type),
            ("count", Kind::Value),
        ];
        let expected: Vec<(String, Kind)> = expected.iter().map(|(name, kind)| (name.to_string(), *kind)).collect();
        assert_eq!(java_names(source), expected);
    }

    #[test]
    fn skips_java_names_decided_elsewhere() {
        let source = r#"
class OrderTask implements Runnable {
    @Override
    public void run() {}
    @java.lang.Override
    public String toString() { return ""; }
    public static void main(String[] args) {
        executor.submit(new Callable<Integer>() {
            public Integer call() { return 1; }
        });
        try (var ignored = lock()) {} catch (IOException ignored) {}
        int unused = 1;
    }
    void main() {}
}
"#;
        let found: Vec<String> = java_names(source).into_iter().map(|(name, _)| name).collect();
        // 静的でない main は JVM の入口でないので検査する
        assert_eq!(found, ["OrderTask", "args", "main"]);
    }

    #[test]
    fn reads_java_tests_and_annotations() {
        let source = r#"
@interface Since { double value(); }
class OrderTest {
    @Test void createsOrder() {}
    @ParameterizedTest void parsesOrders(String line) {}
    @org.junit.Test public void rejectsEmpty() {}
    public void testCreate() {}
    void testing() {}
}
"#;
        let expected = [
            ("Since", Kind::Type, false, true),
            ("value", Kind::Value, false, false),
            ("OrderTest", Kind::Type, false, false),
            ("createsOrder", Kind::Function, true, false),
            ("parsesOrders", Kind::Function, true, false),
            ("line", Kind::Value, false, false),
            ("rejectsEmpty", Kind::Function, true, false),
            ("testCreate", Kind::Function, true, false),
            ("testing", Kind::Function, false, false),
        ];
        let expected: Vec<(String, Kind, bool, bool)> = expected
            .iter()
            .map(|(name, kind, test, annotation)| (name.to_string(), *kind, *test, *annotation))
            .collect();
        assert_eq!(java_definitions(source), expected);
    }

    #[test]
    fn skips_definitions_inside_errors() {
        let mut extractor = Extractor::new(Language::Rust).unwrap();
        let extraction = extractor.extract("fn good_name() {}\nfn broken( { let inner_value = 1; \n");
        assert!(extraction.first_error.is_some());
        assert!(
            extraction
                .definitions
                .iter()
                .any(|definition| definition.name == "good_name")
        );
    }

    #[test]
    fn finds_lines_unread_because_of_errors() {
        let unread_rows = |language: Language, source: &str| {
            let extraction = Extractor::new(language).unwrap().extract(source);
            extraction.unread_lines.map(|lines| (lines.first_row, lines.last_row))
        };
        let conflict = |our_side: &str, their_side: &str| {
            format!("<<<<<<< HEAD\n{our_side}\n=======\n{their_side}\n>>>>>>> topic\n")
        };
        let classes = conflict("class OrderPool {}", "class StockPool {}");
        assert_eq!(unread_rows(Language::TypeScript, &classes), Some((0, 4)));
        assert_eq!(
            unread_rows(Language::Rust, &conflict("struct OrderPool;", "struct StockPool;")),
            Some((0, 4))
        );
        // 前後の定義を読めても、間の行を読めなければ知らせる
        let source = format!("import a from 'a';\n\n{classes}\nclass LaterPool {{}}\n");
        assert_eq!(unread_rows(Language::TypeScript, &source), Some((2, 6)));
        // クラスの直後の印は比較の式として読まれ、大きなエラーにならない
        let source = format!("class FirstPool {{}}\n{classes}");
        assert_eq!(unread_rows(Language::TypeScript, &source), Some((1, 5)));
        assert_eq!(
            unread_rows(Language::TypeScript, "<html><body>404</body></html>\n"),
            Some((0, 0))
        );
        // 文法が読めない書き方が文の一部にあるだけのファイルと、定義の無いファイルは当たらない
        for source in [
            "export type * from './order';\nexport type * from './stock';\n",
            "// comment only\n",
            "",
        ] {
            assert_eq!(unread_rows(Language::TypeScript, source), None, "{source}");
        }
        assert_eq!(unread_rows(Language::Java, "import module org.junit.start;\n"), None);
    }
}
