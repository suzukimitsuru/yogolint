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
}

impl Language {
    pub const ALL: [Language; 3] = [Language::Rust, Language::TypeScript, Language::Tsx];

    /// 設定 `languages` に書く名前
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "rust",
            Language::TypeScript | Language::Tsx => "typescript",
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
            Language::Rust | Language::TypeScript | Language::Tsx => "//",
        }
    }

    /// 名前が外部で決まる定義か(定義でなく参照に当たるので検査しない)。
    /// Rust では trait 実装(`impl Trait for X`)の中のメソッド・関連型・関連定数。
    /// TypeScript は `is_external_typescript_name` を参照。
    fn is_external_name(self, name: Node, source: &str) -> bool {
        match self {
            Language::TypeScript | Language::Tsx => is_external_typescript_name(name, source),
            Language::Rust => {
                let Some(list) = name.parent().and_then(|item| item.parent()) else {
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
    fn is_test_function(self, name: Node, source: &str) -> bool {
        match self {
            Language::TypeScript | Language::Tsx => false,
            Language::Rust => {
                let Some(item) = name.parent().filter(|item| item.kind() == "function_item") else {
                    return false;
                };
                let mut sibling = item.prev_named_sibling();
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

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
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
}

#[derive(Debug, Clone, Default)]
pub struct Extraction {
    pub definitions: Vec<Definition>,
    /// 構文エラー内にあって検査しなかった定義の数
    pub skipped_in_error: usize,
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
        // 名前ノードの開始位置 → (パターン番号, 定義)
        let mut found: HashMap<usize, (usize, Definition)> = HashMap::new();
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
            };
            let pattern = found_match.pattern_index;
            match found.get(&definition.start_byte) {
                Some((existing, _)) if *existing <= pattern => {}
                _ => {
                    found.insert(definition.start_byte, (pattern, definition));
                }
            }
        }
        let mut definitions: Vec<Definition> = found.into_values().map(|(_, definition)| definition).collect();
        definitions.sort_by_key(|definition| definition.start_byte);
        extraction.definitions = definitions;
        extraction.skipped_in_error = skipped.len();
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

/// `#[test]`・`#[tokio::test]`・`#[test_case(..)]` のように、属性の最後の名前が test で始まるか。
/// `#[cfg(test)]` は含めない。
fn is_test_attribute(text: &str) -> bool {
    let inner = text.trim().trim_start_matches("#[").trim_end_matches(']');
    let path = inner.split(['(', '=', ' ']).next().unwrap_or_default();
    let last = path.rsplit("::").next().unwrap_or_default();
    last == "test" || last.starts_with("test_")
}

fn inside_error(node: Node) -> bool {
    let mut current = Some(node);
    while let Some(node) = current {
        if node.is_error() || node.is_missing() {
            return true;
        }
        current = node.parent();
    }
    false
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
}
