//! yogolint: 定義名を構成する単語が用語辞書にあるかを検査する CLI。

mod baseline;
mod diff;
mod files;
mod lsp;
mod output;
mod sarif;
mod scaffold;
mod workspace;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use yogolint_core::dict::builtin_text;
use yogolint_core::{Layer, Rule};

use crate::baseline::Baseline;
use crate::diff::ChangedLines;
use crate::output::Summary;
use crate::scaffold::{reference_layers, write_references};
use crate::workspace::{Workspace, reference_dictionaries_directory, reported};

#[derive(Parser)]
#[command(name = "yogolint", version, about = "定義名の語彙を用語辞書で検査する")]
struct Cli {
    /// 設定ファイル(既定は、カレントディレクトリから親をたどって見つけた yogolint.toml。無ければ既定値)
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
        // ESLint の利用者として慣れた、同じ名前のオプション `--max-warnings` を参考にした
        #[arg(long)]
        max_warnings: Option<usize>,
        /// この参照(ブランチ・コミット)から変えた行の定義だけを報告する。比べる相手は参照と HEAD の分岐点
        #[arg(long, value_name = "REF")]
        diff: Option<String>,
    },
    /// 今ある報告をベースライン(.yogolint/baseline.json)に記録する。以後の check は、記録した報告を除いて報告する
    Baseline {
        /// もう報告されない記録だけを除く。新しい報告は加えない
        #[arg(long)]
        prune: bool,
    },
    /// 未知語を出現回数の多い順に一覧する。`--format toml` でドメイン辞書の下書きを出す
    Words {
        paths: Vec<PathBuf>,
        #[arg(long, value_enum, default_value_t = WordsFormat::Text)]
        format: WordsFormat,
        /// 表示する件数
        #[arg(long)]
        limit: Option<usize>,
    },
    /// 言語サーバー(LSP)として標準入出力で動く。エディタが起動する
    Lsp,
    /// 辞書を扱う
    Dicts {
        #[command(subcommand)]
        command: DictsCommand,
    },
}

#[derive(Subcommand)]
enum DictsCommand {
    /// 埋め込みの標準辞書を、参照用の読み取り専用のファイルとして .yogolint/dicts/general/ に書き出す。
    /// yogolint は、書き出したファイルを読み込まない
    Export {
        /// 書き出す層(カンマ区切り。既定は全て)
        #[arg(long, value_delimiter = ',')]
        layer: Vec<String>,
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
                Some(baseline) => {
                    let checked_files = (!paths.is_empty()).then_some(files.as_slice());
                    baseline.apply(&workspace.root, findings, checked_files)
                }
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
        Command::Baseline { prune } => {
            let workspace = Workspace::load(cli.config.as_deref())?;
            let path = workspace.baseline_path();
            let recorded = if prune { Baseline::read(&path)? } else { None };
            if prune && recorded.is_none() {
                bail!(
                    "ベースライン {} が無い。初めて記録するときは、--prune を付けずに yogolint baseline を実行する",
                    path.display()
                );
            }
            let (findings, _) = workspace.check(&[])?;
            let findings = reported(findings);
            if let Some(recorded) = recorded {
                let (baseline, removed_count, unrecorded_count) = recorded.pruned(&workspace.root, findings);
                baseline.write(&path)?;
                eprintln!(
                    "{} から、もう報告されない {removed_count} 件を除いた(残り {} 件)",
                    path.display(),
                    baseline.finding_count()
                );
                if unrecorded_count > 0 {
                    eprintln!("記録に無い報告が {unrecorded_count} 件ある。yogolint check で確かめる");
                }
                return Ok(ExitCode::SUCCESS);
            }
            let baseline = Baseline::from_findings(&workspace.root, &findings);
            baseline.write(&path)?;
            eprintln!("{} に {} 件の報告を記録した", path.display(), baseline.finding_count());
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
        Command::Lsp => {
            lsp::run(cli.config.as_deref())?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Dicts {
            command: DictsCommand::Export { layer },
        } => export_dicts(&reference_dictionaries_directory(cli.config.as_deref())?, &layer),
    }
}

fn export_dicts(directory: &Path, layer_names: &[String]) -> Result<ExitCode> {
    let layers: Vec<Layer> = if layer_names.is_empty() {
        reference_layers()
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
    for path in write_references(directory, &layers)? {
        println!("{}", output::display_path(&path));
    }
    Ok(ExitCode::SUCCESS)
}
