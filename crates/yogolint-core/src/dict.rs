//! 用語辞書(TOML)の読み込みと、照合用の索引。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::PARTS_OF_SPEECH;
use crate::{Kind, Severity};

/// 辞書の層。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Domain,
    Verbs,
    Nouns,
    Abbrev,
    Deny,
    /// 一般の英単語(ESDB から生成)。他の層に無い語だけを許し、品詞も他の層を優先する
    English,
    /// 分野を問わずコードで使う技術用語(stdin・mutex など)。english 層と同じく他の層を優先する
    Tech,
}

impl Layer {
    pub const ALL: [Layer; 7] = [
        Layer::Domain,
        Layer::Verbs,
        Layer::Nouns,
        Layer::Abbrev,
        Layer::Deny,
        Layer::English,
        Layer::Tech,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Layer::Domain => "domain",
            Layer::Verbs => "verbs",
            Layer::Nouns => "nouns",
            Layer::Abbrev => "abbrev",
            Layer::Deny => "deny",
            Layer::English => "english",
            Layer::Tech => "tech",
        }
    }

    pub fn parse(text: &str) -> Option<Layer> {
        Layer::ALL.into_iter().find(|layer| layer.as_str() == text)
    }

    /// 書き出すときのファイル名(層の名前)
    pub fn file_name(self) -> &'static str {
        match self {
            Layer::Domain => "domain.toml",
            Layer::Verbs => "verbs.toml",
            Layer::Nouns => "nouns.toml",
            Layer::Abbrev => "abbrev.toml",
            Layer::Deny => "deny.toml",
            Layer::English => "english.toml",
            Layer::Tech => "tech.toml",
        }
    }

    /// 大量の語を持つ一般の層か(english・tech)。他の層に無い語だけを許す
    pub fn is_general(self) -> bool {
        matches!(self, Layer::English | Layer::Tech)
    }

    /// 許可層か
    pub fn is_allow(self) -> bool {
        self != Layer::Deny
    }
}

/// バイナリに埋め込んだ標準辞書(domain 層は持たない)。
pub const BUILTIN_DICTIONARIES: [(Layer, &str); 6] = [
    (Layer::Verbs, include_str!("../dicts/verbs.toml")),
    (Layer::Nouns, include_str!("../dicts/nouns.toml")),
    (Layer::Abbrev, include_str!("../dicts/abbrev.toml")),
    (Layer::Deny, include_str!("../dicts/deny.toml")),
    (Layer::English, include_str!("../dicts/english.toml")),
    (Layer::Tech, include_str!("../dicts/tech.toml")),
];

pub fn builtin_text(layer: Layer) -> Option<&'static str> {
    BUILTIN_DICTIONARIES
        .iter()
        .find(|(l, _)| *l == layer)
        .map(|(_, text)| *text)
}

/// 品詞は1つでも配列でもよい。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(untagged)]
pub enum PartOfSpeech {
    #[default]
    Unspecified,
    One(String),
    Many(Vec<String>),
}

impl PartOfSpeech {
    fn to_vec(&self) -> Vec<String> {
        match self {
            PartOfSpeech::Unspecified => vec![],
            PartOfSpeech::One(pos) => vec![pos.clone()],
            PartOfSpeech::Many(list) => list.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    #[default]
    Any,
    First,
    Last,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Term {
    pub word: String,
    #[serde(default)]
    pub pos: PartOfSpeech,
    /// 訳語や説明。辞書を読む人のためのもので、検査には使わない
    pub description: Option<String>,
    #[serde(default)]
    pub pair: Vec<String>,
    #[serde(default)]
    pub avoid: Vec<String>,
    /// avoid の語を使ったときの重大度
    pub severity: Option<Severity>,
    #[serde(default)]
    pub forms: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DenyEntry {
    pub word: String,
    pub reason: Option<String>,
    pub suggest: Option<String>,
    #[serde(default)]
    pub avoid: Vec<String>,
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub kinds: Vec<Kind>,
    pub severity: Option<Severity>,
    /// 文脈で意味が変わる禁止語か(CLI のフラグの flag)。既定では禁止せず、
    /// 設定 `[rules.denied-word]` の `context-words` に書いたリポジトリだけで禁止する
    #[serde(default, rename = "context-word")]
    pub context_word: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternEntry {
    pub regex: String,
    pub reason: Option<String>,
    pub suggest: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Kind>,
    pub severity: Option<Severity>,
}

/// 後ろに数字が付くと意味を持つ語(`[numbers]` の表)。語と数字の組は連番とみなさず、1つの名詞として判定する。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberedWords {
    /// 後ろの数字が版になる語(`JAVA_9`・`PY36`・`ResponseV2`)
    #[serde(default)]
    pub version: Vec<String>,
    /// 後ろの数字が課題番号になる語(`testLang100`)。課題の接頭辞はプロジェクトごとに違うので、ドメイン辞書に書く
    #[serde(default)]
    pub issue: Vec<String>,
}

/// 語の後ろの数字の意味
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Number {
    Version,
    Issue,
}

/// 辞書 TOML 1ファイルの内容。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DictFile {
    pub version: u32,
    pub layer: Layer,
    #[serde(default)]
    pub terms: Vec<Term>,
    #[serde(default)]
    pub deny: Vec<DenyEntry>,
    #[serde(default)]
    pub patterns: Vec<PatternEntry>,
    /// 品詞 → 語の一覧。語と品詞だけを持つ大量の語(english 層)を短く書く
    #[serde(default)]
    pub words: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub numbers: NumberedWords,
}

#[derive(Debug, Clone)]
pub struct DictError {
    pub source_name: String,
    pub message: String,
}

impl fmt::Display for DictError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.source_name, self.message)
    }
}

impl std::error::Error for DictError {}

impl DictFile {
    pub fn parse(source_name: &str, text: &str) -> Result<DictFile, DictError> {
        if text.trim().is_empty() {
            return Err(DictError {
                source_name: source_name.to_string(),
                message: "辞書が空。`yogolint words --format toml` の出力は、この辞書ではなく別のファイルに書き出し、確かめた項目をこの辞書に写す".to_string(),
            });
        }
        let file: DictFile = toml::from_str(text).map_err(|error| DictError {
            source_name: source_name.to_string(),
            message: removed_key_message(text).unwrap_or_else(|| error.to_string()),
        })?;
        if file.version != 1 {
            return Err(DictError {
                source_name: source_name.to_string(),
                message: format!("unsupported dictionary version {}", file.version),
            });
        }
        let mistakes = file.mistakes();
        if !mistakes.is_empty() {
            return Err(DictError {
                source_name: source_name.to_string(),
                message: mistakes.join("、"),
            });
        }
        Ok(file)
    }

    /// 書いても検査に効かない項目(無い品詞、識別子の語になり得ない語、同じ語の重複)を、全て挙げる
    fn mistakes(&self) -> Vec<String> {
        let mut mistakes = Vec::new();
        let term_pos = self.terms.iter().flat_map(|term| term.pos.to_vec());
        let unknown_pos: BTreeSet<String> = term_pos
            .chain(self.words.keys().cloned())
            .filter(|pos| !PARTS_OF_SPEECH.contains(&pos.as_str()))
            .collect();
        for pos in unknown_pos {
            mistakes.push(format!(
                "品詞 {pos:?} は無い({} のいずれか)",
                PARTS_OF_SPEECH.join(" / ")
            ));
        }
        let term_words = self
            .terms
            .iter()
            .flat_map(|term| std::iter::once(&term.word).chain(&term.forms).chain(&term.avoid));
        let deny_words = self
            .deny
            .iter()
            .flat_map(|entry| std::iter::once(&entry.word).chain(&entry.avoid));
        let words = term_words
            .chain(deny_words)
            .chain(self.words.values().flatten())
            .chain(&self.numbers.version)
            .chain(&self.numbers.issue);
        for word in words {
            if word.is_empty() {
                mistakes.push("空の語がある".to_string());
            } else if !word.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                mistakes.push(format!(
                    "語 {word:?} は、どの名前にも一致しない(英字と数字だけの1語で書く)"
                ));
            }
        }
        let term_words: Vec<&str> = self.terms.iter().map(|term| term.word.as_str()).collect();
        let deny_words: Vec<&str> = self.deny.iter().map(|entry| entry.word.as_str()).collect();
        for (table, words) in [("[[terms]]", term_words), ("[[deny]]", deny_words)] {
            let mut seen = HashSet::new();
            for word in words {
                if !word.is_empty() && !seen.insert(word.to_ascii_lowercase()) {
                    mistakes.push(format!("{table} に語 {word:?} が2つ以上ある(1つにまとめる)"));
                }
            }
        }
        mistakes
    }
}

/// 0.8.0 でやめた項目が残っていれば、直し方
fn removed_key_message(text: &str) -> Option<String> {
    let table: toml::Table = toml::from_str(text).ok()?;
    let has_key = |list: &str, key: &str| {
        table
            .get(list)
            .and_then(toml::Value::as_array)
            .is_some_and(|entries| entries.iter().any(|entry| entry.get(key).is_some()))
    };
    if has_key("terms", "ja") || has_key("terms", "definition") {
        return Some(
            "[[terms]] の `ja` と `definition` は、0.8.0 で `description` の1つになった。`description` にまとめる"
                .to_string(),
        );
    }
    has_key("deny", "pos").then(|| "[[deny]] の `pos` は、使っていないので 0.8.0 でやめた。行を消す".to_string())
}

/// 許可された語
#[derive(Debug, Clone)]
pub struct AllowedWord {
    /// 原形(forms から引いたときは登録した語)
    pub lemma: String,
    pub pos: Vec<String>,
    pub layer: Layer,
}

/// 避ける同義語・展開すべき略語
#[derive(Debug, Clone)]
pub struct AvoidWord {
    pub canonical_word: String,
    pub canonical_pos: Vec<String>,
    pub severity: Severity,
    pub layer: Layer,
}

/// 禁止語
#[derive(Debug, Clone)]
pub struct DeniedWord {
    /// 辞書に書いた禁止語(異表記で引いたときもこちら)
    pub word: String,
    pub reason: Option<String>,
    pub suggest: Option<String>,
    pub position: Position,
    pub kinds: Vec<Kind>,
    pub severity: Severity,
    /// 文脈で意味が変わる禁止語か
    pub context_word: bool,
    pub layer: Layer,
}

#[derive(Debug, Clone)]
pub struct DeniedPattern {
    pub regex: Regex,
    pub reason: Option<String>,
    pub suggest: Option<String>,
    pub kinds: Vec<Kind>,
    pub severity: Severity,
}

/// 全層を合わせた照合用の索引。
#[derive(Debug, Clone, Default)]
pub struct Dictionary {
    pub allowed_words: HashMap<String, AllowedWord>,
    pub avoided_words: HashMap<String, AvoidWord>,
    pub denied_words: HashMap<String, DeniedWord>,
    pub patterns: Vec<DeniedPattern>,
    /// 数字を含む語(`utf8` など)。長い順
    pub digit_words: Vec<String>,
    /// 後ろに数字が付くと意味を持つ語(`[numbers]` の表)
    pub numbered: HashMap<String, Number>,
}

impl Dictionary {
    /// 埋め込み辞書の `builtin` 層と、利用者のドメイン辞書から索引を作る。
    pub fn load(builtin_layers: &[Layer], domain: Option<&DictFile>) -> Result<Dictionary, DictError> {
        let mut files: Vec<DictFile> = Vec::new();
        for (layer, text) in BUILTIN_DICTIONARIES {
            if builtin_layers.contains(&layer) {
                files.push(DictFile::parse(&format!("builtin:{}", layer.as_str()), text)?);
            }
        }
        files.extend(domain.cloned());
        Dictionary::from_files(&files)
    }

    pub fn from_files(files: &[DictFile]) -> Result<Dictionary, DictError> {
        let mut dictionary = Dictionary::default();
        // domain の品詞・避ける同義語・禁止語を先に入れ、他の層は品詞を足すだけにする。english 層は最後に、他の層に無い語だけを入れる
        let mut ordered: Vec<&DictFile> = files.iter().collect();
        ordered.sort_by_key(|file| match file.layer {
            Layer::Domain => 0,
            Layer::English | Layer::Tech => 2,
            _ => 1,
        });
        for file in ordered {
            dictionary.add_file(file)?;
        }
        let mut digit_words: Vec<String> = dictionary
            .allowed_words
            .keys()
            .chain(dictionary.denied_words.keys())
            .filter(|word| word.bytes().any(|byte| byte.is_ascii_digit()))
            .cloned()
            .collect();
        digit_words.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        digit_words.dedup();
        dictionary.digit_words = digit_words;
        Ok(dictionary)
    }

    fn add_file(&mut self, file: &DictFile) -> Result<(), DictError> {
        for term in &file.terms {
            let word = term.word.to_ascii_lowercase();
            let pos = term.pos.to_vec();
            self.add_allowed(&word, &word, &pos, file.layer);
            for form in &term.forms {
                self.add_allowed(&form.to_ascii_lowercase(), &word, &pos, file.layer);
            }
            for avoid in &term.avoid {
                self.avoided_words
                    .entry(avoid.to_ascii_lowercase())
                    .or_insert(AvoidWord {
                        canonical_word: word.clone(),
                        canonical_pos: pos.clone(),
                        severity: term.severity.unwrap_or(Severity::Warning),
                        layer: file.layer,
                    });
            }
        }
        for (pos, words) in &file.words {
            let pos = [pos.clone()];
            for word in words {
                let word = word.to_ascii_lowercase();
                // english・tech 層の語は、他の層に同じ語があれば品詞を足さない(他の層の品詞を優先する)
                let from_other_layer = self
                    .allowed_words
                    .get(&word)
                    .is_some_and(|entry| entry.layer != file.layer);
                if !file.layer.is_general() || !from_other_layer {
                    self.add_allowed(&word, &word, &pos, file.layer);
                }
            }
        }
        for entry in &file.deny {
            // ドメイン辞書に同じ禁止語があれば、標準辞書の項目は異表記も含めて使わない
            let is_overridden = |word: &str| {
                self.denied_words
                    .get(word)
                    .is_some_and(|entry| entry.layer == Layer::Domain && file.layer != Layer::Domain)
            };
            if is_overridden(&entry.word.to_ascii_lowercase()) {
                continue;
            }
            let denied_word = DeniedWord {
                word: entry.word.to_ascii_lowercase(),
                reason: entry.reason.clone(),
                suggest: entry.suggest.clone(),
                position: entry.position,
                kinds: entry.kinds.clone(),
                severity: entry.severity.unwrap_or(Severity::Warning),
                context_word: entry.context_word,
                layer: file.layer,
            };
            for alias in &entry.avoid {
                self.denied_words
                    .entry(alias.to_ascii_lowercase())
                    .or_insert_with(|| denied_word.clone());
            }
            self.denied_words.insert(denied_word.word.clone(), denied_word);
        }
        for (words, number) in [
            (&file.numbers.version, Number::Version),
            (&file.numbers.issue, Number::Issue),
        ] {
            for word in words {
                self.numbered.insert(word.to_ascii_lowercase(), number);
            }
        }
        for entry in &file.patterns {
            let regex = Regex::new(&entry.regex).map_err(|error| DictError {
                source_name: format!("layer {}", file.layer.as_str()),
                message: format!("invalid regex {:?}: {error}", entry.regex),
            })?;
            self.patterns.push(DeniedPattern {
                regex,
                reason: entry.reason.clone(),
                suggest: entry.suggest.clone(),
                kinds: entry.kinds.clone(),
                severity: entry.severity.unwrap_or(Severity::Warning),
            });
        }
        Ok(())
    }

    fn add_allowed(&mut self, word: &str, lemma: &str, pos: &[String], layer: Layer) {
        let entry = self
            .allowed_words
            .entry(word.to_string())
            .or_insert_with(|| AllowedWord {
                lemma: lemma.to_string(),
                pos: vec![],
                layer,
            });
        for p in pos {
            if !entry.pos.contains(p) {
                entry.pos.push(p.clone());
            }
        }
    }

    /// 文脈で意味が変わる禁止語(辞書で `context-word = true` の語)
    pub fn context_words(&self) -> Vec<&str> {
        let mut words: Vec<&str> = self
            .denied_words
            .values()
            .filter(|entry| entry.context_word)
            .map(|entry| entry.word.as_str())
            .collect();
        words.sort_unstable();
        words.dedup();
        words
    }

    pub fn is_allowed(&self, word: &str) -> bool {
        self.allowed_words.contains_key(word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_dictionaries_parse() {
        let dictionary = Dictionary::load(&Layer::ALL, None).unwrap();
        assert!(dictionary.is_allowed("get"));
        assert!(dictionary.is_allowed("haystack"));
        assert_eq!(dictionary.avoided_words["retrieve"].canonical_word, "get");
        assert_eq!(dictionary.denied_words["mgr"].word, "manager");
        assert!(dictionary.digit_words.contains(&"utf8".to_string()));
    }

    #[test]
    fn domain_deny_entry_overrides_builtin_entry() {
        let domain = DictFile::parse(
            "test",
            "version = 1\nlayer = \"domain\"\n\
             [[deny]]\nword = \"Manager\"\nreason = \"own\"\nseverity = \"error\"\n\
             [[deny]]\nword = \"stock\"\navoid = [\"info\"]\n",
        )
        .unwrap();
        let dictionary = Dictionary::load(&Layer::ALL, Some(&domain)).unwrap();
        let manager = &dictionary.denied_words["manager"];
        assert_eq!(manager.reason.as_deref(), Some("own"));
        assert_eq!(manager.severity, Severity::Error);
        assert_eq!(manager.position, Position::Any);
        // 標準辞書の項目の異表記も使わない
        assert!(!dictionary.denied_words.contains_key("mgr"));
        // ドメイン辞書の異表記も、標準辞書の禁止語より優先する
        assert_eq!(dictionary.denied_words["info"].word, "stock");
        // 他の標準の禁止語はそのまま
        assert_eq!(dictionary.denied_words["util"].layer, Layer::Deny);
    }

    #[test]
    fn removed_keys_show_how_to_fix() {
        let error = |text: &str| {
            DictFile::parse("test", &format!("version = 1\nlayer = \"domain\"\n{text}"))
                .unwrap_err()
                .message
        };
        assert!(error("[[terms]]\nword = \"a\"\nja = \"b\"\n").contains("`description`"));
        assert!(error("[[terms]]\nword = \"a\"\ndefinition = \"b\"\n").contains("`description`"));
        assert!(error("[[deny]]\nword = \"a\"\npos = \"noun\"\n").contains("`pos`"));
        assert!(error("[[terms]]\nword = \"a\"\nunknown = 1\n").contains("unknown"));
        assert!(DictFile::parse("test", "\n").unwrap_err().message.contains("空"));
    }

    #[test]
    fn mistakes_are_all_reported() {
        let parse_domain = |text: &str| DictFile::parse("test", &format!("version = 1\nlayer = \"domain\"\n{text}"));
        let message = parse_domain(
            "[[terms]]\nword = \"order\"\npos = [\"noun\", \"nuon\"]\n\
             [[terms]]\nword = \"\"\n\
             [[terms]]\nword = \"purchase order\"\n\
             [[terms]]\nword = \"出荷\"\n\
             [[terms]]\nword = \"Order\"\n\
             [[deny]]\nword = \"stock\"\n[[deny]]\nword = \"stock\"\n",
        )
        .unwrap_err()
        .message;
        for part in [
            "\"nuon\"",
            "空の語",
            "\"purchase order\"",
            "\"出荷\"",
            "[[terms]] に語 \"Order\"",
            "[[deny]] に語 \"stock\"",
        ] {
            assert!(message.contains(part), "{part}: {message}");
        }
        // 品詞の省略、数字を含む語、許可語と禁止語の両方にある語は誤りでない
        assert!(parse_domain("[[terms]]\nword = \"utf8\"\n[[deny]]\nword = \"utf8\"\n").is_ok());
    }

    #[test]
    fn english_layer_does_not_override_other_layers() {
        let english = DictFile::parse(
            "test",
            "version = 1\nlayer = \"english\"\n[words]\nnoun = [\"order\", \"haystack\"]\nverb = [\"order\"]\n",
        )
        .unwrap();
        let domain = DictFile::parse(
            "test",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"order\"\npos = \"noun\"\n",
        )
        .unwrap();
        let dictionary = Dictionary::from_files(&[english, domain]).unwrap();
        assert_eq!(dictionary.allowed_words["order"].pos, ["noun"]);
        assert_eq!(dictionary.allowed_words["order"].layer, Layer::Domain);
        assert_eq!(dictionary.allowed_words["haystack"].layer, Layer::English);
        assert!(DictFile::parse("test", "version = 1\nlayer = \"english\"\n[words]\nnouns = [\"x\"]\n").is_err());
    }

    #[test]
    fn numbered_words_have_meanings() {
        let file = DictFile::parse(
            "test",
            "version = 1\nlayer = \"domain\"\n[numbers]\nversion = [\"Java\"]\nissue = [\"lang\"]\n",
        )
        .unwrap();
        let dictionary = Dictionary::from_files(&[file]).unwrap();
        assert_eq!(dictionary.numbered["java"], Number::Version);
        assert_eq!(dictionary.numbered["lang"], Number::Issue);
        // 版・課題番号の語は、それだけでは許可する語にしない
        assert!(!dictionary.is_allowed("lang"));
        assert!(DictFile::parse("test", "version = 1\nlayer = \"domain\"\n[numbers]\nyear = [\"cal\"]\n").is_err());
    }

    #[test]
    fn forms_point_to_lemma() {
        let file = DictFile::parse(
            "test",
            "version = 1\nlayer = \"domain\"\n[[terms]]\nword = \"order\"\npos = \"noun\"\nforms = [\"orders\"]\n",
        )
        .unwrap();
        let dictionary = Dictionary::from_files(&[file]).unwrap();
        assert_eq!(dictionary.allowed_words["orders"].lemma, "order");
    }
}
