//! 照合: 1語ごとに 禁止 → 避ける同義語 → 許可層 → 連結語 → 未知語 の順に判定する。

use std::collections::{HashMap, HashSet};

use crate::dict::{Dictionary, Position};
use crate::extract::{Definition, Extraction, Extractor};
use crate::split::{Word, decompose_compound, join_numbers, split_identifier, trim_identifier};
use crate::{Config, Finding, Kind, Language, Layer, Location, Rule, Severity};

/// 抑止コメント。ESLint の利用者として慣れた `eslint-disable-next-line` を参考にした
const DISABLE_NEXT_LINE: &str = "yogolint-disable-next-line";

/// 設定と辞書を持ち、ソースを検査する。
pub struct Linter {
    config: Config,
    dictionary: Dictionary,
    extractors: HashMap<Language, Extractor>,
    /// リポジトリの型名の最後の語([`Linter::add_type_names`] で集める)
    type_words: HashSet<String>,
}

/// 1語の照合結果
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// 許可。原形と品詞を持つ
    Allowed { pos: Vec<String> },
    Report {
        rule: Rule,
        severity: Severity,
        message: String,
        suggestions: Vec<String>,
    },
}

impl Linter {
    pub fn new(config: Config, dictionary: Dictionary) -> Linter {
        Linter {
            config,
            dictionary,
            extractors: HashMap::new(),
            type_words: HashSet::new(),
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn dictionary(&self) -> &Dictionary {
        &self.dictionary
    }

    /// ソース1つを検査する。重大度 none の報告も含めて返す(呼び出し側で除く)。
    /// 型名はこのソースの分だけを使う。リポジトリ全体の型名を使うには、先に全てのソースを
    /// [`Linter::extract`] して [`Linter::add_type_names`] し、[`Linter::check_extraction`] で検査する。
    pub fn check_source(&mut self, language: Language, source: &str) -> Result<Vec<Finding>, String> {
        let extraction = self.extract(language, source)?;
        self.add_type_names(&extraction);
        Ok(self.check_extraction(language, source, &extraction))
    }

    /// ソース1つから定義名を抽出する。
    pub fn extract(&mut self, language: Language, source: &str) -> Result<Extraction, String> {
        let extractor = match self.extractors.entry(language) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(Extractor::new(language)?),
        };
        Ok(extractor.extract(source))
    }

    /// 型名の最後の語を集める。値・定数の名前がこの語で終われば、その分野の名詞として使っているとみなす
    /// (`notify: Notify`、`ready: Ready`)。
    pub fn add_type_names(&mut self, extraction: &Extraction) {
        for definition in extraction
            .definitions
            .iter()
            .filter(|definition| definition.kind == Kind::Type)
        {
            if let Some(last) = self.split(&definition.name).pop() {
                self.type_words.insert(last.text);
            }
        }
    }

    /// 抽出済みの定義を検査する。
    pub fn check_extraction(&self, language: Language, source: &str, extraction: &Extraction) -> Vec<Finding> {
        let line_starts = line_starts(source);
        let disabled = disabled_lines(source, language.line_comment());
        let mut findings = Vec::new();
        let syntax_error = match extraction.unread_lines {
            _ if extraction.skipped_in_error > 0 => Some((
                extraction.first_error.unwrap_or((0, 0)),
                format!("構文エラー内の定義 {} 件を検査しなかった", extraction.skipped_in_error),
            )),
            Some(lines) => Some((
                (lines.first_row, lines.column_byte),
                format!(
                    "構文エラーのため、{} 行目の定義を読めず、検査しなかった",
                    if lines.first_row == lines.last_row {
                        (lines.first_row + 1).to_string()
                    } else {
                        format!("{}〜{}", lines.first_row + 1, lines.last_row + 1)
                    }
                ),
            )),
            None => None,
        };
        if let Some(((row, column_byte), message)) = syntax_error {
            let start_byte = line_starts.get(row).copied().unwrap_or(0) + column_byte;
            findings.push(Finding {
                location: location(source, &line_starts, start_byte, start_byte),
                identifier: String::new(),
                kind: None,
                word: String::new(),
                rule: Rule::SyntaxError,
                severity: self.severity(Rule::SyntaxError),
                message,
                suggestions: vec![],
            });
        }
        let naming = self.naming(language);
        for definition in &extraction.definitions {
            if !self.config.kinds.contains(&definition.kind) {
                continue;
            }
            for finding in self.check_definition(definition, &naming) {
                let start_byte = definition.start_byte + finding.start;
                let end_byte = definition.start_byte + finding.end;
                let is_suppressed = disabled.get(&definition.row).is_some_and(|words| {
                    words.is_empty() || words.iter().any(|word| *word == finding.word || *word == finding.lemma)
                });
                if is_suppressed {
                    continue;
                }
                findings.push(Finding {
                    location: location(source, &line_starts, start_byte, end_byte),
                    identifier: definition.name.clone(),
                    kind: Some(definition.kind),
                    word: finding.word,
                    rule: finding.rule,
                    severity: finding.severity,
                    message: finding.message,
                    suggestions: finding.suggestions,
                });
            }
        }
        findings
    }

    /// 規則の重大度(設定か、規則の既定)。辞書の項目ごとに重大度を持つ規則には使わない
    fn severity(&self, rule: Rule) -> Severity {
        self.config.rules.severity(rule, Severity::Warning)
    }

    /// 言語の命名の慣習を、設定 `[rules]` の `allow` で上書きしたもの
    fn naming(&self, language: Language) -> Naming {
        let convention = language.naming();
        let resolve = |rule: Rule, default: &[&str]| match self.config.rules.allowed_parts_of_speech(rule) {
            Some(allowed) => allowed.to_vec(),
            None => default.iter().map(|pos| pos.to_string()).collect(),
        };
        Naming {
            function_head: resolve(Rule::FunctionFirstWordPartOfSpeech, convention.function_head_pos),
            function_head_words: convention.function_head_words,
            standard_terms: convention.standard_terms,
            type_ending: resolve(Rule::TypeLastWordPartOfSpeech, convention.type_ending_pos),
            value_ending: resolve(Rule::ValueLastWordPartOfSpeech, convention.value_ending_pos),
            constant_ending: resolve(Rule::ConstantLastWordPartOfSpeech, convention.constant_ending_pos),
        }
    }

    /// 識別子1つを検査する(ファイルに依らない)。範囲は識別子の中のバイト位置。
    fn check_definition(&self, definition: &Definition, naming: &Naming) -> Vec<WordFinding> {
        let identifier = definition.name.as_str();
        let kind = definition.kind;
        let (trim_start, trim_end) = trim_identifier(identifier);
        let whole = |rule, severity, message: String, suggestions| WordFinding {
            start: trim_start,
            end: trim_end,
            word: identifier.to_string(),
            lemma: identifier.to_string(),
            rule,
            severity,
            message,
            suggestions,
        };
        if !identifier.is_ascii() {
            return vec![whole(
                Rule::NonAsciiIdentifier,
                self.severity(Rule::NonAsciiIdentifier),
                "英字以外を含む識別子は検査しない".into(),
                vec![],
            )];
        }
        let trimmed = identifier[trim_start..trim_end].to_ascii_lowercase();
        if trimmed.is_empty() || self.is_ignored(&trimmed) {
            return vec![];
        }
        // 使う所が宣言の近くに全て見えていれば、1文字の名前でも意味を取り違えにくい
        let is_used_nearby = definition
            .local_lines
            .is_some_and(|lines| lines <= self.config.short_name_max_lines);
        if is_used_nearby && trimmed.len() < self.config.min_word_length {
            return vec![];
        }

        let words = self.split(identifier);
        // 禁止パターンは識別子全体に照合する。数字が全て辞書の語(rgb8・u64 など)か、版・課題番号
        // (JAVA_9・testLang100)の一部なら照合しない(StaticAtomicU64 を連番とみなさない)
        let digits = |text: &str| text.bytes().filter(u8::is_ascii_digit).count();
        let all_digits_in_words = digits(&trimmed) == words.iter().map(|word| digits(&word.text)).sum::<usize>();
        if !all_digits_in_words
            && let Some(pattern) = self.dictionary.patterns.iter().find(|pattern| {
                (pattern.kinds.is_empty() || pattern.kinds.contains(&kind)) && pattern.regex.is_match(&trimmed)
            })
        {
            let reason = pattern
                .reason
                .clone()
                .unwrap_or_else(|| format!("禁止パターン {}", pattern.regex));
            let suggestions = pattern.suggest.iter().cloned().collect();
            let severity = self.config.rules.severity(Rule::DeniedPattern, pattern.severity);
            return vec![whole(Rule::DeniedPattern, severity, reason, suggestions)];
        }

        let last_index = words.len().saturating_sub(1);
        let position_of = |index: usize| WordPosition {
            is_first: index == 0,
            is_last: index == last_index,
        };
        let verdicts: Vec<Verdict> = words
            .iter()
            .enumerate()
            .map(|(index, word)| match word.number {
                // 版・課題番号(java9・v2・lang100)は、それを指す名詞とする
                Some(_) => Verdict::Allowed {
                    pos: vec!["noun".to_string()],
                },
                None => self.judge_word(&word.text, kind, position_of(index), naming),
            })
            .collect();
        // is・has・can・should で始まる値・定数は真偽値の名前で、末尾は状態や動作を表す
        // (isActive、hasChildren、shouldRetry)。末尾語の品詞は検査しない。
        // ただし is・has の後ろの動詞の原形は英語の誤りなので報告する(isTableExist)
        let predicate_name = words.len() > 1
            && matches!(kind, Kind::Value | Kind::Constant)
            && matches!(&verdicts[0], Verdict::Allowed { pos } if is_predicate_prefix(pos));
        let mut findings = Vec::new();
        for ((index, word), verdict) in words.iter().enumerate().zip(verdicts.iter().cloned()) {
            let position = position_of(index);
            match verdict {
                Verdict::Report { rule, .. }
                    if definition.is_test
                        && position.is_first
                        && matches!(rule, Rule::DeniedWord | Rule::AvoidedWord)
                        && !matches!(
                            self.judge_word(
                                &word.text,
                                kind,
                                WordPosition {
                                    is_first: false,
                                    is_last: position.is_last
                                },
                                naming
                            ),
                            Verdict::Report { .. }
                        ) =>
                {
                    // テスト関数の名前は文で書き、先頭語は文の動詞(handlesEmptyInput)。
                    // 関数名の先頭でだけ禁止・言い換える語(handle・do・retrieve)は報告しない
                }
                Verdict::Report {
                    rule,
                    severity,
                    message,
                    suggestions,
                } => {
                    findings.push(WordFinding::new(word, rule, severity, message, suggestions));
                }
                // テスト関数の名前は文で書き、注釈の型は指示や条件で書くので、品詞位置は検査しない
                Verdict::Allowed { .. } if definition.is_test || definition.is_annotation => {}
                Verdict::Allowed { pos } if predicate_name && position.is_last => {
                    if let Some(finding) = self.check_verb_after_auxiliary(word, &pos, kind, &words[0], naming) {
                        findings.push(finding);
                    }
                }
                Verdict::Allowed { pos } => {
                    if let Some(finding) = self.check_part_of_speech(word, &pos, kind, position, &words, naming) {
                        findings.push(finding);
                    }
                }
            }
        }
        if kind == Kind::Function
            && !definition.is_test
            && let Some(finding) = check_noun_verb_order(
                identifier,
                &words,
                &verdicts,
                self.severity(Rule::FunctionNounVerbOrder),
            )
        {
            findings.push(finding);
        }
        findings
    }

    /// 識別子を語に分け、版・課題番号の数字を前の語に含める。
    fn split(&self, identifier: &str) -> Vec<Word> {
        let words = split_identifier(identifier, &self.dictionary.digit_words);
        join_numbers(identifier, words, &self.dictionary.numbered)
    }

    fn is_ignored(&self, word: &str) -> bool {
        self.config
            .ignore_words
            .iter()
            .any(|ignored_word| ignored_word.eq_ignore_ascii_case(word))
    }

    /// 1語を判定する。
    fn judge_word(&self, text: &str, kind: Kind, position: WordPosition, naming: &Naming) -> Verdict {
        if self.is_ignored(text) {
            return Verdict::Allowed { pos: vec![] };
        }
        // 言語の慣習で関数名の先頭に置く語(Rust の new)
        if kind == Kind::Function && position.is_first && naming.function_head_words.contains(&text) {
            return Verdict::Allowed { pos: vec![] };
        }
        // 短すぎる語は、辞書を引く前に長さで判定する(辞書に冠詞として載る a も報告する)
        if text.len() < self.config.min_word_length {
            if self.config.allow_single_letter.iter().any(|letter| letter == text) {
                return Verdict::Allowed { pos: vec![] };
            }
            return Verdict::Report {
                rule: Rule::ShortWord,
                severity: self.severity(Rule::ShortWord),
                message: format!("{text}: 短すぎて意図を表さない"),
                suggestions: vec![],
            };
        }
        let candidates = lemma_candidates(text, &self.dictionary);
        // 言語の標準ライブラリの用語(Rust の drop・clone など)。避ける同義語に当たっても許す
        if let Some(pos) = candidates.iter().find_map(|candidate| {
            naming
                .standard_terms
                .iter()
                .find(|(term, _)| term == candidate)
                .map(|(_, pos)| pos.iter().map(|p| p.to_string()).collect())
        }) {
            return Verdict::Allowed { pos };
        }
        // 語そのものが許可層にあれば、原形化した形で禁止語・避ける同義語を引かない
        // (string → str、args → arg のような誤った原形を避ける)。english 層は一般の英単語を
        // 全て持つので数えない(managers を manager の複数形として禁止語で引く)
        let in_curated_layer = self
            .dictionary
            .allowed_words
            .get(text)
            .is_some_and(|entry| !entry.layer.is_general());
        let lookups = if in_curated_layer {
            &candidates[..1]
        } else {
            &candidates[..]
        };

        // 1. 禁止語
        for candidate in lookups {
            if let Some(denied) = self.dictionary.denied_words.get(candidate) {
                let matches_position = match denied.position {
                    Position::Any => true,
                    Position::First => position.is_first,
                    Position::Last => position.is_last,
                };
                let matches_kind = denied.kinds.is_empty() || denied.kinds.contains(&kind);
                // 文脈で意味が変わる禁止語は、設定の context-words に書いたときだけ禁止する
                let matches_context =
                    !denied.context_word || self.config.rules.denied_word.context_words.contains(&denied.word);
                if matches_position && matches_kind && matches_context {
                    let reason = denied.reason.clone().unwrap_or_else(|| "禁止語".into());
                    let message = if denied.word == *candidate {
                        format!("{text}: {reason}")
                    } else {
                        format!("{text}: 禁止語 {} の異表記。{reason}", denied.word)
                    };
                    return Verdict::Report {
                        rule: Rule::DeniedWord,
                        severity: self.config.rules.severity(Rule::DeniedWord, denied.severity),
                        message,
                        suggestions: denied.suggest.iter().cloned().collect(),
                    };
                }
            }
        }

        // 2. 避ける同義語。動詞の同義語は、動詞の置き場所(関数の先頭語)でだけ検査する。
        // ドメイン辞書に登録した語は、標準辞書の避ける同義語に当たっても許す
        let in_domain = candidates.iter().any(|candidate| {
            self.dictionary
                .allowed_words
                .get(candidate)
                .is_some_and(|entry| entry.layer == Layer::Domain)
        });
        for candidate in lookups {
            if let Some(avoid) = self.dictionary.avoided_words.get(candidate)
                && !(in_domain && avoid.layer != Layer::Domain)
            {
                let verb_like = avoid.canonical_pos.iter().any(|pos| pos == "verb" || pos == "prefix");
                if !verb_like || (kind == Kind::Function && position.is_first) {
                    return Verdict::Report {
                        rule: Rule::AvoidedWord,
                        severity: self.config.rules.severity(Rule::AvoidedWord, avoid.severity),
                        message: format!("{text} → {} を使う", avoid.canonical_word),
                        suggestions: vec![avoid.canonical_word.clone()],
                    };
                }
            }
        }

        // 3. 許可層。-er・-ers を外して引いた動作主の名詞(getter → get、parser → parse)は名詞とする
        for candidate in &candidates {
            if let Some(allowed) = self.dictionary.allowed_words.get(candidate) {
                let pos = if is_agent_noun(text, candidate) {
                    vec!["noun".to_string()]
                } else {
                    allowed.pos.clone()
                };
                return Verdict::Allowed { pos };
            }
        }

        // 4. 連結語
        // english 層の短い語(er・sh・uni など)は部品にしない(matcher を match / er に分けない)
        let is_word = |part: &str| {
            lemma_candidates(part, &self.dictionary).iter().any(|candidate| {
                self.dictionary
                    .allowed_words
                    .get(candidate)
                    .is_some_and(|entry| !entry.layer.is_general() || candidate.len() >= 4)
            })
        };
        if let Some(parts) = decompose_compound(text, is_word) {
            if self.config.allow_compound_words {
                let last_part = parts.last().map(String::as_str).unwrap_or(text);
                let pos = lemma_candidates(last_part, &self.dictionary)
                    .iter()
                    .find_map(|candidate| self.dictionary.allowed_words.get(candidate))
                    .map(|entry| entry.pos.clone())
                    .unwrap_or_default();
                return Verdict::Allowed { pos };
            }
            let joined = parts.join("_");
            return Verdict::Report {
                rule: Rule::CompoundWord,
                severity: self.severity(Rule::CompoundWord),
                message: format!("{text}: 連結語。区切って書く({})", parts.join(" / ")),
                suggestions: vec![joined],
            };
        }

        // 5. 未知語
        Verdict::Report {
            rule: Rule::UnknownWord,
            severity: self.severity(Rule::UnknownWord),
            message: format!("{text}: 未知語"),
            suggestions: vec![],
        }
    }

    /// 品詞の検査。関数名の先頭語(規則 function-first-word-part-of-speech)と、
    /// 型・値・定数の名前の末尾語(規則 type- / value- / constant-last-word-part-of-speech)。
    fn check_part_of_speech(
        &self,
        word: &Word,
        pos: &[String],
        kind: Kind,
        position: WordPosition,
        words: &[Word],
        naming: &Naming,
    ) -> Option<WordFinding> {
        // 品詞が分からない語(ignore-words・1文字の許可語)は検査しない
        if pos.is_empty() {
            return None;
        }
        let place = if words.len() == 1 { "名前" } else { "名前の末尾" };
        let (rule, allowed_pos, place) = match kind {
            Kind::Function if position.is_first => (
                Rule::FunctionFirstWordPartOfSpeech,
                &naming.function_head,
                "関数名の先頭",
            ),
            Kind::Type if position.is_last => (Rule::TypeLastWordPartOfSpeech, &naming.type_ending, place),
            Kind::Value if position.is_last => (Rule::ValueLastWordPartOfSpeech, &naming.value_ending, place),
            Kind::Constant if position.is_last => (Rule::ConstantLastWordPartOfSpeech, &naming.constant_ending, place),
            _ => return None,
        };
        let severity = self.severity(rule);
        if pos.iter().any(|p| allowed_pos.contains(p)) {
            return None;
        }
        // 値・定数の名前の末尾が型名の最後の語なら、その分野の名詞として使っている(notify: Notify)
        if matches!(kind, Kind::Value | Kind::Constant) && self.is_type_word(&word.text) {
            return None;
        }
        // to の後ろの動詞は不定詞で、目的を表す(valueToFind、items_to_remove)
        if matches!(kind, Kind::Value | Kind::Constant)
            && words.len() > 1
            && words[words.len() - 2].text == "to"
            && pos.iter().any(|p| p == "verb")
        {
            return None;
        }
        Some(WordFinding::new(
            word,
            rule,
            severity,
            format!("{}: {place}は{}にする", word.text, pos_labels(allowed_pos)),
            vec![],
        ))
    }

    /// 真偽値の名前で、is・has の後ろの動詞の原形を報告する(規則 value- / constant-last-word-part-of-speech)。
    /// `isTableExist` は英語では `tableExists` か `hasTable` と書く。分詞(isEnabled、isLoading、hasChanged)、
    /// 名詞・形容詞を兼ねる語(isOpen、isEmpty)、can・should の後ろの動詞(shouldRetry)は報告しない
    fn check_verb_after_auxiliary(
        &self,
        word: &Word,
        pos: &[String],
        kind: Kind,
        prefix: &Word,
        naming: &Naming,
    ) -> Option<WordFinding> {
        if !AUXILIARY_PREFIXES.contains(&prefix.text.as_str()) || !is_bare_infinitive(&word.text, pos) {
            return None;
        }
        let (rule, allowed_pos) = match kind {
            Kind::Value => (Rule::ValueLastWordPartOfSpeech, &naming.value_ending),
            Kind::Constant => (Rule::ConstantLastWordPartOfSpeech, &naming.constant_ending),
            _ => return None,
        };
        // 設定で動詞を認めたとき(allow に verb)と、型名の最後の語(名詞として使っている)は報告しない
        if pos.iter().any(|p| allowed_pos.contains(p)) || self.is_type_word(&word.text) {
            return None;
        }
        Some(WordFinding::new(
            word,
            rule,
            self.severity(rule),
            format!(
                "{}: {} の後ろに動詞の原形を置かない。分詞・形容詞・名詞にする",
                word.text, prefix.text
            ),
            vec![],
        ))
    }

    /// リポジトリの型名の最後の語か(原形にした形も見る)
    fn is_type_word(&self, text: &str) -> bool {
        lemma_candidates(text, &self.dictionary)
            .iter()
            .any(|candidate| self.type_words.contains(candidate))
    }
}

/// 語から -er・-ers を外した形(と、その e を足した形・重ねた子音を除いた形)で辞書を引いたか
/// (getters → get、parser → parse、matcher → match)。外した形は動作主の名詞になる
fn is_agent_noun(text: &str, candidate: &str) -> bool {
    let stem = text.strip_suffix("ers").or_else(|| text.strip_suffix("er"));
    stem.is_some_and(|stem| candidate.len() <= stem.len() + 1 && !candidate.ends_with("er"))
}

/// 後ろに動詞の原形を置けない述語接頭辞(be 動詞と have)。can・should の後ろは動詞の原形が正しい
const AUXILIARY_PREFIXES: [&str; 2] = ["is", "has"];

/// 不規則な過去分詞(isHidden、hasBeen)。-ed で終わらないので、語形から分詞と分からない。
/// 原形と同じ形の語(read・set・cut)も、分詞として読めるので含める(isRead、isSet)
const IRREGULAR_PAST_PARTICIPLES: &str = "\
bet broadcast burst cast cost cut forecast hit hurt input let output put read rerun reset run set shed shut \
split spread thrust upset arisen awoken been beaten become begun bent bitten bled blown borne bought bound \
bred broken brought built burnt caught chosen clung come crept dealt done drawn driven drunk dug eaten fallen \
fed felt fled flown flung forbidden forgiven forgotten fought found frozen given gone got gotten grown had \
heard held hidden hung kept knelt known laid lain led left lent lit lost made meant met mistaken outgrown \
overcome overridden overrun overtaken overthrown overwritten paid proven quit rebuilt redone rewritten rid \
ridden risen rung said sat seen sent sewn shaken shone shot shown shrunk slain slept slid slung sold sought \
spent spoken spun sprung stolen stood struck strung stuck stung sung sunk swept sworn swollen swum swung taken \
taught thought thrown told torn trodden understood undone unwound wed wept woken won worn wound woven written";

/// 名詞・形容詞を兼ねない動詞の原形か(exist、teleport)。-ed・-ing で終わる語(enabled、loading、vectored)と
/// 不規則な過去分詞(hidden)は分詞として除く。語幹が2文字以下の語(need、feed)は原形とみなす。
/// 三人称単数の -s(exists)は原形と同じく扱う
fn is_bare_infinitive(text: &str, pos: &[String]) -> bool {
    if pos.is_empty()
        || !pos.iter().all(|p| p == "verb")
        || IRREGULAR_PAST_PARTICIPLES
            .split_whitespace()
            .any(|participle| participle == text)
    {
        return false;
    }
    let participle = ["ed", "ing"]
        .iter()
        .any(|suffix| text.strip_suffix(suffix).is_some_and(|stem| stem.len() >= 3));
    !participle
}

/// 品詞の規則が認める品詞(言語の慣習を設定で上書きしたもの)
struct Naming {
    function_head: Vec<String>,
    function_head_words: &'static [&'static str],
    standard_terms: &'static [(&'static str, &'static [&'static str])],
    type_ending: Vec<String>,
    value_ending: Vec<String>,
    constant_ending: Vec<String>,
}

/// 真偽を問う述語接頭辞(is / has / can / should)か。前置詞を兼ねる変換の接頭辞
/// (to / from / as / into / with)と、形容詞を兼ねる pre は含めない
fn is_predicate_prefix(pos: &[String]) -> bool {
    let has_pos = |name: &str| pos.iter().any(|part| part == name);
    has_pos("prefix") && !has_pos("preposition") && !has_pos("adjective")
}

/// 品詞の一覧を報告の文にする(動詞・名詞)
fn pos_labels(pos: &[String]) -> String {
    pos.iter()
        .map(|p| match p.as_str() {
            "verb" => "動詞",
            "prefix" => "述語接頭辞(is / has / to / from など)",
            "noun" => "名詞",
            "adjective" => "形容詞",
            "adverb" => "副詞",
            "preposition" => "前置詞",
            "determiner" => "限定詞",
            "conjunction" => "接続詞",
            "pronoun" => "代名詞",
            "interjection" => "間投詞",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("・")
}

#[derive(Debug, Clone, Copy)]
struct WordPosition {
    is_first: bool,
    is_last: bool,
}

/// 識別子の中の1語についての報告
struct WordFinding {
    start: usize,
    end: usize,
    word: String,
    /// 抑止コメントとの照合用(現状は word と同じ)
    lemma: String,
    rule: Rule,
    severity: Severity,
    message: String,
    suggestions: Vec<String>,
}

impl WordFinding {
    fn new(word: &Word, rule: Rule, severity: Severity, message: String, suggestions: Vec<String>) -> WordFinding {
        WordFinding {
            start: word.start,
            end: word.end,
            word: word.text.clone(),
            lemma: word.text.clone(),
            rule,
            severity,
            message,
            suggestions,
        }
    }
}

/// 語順の検査(規則 function-noun-verb-order)。関数名が名詞で始まり、2語目以降に動詞があれば報告する
/// (user_delete → delete_user)。先頭語が動詞・述語接頭辞を兼ねる語、後ろの語が名詞を兼ねる語
/// (start・cache など)は報告しない。
fn check_noun_verb_order(
    identifier: &str,
    words: &[Word],
    verdicts: &[Verdict],
    severity: Severity,
) -> Option<WordFinding> {
    let pos_of = |index: usize| match &verdicts[index] {
        Verdict::Allowed { pos } => Some(pos.as_slice()),
        Verdict::Report { .. } => None,
    };
    let head = pos_of(0)?;
    let noun_head = head.iter().any(|p| p == "noun") && !head.iter().any(|p| p == "verb" || p == "prefix");
    if !noun_head {
        return None;
    }
    // to の後ろの動詞は不定詞(worker_to_notify)なので数えない
    let verb_index = (1..words.len()).find(|&index| {
        words[index - 1].text != "to"
            && pos_of(index).is_some_and(|pos| !pos.is_empty() && pos.iter().all(|p| p == "verb"))
    })?;
    let verb = &words[verb_index];
    let reordered: Vec<&str> = std::iter::once(verb.text.as_str())
        .chain(
            words
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != verb_index)
                .map(|(_, word)| word.text.as_str()),
        )
        .collect();
    let suggestion = if identifier.contains('_') || !identifier.bytes().any(|b| b.is_ascii_uppercase()) {
        reordered.join("_")
    } else {
        // camelCase は先頭語を小文字、以降を頭文字だけ大文字にする
        reordered
            .iter()
            .enumerate()
            .map(|(index, word)| {
                if index == 0 {
                    word.to_string()
                } else {
                    let mut chars = word.chars();
                    chars
                        .next()
                        .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                        .unwrap_or_default()
                }
            })
            .collect()
    };
    Some(WordFinding::new(
        verb,
        Rule::FunctionNounVerbOrder,
        severity,
        format!("{}: 動詞を関数名の先頭に置く({suggestion})", verb.text),
        vec![suggestion],
    ))
}

/// 原形の候補。語そのもの、forms に登録した原形、規則変化(-s / -es / -ies / -ed / -ing)と
/// 動作主の名詞(-er / -ers。matcher → match、parser → parse)を外した形の順。
pub fn lemma_candidates(text: &str, dictionary: &Dictionary) -> Vec<String> {
    let mut candidates = vec![text.to_string()];
    let mut add_candidate = |candidate: String| {
        if candidate.len() >= 2 && !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    };
    if let Some(allowed) = dictionary.allowed_words.get(text) {
        add_candidate(allowed.lemma.clone());
    }
    if let Some(stem) = text.strip_suffix("ies") {
        add_candidate(format!("{stem}y"));
    }
    if let Some(stem) = text.strip_suffix("es") {
        add_candidate(stem.to_string());
    }
    if let Some(stem) = text.strip_suffix('s')
        && !text.ends_with("ss")
    {
        add_candidate(stem.to_string());
    }
    for suffix in ["ed", "ing", "er", "ers"] {
        // -er は語幹が4文字以上のときだけ(user → us、iter → it としない)
        let min_stem = if suffix.starts_with("er") { 4 } else { 1 };
        if let Some(stem) = text.strip_suffix(suffix).filter(|stem| stem.len() >= min_stem) {
            add_candidate(stem.to_string());
            // 母音の無い語幹には e を補わない(pred → pre としない)
            if stem.contains(['a', 'e', 'i', 'o', 'u', 'y']) {
                add_candidate(format!("{stem}e"));
            }
            // stopped → stop
            let bytes = stem.as_bytes();
            if bytes.len() >= 2 && bytes[bytes.len() - 1] == bytes[bytes.len() - 2] {
                add_candidate(stem[..stem.len() - 1].to_string());
            }
            // copied → copy
            if let Some(inner) = stem.strip_suffix('i') {
                add_candidate(format!("{inner}y"));
            }
        }
    }
    candidates
}

/// 行の開始バイト位置
fn line_starts(source: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(source.match_indices('\n').map(|(index, _)| index + 1))
        .collect()
}

fn location(source: &str, line_starts: &[usize], start_byte: usize, end_byte: usize) -> Location {
    let row = line_starts
        .partition_point(|&start| start <= start_byte)
        .saturating_sub(1);
    let line_start = line_starts[row];
    let column = source[line_start..start_byte].chars().count() + 1;
    Location {
        line: row + 1,
        column,
        end_column: column + source[start_byte..end_byte].chars().count(),
        start_byte,
        end_byte,
    }
}

/// 抑止コメントの次の行(0 始まり)→ 抑止する語(空なら全て)
fn disabled_lines(source: &str, line_comment: &str) -> HashMap<usize, Vec<String>> {
    let mut disabled = HashMap::new();
    for (row, line) in source.lines().enumerate() {
        let Some(comment_at) = line.find(line_comment) else {
            continue;
        };
        let comment = line[comment_at + line_comment.len()..].trim();
        if let Some(rest) = comment.strip_prefix(DISABLE_NEXT_LINE) {
            let words = rest
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|word| !word.is_empty())
                .map(|word| word.to_ascii_lowercase())
                .collect();
            disabled.insert(row + 1, words);
        }
    }
    disabled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Layer;
    use crate::dict::DictFile;

    fn linter(config: Config) -> Linter {
        let domain = DictFile::parse(
            "domain",
            r#"
version = 1
layer = "domain"
[[terms]]
word = "order"
pos = "noun"
description = "注文"
forms = ["orders"]
"#,
        )
        .unwrap();
        let dictionary = Dictionary::load(&config.builtin_dictionaries.clone(), Some(&domain)).unwrap();
        Linter::new(config, dictionary)
    }

    fn check(source: &str) -> Vec<(String, Rule, Severity)> {
        linter(Config::default())
            .check_source(Language::Rust, source)
            .unwrap()
            .into_iter()
            .map(|finding| (finding.word, finding.rule, finding.severity))
            .collect()
    }

    #[test]
    fn clean_code_has_no_findings() {
        assert_eq!(check("fn get_order(order_id: u64) -> u64 { order_id }"), vec![]);
        assert_eq!(check("fn is_empty() -> bool { true }"), vec![]);
        assert_eq!(check("const MAX_RETRY_COUNT: u32 = 3;"), vec![]);
    }

    #[test]
    fn domain_terms_override_builtin_avoided_words() {
        let words = |terms: &str| {
            let domain = DictFile::parse("domain", &format!("version = 1\nlayer = \"domain\"\n{terms}")).unwrap();
            let config = Config::default();
            let dictionary = Dictionary::load(&config.builtin_dictionaries.clone(), Some(&domain)).unwrap();
            Linter::new(config, dictionary)
                .check_source(
                    Language::Rust,
                    "fn check_order(dir: u8, manager: u8) {}\nstruct OrderManager;",
                )
                .unwrap()
                .into_iter()
                .map(|finding| finding.word)
                .collect::<Vec<_>>()
        };
        assert_eq!(words(""), ["check", "dir", "manager"]);
        let check = "[[terms]]\nword = \"check\"\npos = \"verb\"\n";
        assert_eq!(words(check), ["dir", "manager"]);
        // ドメイン辞書に自分で書いた避ける同義語は、登録した語でも報告する
        let inspect_dictionary = "[[terms]]\nword = \"inspect\"\npos = \"verb\"\navoid = [\"check\"]\n";
        assert_eq!(
            words(&format!("{check}{inspect_dictionary}")),
            ["check", "dir", "manager"]
        );
        // 禁止語は、登録しても報告する
        assert_eq!(
            words("[[terms]]\nword = \"manager\"\npos = \"noun\"\n"),
            ["check", "dir", "manager"]
        );
    }

    #[test]
    fn reports_spec_examples() {
        assert_eq!(
            check("fn get_order_info() {}"),
            vec![("info".into(), Rule::DeniedWord, Severity::Warning)]
        );
        assert_eq!(
            check("fn retrieve_orders() {}"),
            vec![("retrieve".into(), Rule::AvoidedWord, Severity::Warning)]
        );
        assert_eq!(
            check("struct OrderMgr;"),
            vec![("mgr".into(), Rule::DeniedWord, Severity::Warning)]
        );
        assert_eq!(
            check("struct ShukkaDate;"),
            vec![("shukka".into(), Rule::UnknownWord, Severity::Warning)]
        );
    }

    #[test]
    fn predicate_names_end_freely() {
        // is・has・can・should で始まる値・定数は真偽値の名前で、末尾語の品詞を問わない
        assert_eq!(
            check("fn run() { let is_active = true; let has_expired = false; }"),
            vec![]
        );
        assert_eq!(check("const SHOULD_RETRY: bool = true;"), vec![]);
        assert_eq!(
            check("fn run() { let active = true; }"),
            vec![("active".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)]
        );
        // 前置詞を兼ねる変換の接頭辞(to / from / as / into / with)では緩めない
        assert_eq!(
            check("fn run() { let with_active = true; }"),
            vec![("active".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)]
        );
    }

    #[test]
    fn verb_after_is_or_has_is_reported() {
        // is・has の後ろの動詞の原形は英語の誤り(tableExists か hasTable と書く)
        assert_eq!(
            check("fn run() { let is_table_exist = true; let has_table_exists = true; }"),
            vec![
                ("exist".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info),
                ("exists".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)
            ]
        );
        assert_eq!(
            check("const IS_TABLE_EXIST: bool = true;"),
            vec![("exist".into(), Rule::ConstantLastWordPartOfSpeech, Severity::Info)]
        );
        // 分詞(stopped・copied・changed・hidden)と、can・should の後ろの動詞の原形は報告しない
        assert_eq!(
            check(
                "fn run() { let is_stopped = true; let is_copied = true; let has_changed = true; \
                 let is_hidden = true; let should_exist = true; let can_exist = true; }"
            ),
            vec![]
        );
    }

    #[test]
    fn verb_after_is_follows_allowed_parts_of_speech() {
        // 値の名前の末尾に動詞を認める設定なら、is の後ろの動詞も報告しない
        let config =
            Config::from_toml("[rules.value-last-word-part-of-speech]\nallow = [\"noun\", \"verb\"]\n").unwrap();
        let findings = linter(config)
            .check_source(Language::Rust, "fn run() { let is_table_exist = true; }")
            .unwrap();
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn agent_nouns_are_nouns() {
        // -er・-ers を外して動詞を引いた語(deserializer → deserialize、getters → get)は名詞として扱う
        assert_eq!(
            check("struct PathDeserializer; fn run() { let order_getters = 1; let tokenizer = 2; }"),
            vec![]
        );
        // 動詞のままの語(deserialize)は今までどおり報告する
        assert_eq!(
            check("fn run() { let order_deserialize = 1; }"),
            vec![("deserialize".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)]
        );
    }

    fn findings_in_python(source: &str) -> Vec<(String, String, Rule)> {
        linter(Config::default())
            .check_source(Language::Python, source)
            .unwrap()
            .into_iter()
            .map(|finding| (finding.identifier, finding.word, finding.rule))
            .collect()
    }

    #[test]
    fn follows_python_conventions() {
        assert_eq!(
            findings_in_python("def get_order(order_id):\n    return order_id\n"),
            vec![]
        );
        // 同じ有効範囲で代入し直した名前は1度だけ報告する
        assert_eq!(
            findings_in_python("order_info = 1\norder_info = 2\n\ndef run():\n    order_info = 3\n"),
            vec![
                ("order_info".into(), "info".into(), Rule::DeniedWord),
                ("order_info".into(), "info".into(), Rule::DeniedWord)
            ]
        );
        // 行コメントは # で書く
        assert_eq!(
            findings_in_python("# yogolint-disable-next-line info\norder_info = 1\n"),
            vec![]
        );
        // 関数名は動詞で始める。テスト関数と route の関数は品詞の位置を検査しない
        assert_eq!(
            findings_in_python(
                "def user_name():\n    pass\n\ndef test_user_name():\n    pass\n\n\
                 @app.route(\"/\")\ndef order_page():\n    pass\n\ndef main():\n    pass\n"
            ),
            vec![("user_name".into(), "user".into(), Rule::FunctionFirstWordPartOfSpeech)]
        );
    }

    fn findings_in_java(source: &str) -> Vec<(String, String, Rule)> {
        linter(Config::default())
            .check_source(Language::Java, source)
            .unwrap()
            .into_iter()
            .map(|finding| (finding.identifier, finding.word, finding.rule))
            .collect()
    }

    #[test]
    fn follows_java_conventions() {
        // 属性を返すメソッドは名詞で書き(size()・name())、静的ファクトリは前置詞で書く(of)
        assert_eq!(
            findings_in_java(
                "class Order { String userName() { return \"\"; } static Order of(int count) { return null; } }"
            ),
            vec![]
        );
        // JDK の用語(next、incrementAndGet)と、形容詞で書くインタフェース(Comparable)
        assert_eq!(
            findings_in_java("interface Readable { int incrementAndGet(); } class Cursor { int next; }"),
            vec![]
        );
        // 注釈の型は動詞・前置詞で書く(@Override・@Since)。テスト名の先頭の handles は文の動詞
        assert_eq!(
            findings_in_java(
                "@interface ExcludeField {} @interface Since {} \
                 class OrderTest { @Test void handlesEmptyOrder() {} void handleOrder() {} }"
            ),
            vec![("handleOrder".into(), "handle".into(), Rule::DeniedWord)]
        );
    }

    #[test]
    fn verbs_after_to_are_purposes() {
        // to の後ろの動詞は目的を表す(orders_to_remove、valueToFind)
        assert_eq!(check("fn run() { let orders_to_remove = 1; }"), vec![]);
        assert_eq!(
            check("fn run() { let order_remove = 1; }"),
            vec![("remove".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)]
        );
    }

    #[test]
    fn sub_is_reported_only_as_last_word() {
        // 接頭辞の sub(sub_tree)は報告せず、名前の最後の語の sub(sub・order_sub)だけを略語として報告する
        assert_eq!(check("fn run() { let sub_tree = 1; }"), vec![]);
        assert_eq!(
            check("fn run() { let sub = 1; let order_sub = 2; }"),
            vec![
                ("sub".into(), Rule::DeniedWord, Severity::Info),
                ("sub".into(), Rule::DeniedWord, Severity::Info)
            ]
        );
    }

    #[test]
    fn deny_position_and_kinds() {
        // manager は型名の末尾だけ
        assert_eq!(
            check("struct OrderManager;"),
            vec![("manager".into(), Rule::DeniedWord, Severity::Warning)]
        );
        assert_eq!(
            check("fn get_manager_order() {}")
                .iter()
                .filter(|f| f.1 == Rule::DeniedWord)
                .count(),
            0
        );
    }

    #[test]
    fn patterns_compound_and_short_words() {
        assert_eq!(
            check("fn load() { let order1 = 0; }"),
            vec![("order1".into(), Rule::DeniedPattern, Severity::Error)]
        );
        assert_eq!(
            check("fn savefile() {}"),
            vec![("savefile".into(), Rule::CompoundWord, Severity::Warning)]
        );
        // pre と vs は許すが、連結語の部品にはしない
        assert_eq!(check("fn pre_load(order_vs_stock: u8) {}"), vec![]);
        assert_eq!(
            check("fn load() { let pre_order_consumed = 0; }"),
            vec![("consumed".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)]
        );
        assert_eq!(
            check("fn load(preload: u8, pred: u8) {}"),
            vec![
                ("preload".into(), Rule::UnknownWord, Severity::Warning),
                ("pred".into(), Rule::UnknownWord, Severity::Warning)
            ]
        );
        assert_eq!(check("fn load() { let i = 0; }"), vec![]);
        assert_eq!(
            check("fn load(q: u8) {}"),
            vec![("q".into(), Rule::ShortWord, Severity::Warning)]
        );
    }

    #[test]
    fn verb_synonyms_only_apply_to_function_heads() {
        // new は create の同義語だが、形容詞として使う変数名では報告しない
        assert_eq!(check("fn load() { let new_order = 0; }"), vec![]);
        assert_eq!(
            check("fn make_order() {}"),
            vec![("make".into(), Rule::AvoidedWord, Severity::Warning)]
        );
        // 略語の展開は位置を問わない
        assert_eq!(
            check("fn load() { let order_cnt = 0; }"),
            vec![("cnt".into(), Rule::AvoidedWord, Severity::Info)]
        );
    }

    #[test]
    fn part_of_speech_rules() {
        // Rust では関数名の先頭語の品詞を問わない(getter の in_bounds、コンビネータの and_then)
        assert_eq!(check("fn only_price() {}\nfn in_bounds() {}\nfn and_then() {}"), vec![]);
        let strict_config =
            Config::from_toml("[rules.function-first-word-part-of-speech]\nallow = [\"verb\", \"prefix\"]").unwrap();
        assert_eq!(
            linter(strict_config)
                .check_source(Language::Rust, "fn only_price() {}")
                .unwrap()
                .into_iter()
                .map(|finding| (finding.word, finding.rule))
                .collect::<Vec<_>>(),
            [("only".to_string(), Rule::FunctionFirstWordPartOfSpeech)]
        );
        assert_eq!(
            check("struct OrderEmpty;"),
            vec![("empty".into(), Rule::TypeLastWordPartOfSpeech, Severity::Info)]
        );
    }

    #[test]
    fn inflections_and_forms() {
        assert_eq!(check("fn load() { let orders = 0; let updated_values = 0; }"), vec![]);
    }

    #[test]
    fn allowed_words_are_not_matched_by_their_stems() {
        // args → arg(避ける同義語)、string → str(禁止語)と原形化しない
        assert_eq!(check("fn load(args: u8, string_value: u8) {}"), vec![]);
        // 語そのものが許可層に無ければ、原形化した形で引く
        assert_eq!(
            check("fn load() { let order_cnts = 0; }"),
            vec![("cnts".into(), Rule::AvoidedWord, Severity::Info)]
        );
    }

    #[test]
    fn rust_naming_conventions() {
        // getter(C-GETTER)とコンストラクタ new・empty
        assert_eq!(
            check("impl Order { fn new() {} fn price(&self) {} fn empty() {} }"),
            vec![]
        );
    }

    #[test]
    fn reports_noun_then_verb_order() {
        let findings = linter(Config::default())
            .check_source(Language::Rust, "fn user_delete(id: u64) {}\nfn configLoad() {}")
            .unwrap();
        let order: Vec<(String, Vec<String>)> = findings
            .into_iter()
            .filter(|finding| finding.rule == Rule::FunctionNounVerbOrder)
            .map(|finding| (finding.word, finding.suggestions))
            .collect();
        assert_eq!(
            order,
            [
                ("delete".to_string(), vec!["delete_user".to_string()]),
                ("load".to_string(), vec!["loadConfig".to_string()])
            ]
        );
        // 動詞で始まる名前、名詞を兼ねる語(start)、テスト関数は報告しない
        assert_eq!(check("fn delete_user() {}"), vec![]);
        assert_eq!(check("impl Order { fn line_start(&self) {} }"), vec![]);
        assert_eq!(check("#[test]\nfn user_delete() {}"), vec![]);
        // to の後ろは不定詞
        assert_eq!(check("fn order_to_load() {}"), vec![]);
    }

    #[test]
    fn value_names_may_end_with_prepositions() {
        assert_eq!(check("fn load(from: u8, to: u8) { let started_at = 0; }"), vec![]);
        // 型名は名詞で終える
        assert_eq!(
            check("struct OrderAt;"),
            vec![("at".into(), Rule::TypeLastWordPartOfSpeech, Severity::Info)]
        );
    }

    #[test]
    fn rule_severities_and_parts_of_speech_are_configurable() {
        let config = Config {
            rules: Config::from_toml(
                r#"
[rules]
function-noun-verb-order = "none"
unknown-word = "error"
[rules.function-first-word-part-of-speech]
allow = ["verb", "prefix"]
[rules.value-last-word-part-of-speech]
allow = ["noun"]
"#,
            )
            .unwrap()
            .rules,
            ..Config::default()
        };
        let findings: Vec<(String, Rule, Severity)> = linter(config)
            .check_source(
                Language::Rust,
                "fn user_delete() {}\nimpl Order { fn price(&self) {} }\nfn load(from: u8) { let shukka = 0; }",
            )
            .unwrap()
            .into_iter()
            .map(|finding| (finding.word, finding.rule, finding.severity))
            .collect();
        assert_eq!(
            findings,
            [
                (
                    "user".to_string(),
                    Rule::FunctionFirstWordPartOfSpeech,
                    Severity::Warning
                ),
                ("delete".to_string(), Rule::FunctionNounVerbOrder, Severity::None),
                (
                    "price".to_string(),
                    Rule::FunctionFirstWordPartOfSpeech,
                    Severity::Warning
                ),
                ("from".to_string(), Rule::ValueLastWordPartOfSpeech, Severity::Info),
                ("shukka".to_string(), Rule::UnknownWord, Severity::Error),
            ]
        );
    }

    #[test]
    fn short_words_are_checked_before_the_dictionary() {
        // a は辞書に冠詞として載るが、1文字の名前として報告する
        assert_eq!(
            check("fn load(a: u8, value_a: u8, i: u8) {}"),
            vec![
                ("a".into(), Rule::ShortWord, Severity::Warning),
                ("a".into(), Rule::ShortWord, Severity::Warning)
            ]
        );
        let config = Config {
            allow_single_letter: vec!["a".into()],
            ..Config::default()
        };
        assert!(
            linter(config)
                .check_source(Language::Rust, "fn load(a: u8) {}")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn short_names_used_nearby_are_allowed() {
        let short_words = |max_lines: usize, language: Language, source: &str| {
            let config = Config {
                short_name_max_lines: max_lines,
                ..Config::default()
            };
            linter(config)
                .check_source(language, source)
                .unwrap()
                .into_iter()
                .filter(|finding| finding.rule == Rule::ShortWord)
                .map(|finding| (finding.identifier, finding.location.line))
                .collect::<Vec<_>>()
        };
        let source =
            "fn load(a: u8) {\n    let b = 1;\n\n    use_value(b);\n    let c = 1;\n\n\n    use_value(c);\n}\n";
        // b は3行、c は4行。関数の引数 a は呼び出す側にも見えるので、範囲に関係なく報告する
        assert_eq!(
            short_words(3, Language::Rust, source),
            [("a".into(), 1), ("c".into(), 5)]
        );
        assert_eq!(short_words(4, Language::Rust, source), [("a".into(), 1)]);
        assert_eq!(
            short_words(0, Language::Rust, source),
            [("a".into(), 1), ("b".into(), 2), ("c".into(), 5)]
        );
        // 複数の語の中の1文字は、範囲が狭くても報告する
        assert_eq!(
            short_words(3, Language::Rust, "fn load() { let value_b = 1; }"),
            [("value_b".into(), 1)]
        );
    }

    #[test]
    fn rust_standard_terms_are_not_avoided() {
        // drop → remove、clone → copy などと言い換えない。変化形(dropping)も同じ
        assert_eq!(
            check(
                "fn drop_task() {}\nfn clone_order() {}\nfn acquire_order() {}\nfn release_order() {}\nfn dropping_order() {}"
            ),
            vec![]
        );
        assert_eq!(
            check("impl Order { fn store(&self) {} fn display_offset(&self) {} fn seek_order(&self) {} }"),
            vec![]
        );
        // 標準の用語でない同義語は今までどおり報告する
        assert_eq!(
            check("fn free_order() {}"),
            vec![("free".into(), Rule::AvoidedWord, Severity::Warning)]
        );
        // 動詞なので、名詞＋動詞の語順は報告する
        assert_eq!(
            check("fn user_drop() {}")
                .into_iter()
                .map(|finding| finding.1)
                .collect::<Vec<_>>(),
            [Rule::FunctionNounVerbOrder]
        );
    }

    #[test]
    fn english_layer_words_and_agent_nouns() {
        // 一般の英単語は未知語にしない。動作主の名詞(-er)は動詞から引く
        assert_eq!(
            check("struct HaystackMatcher;\nfn load(parsers: u8, runner: u8) {}"),
            vec![]
        );
        // 略語は英単語の一部から引かない(iter → it としない)
        assert_eq!(
            check("struct OrderIter;"),
            vec![("iter".into(), Rule::UnknownWord, Severity::Warning)]
        );
        // english 層の短い語で連結語に分けない
        assert_eq!(
            check("struct Sherlock;"),
            vec![("sherlock".into(), Rule::UnknownWord, Severity::Warning)]
        );
        // english 層にある語でも、複数形から禁止語を引く
        assert_eq!(
            check("struct OrderManagers;"),
            vec![("managers".into(), Rule::DeniedWord, Severity::Warning)]
        );
    }

    #[test]
    fn values_named_after_types_are_nouns() {
        // ready は形容詞だが、型 Ready の値の名前なら名詞として使っている(型名そのものは今までどおり報告する)
        assert_eq!(
            check("struct Ready;\nfn load(ready: Ready, order_ready: u8, valid: u8) {}"),
            vec![
                ("ready".into(), Rule::TypeLastWordPartOfSpeech, Severity::Info),
                ("valid".into(), Rule::ValueLastWordPartOfSpeech, Severity::Info)
            ]
        );
        // 型名そのものの末尾語は今までどおり検査する
        assert_eq!(
            check("struct OrderEmpty;\nfn load(empty: u8) {}"),
            vec![("empty".into(), Rule::TypeLastWordPartOfSpeech, Severity::Info)]
        );
        // 型名は、先に集めた他のソースの分も使う
        let mut linter = linter(Config::default());
        let types = linter.extract(Language::Rust, "struct Ready;").unwrap();
        linter.add_type_names(&types);
        let source = "fn load(ready: u8) {}";
        let extraction = linter.extract(Language::Rust, source).unwrap();
        assert!(linter.check_extraction(Language::Rust, source, &extraction).is_empty());
    }

    #[test]
    fn digit_technical_terms_are_not_sequence_numbers() {
        assert_eq!(
            check("struct StaticAtomicU64;\nfn load(rgb8: u8, value_f32: f32, base64_text: u8) {}"),
            vec![]
        );
        // 製品名・規格名と版が一続きの名前も連番ではない
        assert_eq!(
            check("struct Ipv6Address;\nfn load(junit3: u8, http2: u8, is_ipv4: u8, html5: u8) {}"),
            vec![]
        );
        // 辞書の語に含まれない数字は今までどおり連番とみなす。html2・json2 は製品名ではない
        assert_eq!(
            check("fn load(order2: u8, html2: u8, json2: u8) {}"),
            vec![
                ("order2".into(), Rule::DeniedPattern, Severity::Error),
                ("html2".into(), Rule::DeniedPattern, Severity::Error),
                ("json2".into(), Rule::DeniedPattern, Severity::Error),
            ]
        );
    }

    #[test]
    fn versions_and_issue_numbers_are_not_sequence_numbers() {
        // 標準辞書の版の語(java・py・since・v)の後ろの数字は版
        assert_eq!(
            check(
                "enum JavaVersion { Java9 }\nconst JAVA_9: u8 = 9;\nconst PY36: u8 = 36;\n\
                 struct DeprecatedSince20;\nstruct ResponseV2;\nfn load(order_v2: u8) {}"
            ),
            vec![]
        );
        // v だけの名前、課題の接頭辞を辞書に書いていない名前は今までどおり連番
        assert_eq!(
            check("fn load(v2: u8, lang100: u8) {}"),
            vec![
                ("v2".into(), Rule::DeniedPattern, Severity::Error),
                ("lang100".into(), Rule::DeniedPattern, Severity::Error),
            ]
        );
        // 課題の接頭辞はドメイン辞書の issue に書く
        let domain = DictFile::parse(
            "domain",
            "version = 1\nlayer = \"domain\"\n[numbers]\nissue = [\"lang\", \"jira\"]\n",
        )
        .unwrap();
        let config = Config::default();
        let dictionary = Dictionary::load(&config.builtin_dictionaries.clone(), Some(&domain)).unwrap();
        let findings: Vec<(String, Rule)> = Linter::new(config, dictionary)
            .check_source(
                Language::Rust,
                "#[test]\nfn test_lang100() {}\nfn load(lang_831: u8, jira567: u8, lang: u8) {}",
            )
            .unwrap()
            .into_iter()
            .map(|finding| (finding.word, finding.rule))
            .collect();
        // 数字の付かない lang は普通の語として判定する
        assert_eq!(findings, [("lang".to_string(), Rule::UnknownWord)]);
    }

    #[test]
    fn context_words_are_denied_only_when_configured() {
        // flag は文脈で意味が変わる禁止語なので、既定では禁止しない(CLI・OS のフラグ)
        assert_eq!(check("fn load(flag: u8, flags: u8) {}"), vec![]);
        let config = Config::from_toml("[rules.denied-word]\ncontext-words = [\"flag\"]").unwrap();
        let findings: Vec<(String, Rule)> = linter(config)
            .check_source(Language::Rust, "fn load(flag: u8, flags: u8) {}")
            .unwrap()
            .into_iter()
            .map(|finding| (finding.word, finding.rule))
            .collect();
        assert_eq!(
            findings,
            [
                ("flag".to_string(), Rule::DeniedWord),
                ("flags".to_string(), Rule::DeniedWord)
            ]
        );
    }

    #[test]
    fn test_functions_skip_part_of_speech() {
        assert_eq!(check("#[test]\nfn only_price() {}"), vec![]);
        // 未知語は検査する
        assert_eq!(
            check("#[test]\nfn load_shukka() {}"),
            vec![("shukka".into(), Rule::UnknownWord, Severity::Warning)]
        );
    }

    #[test]
    fn trait_implementations_are_not_checked() {
        assert_eq!(
            check("impl Iterator for Order { type Item = u8; fn next(&mut self) -> Option<u8> { None } }"),
            vec![]
        );
    }

    #[test]
    fn disable_comment_and_ignore_words() {
        assert_eq!(check("// yogolint-disable-next-line mgr\nstruct OrderMgr;"), vec![]);
        assert_eq!(check("// yogolint-disable-next-line\nstruct OrderMgr;"), vec![]);
        let config = Config {
            ignore_words: vec!["shukka".into()],
            ..Config::default()
        };
        let findings = linter(config)
            .check_source(Language::Rust, "struct ShukkaDate;")
            .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn non_ascii_identifiers_are_reported_without_splitting() {
        assert_eq!(
            check("fn load() { let 注文 = 0; }"),
            vec![("注文".into(), Rule::NonAsciiIdentifier, Severity::Info)]
        );
    }

    #[test]
    fn location_is_word_range() {
        let findings = linter(Config::default())
            .check_source(Language::Rust, "\nstruct OrderMgr;")
            .unwrap();
        let location = findings[0].location;
        assert_eq!((location.line, location.column), (2, 13));
        assert_eq!(location.end_byte - location.start_byte, 3);
    }

    #[test]
    fn crlf_line_endings() {
        // Windows の改行(CRLF)でも、行・列と抑止コメントが LF と同じに働く
        let findings = linter(Config::default())
            .check_source(
                Language::Rust,
                "// yogolint-disable-next-line mgr\r\nstruct OrderMgr;\r\n\r\nstruct UserMgr;\r\n",
            )
            .unwrap();
        let reported: Vec<_> = findings
            .iter()
            .map(|finding| {
                (
                    finding.identifier.as_str(),
                    finding.location.line,
                    finding.location.column,
                )
            })
            .collect();
        assert!(reported.contains(&("UserMgr", 4, 12)), "{reported:?}");
        assert!(
            !reported.iter().any(|(identifier, ..)| *identifier == "OrderMgr"),
            "{reported:?}"
        );
    }

    #[test]
    fn builtin_layers_can_be_disabled() {
        let config = Config {
            builtin_dictionaries: vec![Layer::Verbs, Layer::Nouns, Layer::Abbrev],
            ..Config::default()
        };
        let findings = linter(config).check_source(Language::Rust, "struct OrderMgr;").unwrap();
        assert_eq!(findings[0].rule, Rule::UnknownWord);
    }
}
