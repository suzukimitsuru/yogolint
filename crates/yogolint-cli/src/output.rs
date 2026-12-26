//! 報告の整形(text・JSON)。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;
use yogolint_core::{Finding, Rule, Severity};

#[derive(Serialize)]
pub struct FileFinding {
    #[serde(serialize_with = "serialize_path")]
    pub path: PathBuf,
    #[serde(flatten)]
    pub finding: Finding,
}

/// 報告に出すパス。OS によらず区切りを `/` にそろえ、baseline・SARIF・CI の出力を同じにする
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    if std::path::MAIN_SEPARATOR == '\\' {
        text.replace('\\', "/")
    } else {
        text
    }
}

fn serialize_path<S: serde::Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&display_path(path))
}

#[derive(Serialize)]
pub struct Summary {
    pub files: usize,
    pub errors: usize,
    pub warnings: usize,
    // 重大度 info の件数。JSON の出力の項目名
    // yogolint-disable-next-line infos
    pub infos: usize,
    /// ベースラインに記録してあるので除いた件数
    pub baselined: usize,
    /// ベースラインに記録してあるが、もう報告されない件数(`yogolint baseline --prune` で除ける)
    pub stale_baseline: usize,
}

impl Summary {
    pub fn new(findings: &[FileFinding], files: usize) -> Summary {
        let count = |severity| {
            findings
                .iter()
                .filter(|finding| finding.finding.severity == severity)
                .count()
        };
        Summary {
            files,
            errors: count(Severity::Error),
            warnings: count(Severity::Warning),
            infos: count(Severity::Info),
            baselined: 0,
            stale_baseline: 0,
        }
    }
}

pub fn print_text(findings: &[FileFinding], summary: &Summary) {
    let rows: Vec<(String, &FileFinding)> = findings
        .iter()
        .map(|file_finding| {
            let location = file_finding.finding.location;
            (
                format!(
                    "{}:{}:{}",
                    display_path(&file_finding.path),
                    location.line,
                    location.column
                ),
                file_finding,
            )
        })
        .collect();
    let location_width = rows.iter().map(|(location, _)| location.len()).max().unwrap_or(0);
    // 長い識別子に引きずられないよう、識別子の列幅は上限を設ける
    let identifier_width = findings
        .iter()
        .map(|file_finding| file_finding.finding.identifier.chars().count())
        .max()
        .unwrap_or(0)
        .min(24);
    for (location, file_finding) in &rows {
        let finding = &file_finding.finding;
        println!(
            "{location:<location_width$}  {:<7}  {:<identifier_width$}  {}  [{}]",
            finding.severity.as_str(),
            finding.identifier,
            message(finding),
            finding.rule.as_str(),
        );
    }
    print_summary(summary);
}

/// 報告の文。禁止語・禁止パターンは、文に置換候補が無いので候補を添える
pub fn message(finding: &Finding) -> String {
    let mut message = finding.message.clone();
    if !finding.suggestions.is_empty() && matches!(finding.rule, Rule::DeniedWord | Rule::DeniedPattern) {
        message.push_str(&format!("(候補: {})", finding.suggestions.join(", ")));
    }
    message
}

/// 件数の要約の文
pub fn summary_text(summary: &Summary) -> String {
    let baselined = if summary.baselined > 0 {
        format!("(ベースラインに記録した {} 件を除く)", summary.baselined)
    } else {
        String::new()
    };
    format!(
        "{} ファイル: エラー {} 件、警告 {} 件、情報 {} 件{baselined}",
        summary.files, summary.errors, summary.warnings, summary.infos
    )
}

/// 件数の要約を標準エラーに出す
pub fn print_summary(summary: &Summary) {
    eprintln!("{}", summary_text(summary));
    if summary.stale_baseline > 0 {
        eprintln!(
            "ベースラインに記録した {} 件は、もう報告されない。`yogolint baseline --prune` で除ける",
            summary.stale_baseline
        );
    }
}

pub fn print_json(findings: &[FileFinding], summary: &Summary) -> Result<()> {
    #[derive(Serialize)]
    struct Report<'a> {
        findings: &'a [FileFinding],
        summary: &'a Summary,
    }
    println!("{}", serde_json::to_string_pretty(&Report { findings, summary })?);
    Ok(())
}

#[derive(Serialize)]
pub struct WordCount {
    pub word: String,
    pub rule: Rule,
    pub count: usize,
    /// 最初に見つかった識別子と位置
    pub example: String,
    pub location: String,
}

/// 指定した規則の語を、出現回数の多い順に数える。
pub fn count_words(findings: &[FileFinding], rules: &[Rule]) -> Vec<WordCount> {
    let mut counts: HashMap<(String, Rule), WordCount> = HashMap::new();
    for file_finding in findings
        .iter()
        .filter(|file_finding| rules.contains(&file_finding.finding.rule))
    {
        let finding = &file_finding.finding;
        counts
            .entry((finding.word.clone(), finding.rule))
            .or_insert_with(|| WordCount {
                word: finding.word.clone(),
                rule: finding.rule,
                count: 0,
                example: finding.identifier.clone(),
                location: format!(
                    "{}:{}:{}",
                    display_path(&file_finding.path),
                    finding.location.line,
                    finding.location.column
                ),
            })
            .count += 1;
    }
    let mut counts: Vec<WordCount> = counts.into_values().collect();
    counts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.word.cmp(&b.word)));
    counts
}

pub fn print_words_text(counts: &[WordCount]) {
    let word_width = counts.iter().map(|count| count.word.len()).max().unwrap_or(0);
    for count in counts {
        println!(
            "{:>5}  {:<word_width$}  {:<8}  {} ({})",
            count.count,
            count.word,
            count.rule.as_str(),
            count.example,
            count.location
        );
    }
    eprintln!("{} 語", counts.len());
}

/// ドメイン辞書の下書きを TOML で出す。品詞は名詞と仮置きし、説明は空にする
pub fn print_words_toml(counts: &[WordCount]) {
    println!("# yogolint words --format toml で作ったドメイン辞書の下書き。");
    println!(
        "# 略語・誤字の行は消し(展開すべき略語は abbrev 層の avoid へ)、品詞(pos)と説明(description)を確かめてから、.yogolint/dicts/domain.toml に写す。"
    );
    println!("version = 1");
    println!("layer = \"domain\"");
    for count in counts {
        println!();
        println!(
            "# 出現 {} 回、{}(例: {} {})",
            count.count,
            count.rule.as_str(),
            count.example,
            count.location
        );
        println!("[[terms]]");
        println!("word = \"{}\"", count.word);
        println!("pos = \"noun\"");
        println!("description = \"\"");
    }
    eprintln!("{} 語", counts.len());
}

pub fn print_words_json(counts: &[WordCount]) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(counts)?);
    Ok(())
}
