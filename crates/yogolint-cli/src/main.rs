//! yogolint: 定義名を構成する単語が用語辞書にあるかを検査する CLI。

mod baseline;
mod diff;
mod files;
mod output;
mod sarif;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use yogolint_core::dict::{DictFile, builtin_text};
use yogolint_core::{Config, Dictionary, Language, Layer, Linter, Rule, Severity};

use crate::baseline::Baseline;
use crate::diff::ChangedLines;
use crate::files::SourceFile;
use crate::output::{FileFinding, Summary};

const CONFIG_FILE: &str = "yogolint.toml";

#[derive(Parser)]
#[command(name = "yogolint", version, about = "定義名の語彙を用語辞書で検査する")]
struct Cli {
    /// 設定ファイル(既定はカレントディレクトリの yogolint.toml。無ければ既定値)
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 検査する
    Check {
        /// 検査するファイル・ディレクトリ(既定は設定ファイルのあるディレクトリ)
        paths: Vec<PathBuf>,
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// 警告がこの件数を超えたら終了コードを 1 にする
        #[arg(long)]
        max_warnings: Option<usize>,
        /// この参照(ブランチ・コミット)から変えた行の定義だけを報告する。比べる相手は参照と HEAD の分岐点
        #[arg(long, value_name = "REF")]
        diff: Option<String>,
    },
    /// 今ある報告をベースラインに記録する。以後の check は、記録した報告を除いて報告する
    Baseline,
    /// 未知語を出現回数の多い順に一覧する。`--format toml` でドメイン辞書の下書きを出す
    Words {
        paths: Vec<PathBuf>,
        #[arg(long, value_enum, default_value_t = WordsFormat::Text)]
        format: WordsFormat,
        /// 表示する件数
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 辞書を扱う
    Dicts {
        #[command(subcommand)]
        command: DictsCommand,
    },
}

#[derive(Subcommand)]
enum DictsCommand {
    /// 埋め込みの標準辞書を TOML ファイルに書き出す
    Export {
        /// 出力先ディレクトリ
        #[arg(long, default_value = "dicts")]
        out: PathBuf,
        /// 書き出す層(カンマ区切り。既定は全て)
        #[arg(long, value_delimiter = ',')]
        layer: Vec<String>,
        /// 同名のファイルを上書きする
        #[arg(long)]
        force: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
    /// SARIF 2.1.0(GitHub のコードスキャン)
    Sarif,
}

#[derive(Clone, Copy, ValueEnum)]
enum WordsFormat {
    Text,
    Json,
    /// ドメイン辞書(domain 層)の下書き
    Toml,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("yogolint: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Check {
            paths,
            format,
            max_warnings,
            diff,
        } => {
            let workspace = Workspace::load(cli.config.as_deref())?;
            let changed = diff.as_deref().map(ChangedLines::collect).transpose()?;
            let (findings, files) = workspace.check(&paths)?;
            let findings = reported(findings);
            let (findings, baselined, stale_baseline) = match Baseline::read(&workspace.baseline_path())? {
                Some(baseline) => baseline.apply(&workspace.base_dir, findings, &files),
                None => (findings, 0, 0),
            };
            let findings = match &changed {
                Some(changed) => changed.filter(findings),
                None => findings,
            };
            let mut summary = Summary::new(&findings, files.len());
            summary.baselined = baselined;
            summary.stale_baseline = stale_baseline;
            match format {
                Format::Text => output::print_text(&findings, &summary),
                Format::Json => output::print_json(&findings, &summary)?,
                Format::Sarif => {
                    sarif::print_sarif(&findings)?;
                    output::print_summary(&summary);
                }
            }
            let too_many_warnings = max_warnings.is_some_and(|limit| summary.warnings > limit);
            Ok(if summary.errors > 0 || too_many_warnings {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Baseline => {
            let workspace = Workspace::load(cli.config.as_deref())?;
            let (findings, _) = workspace.check(&[])?;
            let baseline = Baseline::from_findings(&workspace.base_dir, &reported(findings));
            let path = workspace.baseline_path();
            baseline.write(&path)?;
            eprintln!("{} に {} 件の報告を記録した", path.display(), baseline.len());
            Ok(ExitCode::SUCCESS)
        }
        Command::Words { paths, format, limit } => {
            let workspace = Workspace::load(cli.config.as_deref())?;
            let (findings, _) = workspace.check(&paths)?;
            let mut counts = output::count_words(&findings, &[Rule::UnknownWord, Rule::CompoundWord]);
            if let Some(limit) = limit {
                counts.truncate(limit);
            }
            match format {
                WordsFormat::Text => output::print_words_text(&counts),
                WordsFormat::Json => output::print_words_json(&counts)?,
                WordsFormat::Toml => output::print_words_toml(&counts),
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Dicts {
            command: DictsCommand::Export { out, layer, force },
        } => export_dicts(&out, &layer, force),
    }
}

/// 設定・辞書と、それらを置いたディレクトリ
struct Workspace {
    base_dir: PathBuf,
    config: Config,
    dictionary: Dictionary,
}

impl Workspace {
    fn load(config_path: Option<&Path>) -> Result<Workspace> {
        let (config, base_dir) = match config_path {
            Some(path) => (read_config(path)?, parent_dir(path)),
            None if Path::new(CONFIG_FILE).is_file() => (read_config(Path::new(CONFIG_FILE))?, PathBuf::from(".")),
            None => (Config::default(), PathBuf::from(".")),
        };
        let mut user_files = Vec::new();
        for dictionary in &config.dictionaries {
            let path = base_dir.join(dictionary);
            let text = fs::read_to_string(&path).with_context(|| format!("辞書 {} を読めない", path.display()))?;
            user_files.push(DictFile::parse(&path.display().to_string(), &text)?);
        }
        let dictionary = Dictionary::load(&config.builtin_dictionaries, &user_files)?;
        config.validate(&dictionary).map_err(anyhow::Error::msg)?;
        Ok(Workspace {
            base_dir,
            config,
            dictionary,
        })
    }

    fn languages(&self) -> Result<Vec<Language>> {
        self.config
            .languages
            .iter()
            .map(|name| Language::from_name(name).with_context(|| format!("未対応の言語: {name}")))
            .collect()
    }

    /// ベースラインのファイル(設定の `baseline`。無ければ既定の名前)
    fn baseline_path(&self) -> PathBuf {
        let name = self.config.baseline.as_deref().unwrap_or(baseline::DEFAULT_FILE);
        if self.base_dir == Path::new(".") {
            PathBuf::from(name)
        } else {
            self.base_dir.join(name)
        }
    }

    /// 対象ファイルを全て検査し、(報告, 検査したファイル) を返す。
    fn check(&self, paths: &[PathBuf]) -> Result<(Vec<FileFinding>, Vec<PathBuf>)> {
        let languages = self.languages()?;
        let roots = if paths.is_empty() {
            vec![self.base_dir.clone()]
        } else {
            paths.to_vec()
        };
        let sources = files::collect(&roots, &self.base_dir, &self.config, &languages)?;
        let mut linter = Linter::new(self.config.clone(), self.dictionary.clone());
        // 1回目: 全てのファイルから定義名を抽出し、型名を集める(値の名前が型名で終われば名詞とみなすため)
        let mut extracted = Vec::new();
        for SourceFile { path, language } in &sources {
            let source = match fs::read_to_string(path) {
                Ok(source) => source,
                Err(error) => {
                    eprintln!("yogolint: {} を読めない: {error}", path.display());
                    continue;
                }
            };
            let extraction = linter.extract(*language, &source).map_err(anyhow::Error::msg)?;
            linter.add_type_names(&extraction);
            extracted.push((path, *language, source, extraction));
        }
        // 2回目: 検査する
        let mut findings = Vec::new();
        for (path, language, source, extraction) in &extracted {
            let file_findings = linter.check_extraction(*language, source, extraction);
            findings.extend(file_findings.into_iter().map(|finding| FileFinding {
                path: (*path).clone(),
                finding,
            }));
        }
        Ok((findings, sources.into_iter().map(|source| source.path).collect()))
    }
}

/// 重大度 none の規則を除いた報告
fn reported(findings: Vec<FileFinding>) -> Vec<FileFinding> {
    findings
        .into_iter()
        .filter(|finding| finding.finding.severity != Severity::None)
        .collect()
}

fn read_config(path: &Path) -> Result<Config> {
    let text = fs::read_to_string(path).with_context(|| format!("設定 {} を読めない", path.display()))?;
    Config::from_toml(&text).with_context(|| format!("設定 {} が不正", path.display()))
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn export_dicts(out: &Path, layer_names: &[String], force: bool) -> Result<ExitCode> {
    let layers: Vec<Layer> = if layer_names.is_empty() {
        Layer::ALL
            .into_iter()
            .filter(|layer| builtin_text(*layer).is_some())
            .collect()
    } else {
        layer_names
            .iter()
            .map(|name| {
                let layer = Layer::parse(name.trim()).with_context(|| format!("不明な層: {name}"))?;
                if builtin_text(layer).is_none() {
                    bail!("層 {name} には標準辞書が無い");
                }
                Ok(layer)
            })
            .collect::<Result<_>>()?
    };
    fs::create_dir_all(out).with_context(|| format!("{} を作れない", out.display()))?;
    let mut skipped = HashMap::new();
    for layer in layers {
        let path = out.join(layer.file_name());
        if path.exists() && !force {
            skipped.insert(layer, path);
            continue;
        }
        let text = builtin_text(layer).unwrap_or_default();
        let header = format!(
            "# yogolint {} の標準辞書({} 層)から書き出した。\n# yogolint.toml の dictionaries に指定すると、同じ層の標準辞書の代わりに使われる。\n",
            env!("CARGO_PKG_VERSION"),
            layer.as_str()
        );
        fs::write(&path, format!("{header}{text}")).with_context(|| format!("{} に書けない", path.display()))?;
        println!("{}", path.display());
    }
    for path in skipped.values() {
        eprintln!("yogolint: {} は既にある(上書きするには --force)", path.display());
    }
    Ok(if skipped.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}
