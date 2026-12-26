//! 設定ファイル `yogolint.toml` の内容。項目名は全て kebab-case(規則名と揃える)。

use std::fmt;

use serde::de::{self, IntoDeserializer, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::{Kind, Layer, Rule, Severity};

/// 品詞の名前(辞書の `pos` と同じ)
pub const PARTS_OF_SPEECH: [&str; 10] = [
    "verb",
    "prefix",
    "noun",
    "adjective",
    "adverb",
    "preposition",
    "determiner",
    "conjunction",
    "pronoun",
    "interjection",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct Config {
    pub languages: Vec<String>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub kinds: Vec<Kind>,
    /// 埋め込み辞書のうち使う層
    pub builtin_dictionaries: Vec<Layer>,
    /// 規則ごとの設定(重大度と、品詞の規則が認める品詞)
    pub rules: Rules,
    pub allow_compound_words: bool,
    pub min_word_length: usize,
    pub allow_single_letter: Vec<String>,
    /// 1文字の名前を許す範囲。クロージャの引数とローカル変数を、宣言した行から最後に使う行までが
    /// この行数以内なら報告しない。0 なら全て報告する
    pub short_name_max_lines: usize,
    pub ignore_words: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            languages: vec!["rust".into(), "typescript".into(), "python".into(), "java".into()],
            include: vec![],
            exclude: vec![],
            kinds: vec![Kind::Function, Kind::Type, Kind::Value, Kind::Constant],
            builtin_dictionaries: vec![
                Layer::Verbs,
                Layer::Nouns,
                Layer::Abbrev,
                Layer::Deny,
                Layer::English,
                Layer::Tech,
            ],
            rules: Rules::default(),
            allow_compound_words: false,
            min_word_length: 2,
            allow_single_letter: ["i", "j", "k", "n", "x", "y"].map(String::from).to_vec(),
            short_name_max_lines: 3,
            ignore_words: vec![],
        }
    }
}

impl Config {
    pub fn from_toml(text: &str) -> Result<Config, toml::de::Error> {
        toml::from_str(text).map_err(|error| match removed_key_message(text) {
            Some(message) => de::Error::custom(message),
            None => error,
        })
    }

    /// 辞書と突き合わせて確かめる。`context-words` の語は、辞書で `context-word = true` の禁止語であること
    pub fn validate(&self, dictionary: &crate::Dictionary) -> Result<(), String> {
        for word in &self.rules.denied_word.context_words {
            let is_context_word = dictionary
                .denied_words
                .get(word)
                .is_some_and(|entry| entry.context_word && entry.word == *word);
            if !is_context_word {
                let known_words: Vec<&str> = dictionary.context_words();
                return Err(format!(
                    "[rules.denied-word] の context-words の {word} は、文脈で意味が変わる禁止語ではない(辞書で context-word = true の語: {})",
                    known_words.join(", ")
                ));
            }
        }
        Ok(())
    }
}

/// 0.8.0 でやめた項目が残っていれば、直し方
fn removed_key_message(text: &str) -> Option<&'static str> {
    let table: toml::Table = toml::from_str(text).ok()?;
    [
        (
            "dictionaries",
            "`dictionaries` は 0.8.0 でやめた。ドメイン辞書を .yogolint/dicts/domain.toml に移し、`dictionaries` の行を消す。\
             標準辞書の層を差し替えていたなら、変えた項目だけをドメイン辞書に写す",
        ),
        (
            "baseline",
            "`baseline` は 0.8.0 でやめた。ベースラインのファイルを .yogolint/baseline.json に移し、`baseline` の行を消す",
        ),
        ("ignore-paths", "`ignore-paths` は 0.8.0 でやめた。同じ働きの `exclude` に書く"),
    ]
    .into_iter()
    .find(|(key, _)| table.contains_key(*key))
    .map(|(_, message)| message)
}

/// `[rules]`: 規則ごとの設定。省いた規則は既定の重大度で報告する。
///
/// - 重大度だけなら `unknown-word = "error"` と1行で書く。`none` で報告しない。
/// - 品詞の規則は表にして、重大度(`severity`)と認める品詞(`allow`)を書ける。
/// - denied-word・denied-pattern・avoided-word は既定では辞書の項目ごとの重大度を使い、
///   ここで指定すると全ての項目の重大度を上書きする。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct Rules {
    pub denied_word: DeniedWordRule,
    pub denied_pattern: Option<Severity>,
    pub avoided_word: Option<Severity>,
    pub unknown_word: Option<Severity>,
    pub compound_word: Option<Severity>,
    pub short_word: Option<Severity>,
    pub function_first_word_part_of_speech: PartOfSpeechRule,
    pub type_last_word_part_of_speech: PartOfSpeechRule,
    pub value_last_word_part_of_speech: PartOfSpeechRule,
    pub constant_last_word_part_of_speech: PartOfSpeechRule,
    pub function_noun_verb_order: Option<Severity>,
    pub non_ascii_identifier: Option<Severity>,
    pub syntax_error: Option<Severity>,
}

impl Rules {
    /// 設定で指定した重大度。指定が無ければ None
    pub fn configured(&self, rule: Rule) -> Option<Severity> {
        match rule {
            Rule::DeniedWord => self.denied_word.severity,
            Rule::DeniedPattern => self.denied_pattern,
            Rule::AvoidedWord => self.avoided_word,
            Rule::UnknownWord => self.unknown_word,
            Rule::CompoundWord => self.compound_word,
            Rule::ShortWord => self.short_word,
            Rule::FunctionFirstWordPartOfSpeech => self.function_first_word_part_of_speech.severity,
            Rule::TypeLastWordPartOfSpeech => self.type_last_word_part_of_speech.severity,
            Rule::ValueLastWordPartOfSpeech => self.value_last_word_part_of_speech.severity,
            Rule::ConstantLastWordPartOfSpeech => self.constant_last_word_part_of_speech.severity,
            Rule::FunctionNounVerbOrder => self.function_noun_verb_order,
            Rule::NonAsciiIdentifier => self.non_ascii_identifier,
            Rule::SyntaxError => self.syntax_error,
        }
    }

    /// 規則の重大度。設定 → 規則の既定 → `fallback`(辞書の項目の重大度)の順に決める
    pub fn severity(&self, rule: Rule, fallback: Severity) -> Severity {
        self.configured(rule)
            .or_else(|| rule.default_severity())
            .unwrap_or(fallback)
    }

    /// 品詞の規則で、設定が認める品詞。指定が無ければ None(言語の慣習に従う)
    pub fn allowed_parts_of_speech(&self, rule: Rule) -> Option<&[String]> {
        let setting = match rule {
            Rule::FunctionFirstWordPartOfSpeech => &self.function_first_word_part_of_speech,
            Rule::TypeLastWordPartOfSpeech => &self.type_last_word_part_of_speech,
            Rule::ValueLastWordPartOfSpeech => &self.value_last_word_part_of_speech,
            Rule::ConstantLastWordPartOfSpeech => &self.constant_last_word_part_of_speech,
            _ => return None,
        };
        setting.allow.as_deref()
    }
}

/// 禁止語の規則の設定。`"warning"` のような重大度か、
/// `{ severity = "warning", context-words = ["flag"] }` の表で書く。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeniedWordRule {
    pub severity: Option<Severity>,
    /// 文脈で意味が変わる禁止語(辞書で `context-word = true` の語)のうち、このリポジトリで禁止する語
    pub context_words: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct DeniedWordTable {
    severity: Option<Severity>,
    #[serde(default)]
    context_words: Vec<String>,
}

impl<'de> Deserialize<'de> for DeniedWordRule {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RuleVisitor;
        impl<'de> Visitor<'de> for RuleVisitor {
            type Value = DeniedWordRule;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("重大度(\"warning\" など)か、severity・context-words を持つ表")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<DeniedWordRule, E> {
                Ok(DeniedWordRule {
                    severity: Some(Severity::deserialize(value.into_deserializer())?),
                    context_words: vec![],
                })
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<DeniedWordRule, M::Error> {
                let table = DeniedWordTable::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(DeniedWordRule {
                    severity: table.severity,
                    context_words: table
                        .context_words
                        .iter()
                        .map(|word| word.to_ascii_lowercase())
                        .collect(),
                })
            }
        }
        deserializer.deserialize_any(RuleVisitor)
    }
}

/// 品詞の規則の設定。`"info"` のような重大度か、`{ severity = "info", allow = ["noun"] }` の表で書く。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartOfSpeechRule {
    pub severity: Option<Severity>,
    /// 認める品詞
    pub allow: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartOfSpeechTable {
    severity: Option<Severity>,
    #[serde(default, deserialize_with = "part_of_speech_list")]
    allow: Option<Vec<String>>,
}

impl<'de> Deserialize<'de> for PartOfSpeechRule {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RuleVisitor;
        impl<'de> Visitor<'de> for RuleVisitor {
            type Value = PartOfSpeechRule;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("重大度(\"info\" など)か、severity・allow を持つ表")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<PartOfSpeechRule, E> {
                Ok(PartOfSpeechRule {
                    severity: Some(Severity::deserialize(value.into_deserializer())?),
                    allow: None,
                })
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<PartOfSpeechRule, M::Error> {
                let table = PartOfSpeechTable::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(PartOfSpeechRule {
                    severity: table.severity,
                    allow: table.allow,
                })
            }
        }
        deserializer.deserialize_any(RuleVisitor)
    }
}

/// 品詞の一覧を読み、知らない品詞名を誤りにする
fn part_of_speech_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    let list = Vec::<String>::deserialize(deserializer)?;
    if let Some(unknown) = list.iter().find(|pos| !PARTS_OF_SPEECH.contains(&pos.as_str())) {
        return Err(de::Error::custom(format!(
            "品詞 {unknown} は無い({} のいずれか)",
            PARTS_OF_SPEECH.join(" / ")
        )));
    }
    Ok(Some(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spec_example() {
        let config = Config::from_toml(
            r#"
languages = ["rust"]
include = ["src/**"]
exclude = ["**/generated/**"]
kinds = ["function", "type", "value", "constant"]
builtin-dictionaries = ["verbs", "nouns", "abbrev", "deny"]
allow-compound-words = false
min-word-length = 2
allow-single-letter = ["i", "j", "k", "n", "x", "y"]
ignore-words = []

[rules]
unknown-word = "error"
function-noun-verb-order = "none"
type-last-word-part-of-speech = "warning"

[rules.function-first-word-part-of-speech]
allow = ["verb", "prefix"]

[rules.value-last-word-part-of-speech]
severity = "warning"
allow = ["noun"]
"#,
        )
        .unwrap();
        let rules = &config.rules;
        assert_eq!(rules.severity(Rule::UnknownWord, Severity::None), Severity::Error);
        assert_eq!(
            rules.severity(Rule::FunctionNounVerbOrder, Severity::Error),
            Severity::None
        );
        assert_eq!(
            rules.severity(Rule::TypeLastWordPartOfSpeech, Severity::None),
            Severity::Warning
        );
        // 表で重大度を省けば既定の重大度
        assert_eq!(
            rules.severity(Rule::FunctionFirstWordPartOfSpeech, Severity::None),
            Severity::Warning
        );
        assert_eq!(
            rules
                .allowed_parts_of_speech(Rule::FunctionFirstWordPartOfSpeech)
                .unwrap(),
            ["verb", "prefix"]
        );
        assert_eq!(rules.allowed_parts_of_speech(Rule::TypeLastWordPartOfSpeech), None);
        // 辞書で決まる規則は、指定が無ければ辞書の項目の重大度
        assert_eq!(rules.severity(Rule::DeniedWord, Severity::Error), Severity::Error);
        assert!(rules.denied_word.context_words.is_empty());
    }

    #[test]
    fn rejects_unknown_rules_and_parts_of_speech() {
        assert!(Config::from_toml("[rules]\nposition = \"none\"").is_err());
        assert!(Config::from_toml("[rules]\nunknown = \"none\"").is_err());
        assert!(Config::from_toml("[rules.value-last-word-part-of-speech]\nallow = [\"verbs\"]").is_err());
        assert!(Config::from_toml("[rules.value-last-word-part-of-speech]\nallowed = [\"noun\"]").is_err());
        // allow を持てるのは品詞の規則だけ
        assert!(Config::from_toml("[rules.unknown-word]\nseverity = \"info\"").is_err());
    }

    #[test]
    fn denied_word_context_words() {
        let config =
            Config::from_toml("[rules.denied-word]\nseverity = \"error\"\ncontext-words = [\"Flag\"]").unwrap();
        assert_eq!(config.rules.denied_word.context_words, ["flag"]);
        assert_eq!(config.rules.severity(Rule::DeniedWord, Severity::Info), Severity::Error);
        assert!(Config::from_toml("[rules.denied-word]\ncontext-word = [\"flag\"]").is_err());
        // 辞書で context-word = true の語だけを書ける
        let dictionary = crate::Dictionary::load(&Layer::ALL, None).unwrap();
        assert!(config.validate(&dictionary).is_ok());
        let wrong = Config::from_toml("[rules.denied-word]\ncontext-words = [\"data\"]").unwrap();
        assert!(wrong.validate(&dictionary).unwrap_err().contains("data"));
    }

    #[test]
    fn removed_keys_show_how_to_fix() {
        for (text, expected) in [
            ("dictionaries = [\"dicts/domain.toml\"]", ".yogolint/dicts/domain.toml"),
            ("baseline = \"baseline.json\"", ".yogolint/baseline.json"),
            ("ignore-paths = [\"out/**\"]", "`exclude`"),
        ] {
            let message = Config::from_toml(text).unwrap_err().to_string();
            assert!(message.contains(expected), "{message}");
        }
    }

    #[test]
    fn rejects_unknown_key() {
        assert!(Config::from_toml("allowCompoundWords = true").is_err());
        assert!(Config::from_toml("unknwon-word = \"error\"").is_err());
    }
}
