//! 検査対象ファイルの収集(.gitignore を尊重し、include / exclude / ignore-paths で絞る)。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use yogolint_core::{Config, Language};

pub struct SourceFile {
    pub path: PathBuf,
    pub language: Language,
}

fn glob_set(patterns: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(pattern).with_context(|| format!("不正な glob: {pattern}"))?);
    }
    Ok(builder.build()?)
}

/// 設定の言語・include・exclude・ignore-paths で、ファイルを検査するかを決める
pub struct Filter {
    base: PathBuf,
    languages: Vec<Language>,
    include: GlobSet,
    has_include_patterns: bool,
    exclude: GlobSet,
}

impl Filter {
    pub fn new(base_dir: &Path, config: &Config, languages: &[Language]) -> Result<Filter> {
        let mut excluded = config.exclude.clone();
        excluded.extend(config.ignore_paths.iter().cloned());
        Ok(Filter {
            base: base_dir.canonicalize().unwrap_or_else(|_| base_dir.to_path_buf()),
            languages: languages.to_vec(),
            include: glob_set(&config.include)?,
            has_include_patterns: !config.include.is_empty(),
            exclude: glob_set(&excluded)?,
        })
    }

    /// 検査するならその言語を返す。`explicit` は、パスを直に指定されたこと(include を見ない)
    pub fn language(&self, path: &Path, explicit: bool) -> Option<Language> {
        let extension = path.extension()?.to_str()?;
        // .tsx は文法が別でも、設定の名前は typescript なので名前で比べる
        let language = Language::from_extension(extension).filter(|language| {
            self.languages
                .iter()
                .any(|enabled_language| enabled_language.name() == language.name())
        })?;
        // glob は設定ファイルのあるディレクトリからの相対パスに照合する
        let absolute = path.canonicalize().ok()?;
        let relative = absolute.strip_prefix(&self.base).unwrap_or(&absolute);
        if self.exclude.is_match(relative) {
            return None;
        }
        if !explicit && self.has_include_patterns && !self.include.is_match(relative) {
            return None;
        }
        Some(language)
    }
}

pub fn collect(roots: &[PathBuf], filter: &Filter) -> Result<Vec<SourceFile>> {
    let mut files = Vec::new();
    for root in roots {
        if root.is_file() {
            if let Some(language) = filter.language(root, true) {
                files.push(SourceFile {
                    path: root.clone(),
                    language,
                });
            }
            continue;
        }
        if !root.exists() {
            anyhow::bail!("{} が無い", root.display());
        }
        for entry in WalkBuilder::new(root).build() {
            let entry = entry?;
            if !entry.file_type().is_some_and(|file_type| file_type.is_file()) {
                continue;
            }
            if let Some(language) = filter.language(entry.path(), false) {
                files.push(SourceFile {
                    path: clean(entry.path()),
                    language,
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(files)
}

/// `./src/main.rs` → `src/main.rs`
fn clean(path: &Path) -> PathBuf {
    path.strip_prefix(".")
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| path.to_path_buf())
}
