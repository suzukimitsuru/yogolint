//! 検査対象ファイルの収集(.gitignore を尊重し、include / exclude で絞る)。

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

/// 設定の言語・include・exclude で、ファイルを検査するかを決める
pub struct Filter {
    root: PathBuf,
    languages: Vec<Language>,
    include: GlobSet,
    has_include_patterns: bool,
    exclude: GlobSet,
}

impl Filter {
    pub fn new(root: &Path, config: &Config, languages: &[Language]) -> Result<Filter> {
        Ok(Filter {
            root: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
            languages: languages.to_vec(),
            include: glob_set(&config.include)?,
            has_include_patterns: !config.include.is_empty(),
            exclude: glob_set(&config.exclude)?,
        })
    }

    /// 検査するならその言語を返す。`explicit` は、パスを直に指定されたこと(include を見ない)
    pub fn language(&self, path: &Path, is_explicit: bool) -> Option<Language> {
        let extension = path.extension()?.to_str()?;
        // .tsx は文法が別でも、設定の名前は typescript なので名前で比べる
        let language = Language::from_extension(extension).filter(|language| {
            self.languages
                .iter()
                .any(|enabled_language| enabled_language.name() == language.name())
        })?;
        // glob は設定ファイルのあるディレクトリからの相対パスに照合する
        let absolute_path = path.canonicalize().ok()?;
        let relative = absolute_path.strip_prefix(&self.root).unwrap_or(&absolute_path);
        if self.exclude.is_match(relative) {
            return None;
        }
        if !is_explicit && self.has_include_patterns && !self.include.is_match(relative) {
            return None;
        }
        Some(language)
    }

    /// 根より下の、検査しないディレクトリ(`node_modules` など)にあるファイルか
    pub fn is_generated(&self, path: &Path) -> bool {
        let absolute_path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        absolute_path
            .ancestors()
            .skip(1)
            .take_while(|directory| directory.starts_with(&self.root) && *directory != self.root)
            .any(is_generated_directory)
    }
}

/// 他人のコードやビルドの生成物を置くディレクトリか。`.gitignore` が無くても検査しない。
/// `target`・`build` は普通の名前でもあるので、ビルドの設定ファイルが隣にあるときだけ当てる
fn is_generated_directory(directory: &Path) -> bool {
    let has_sibling = |name: &str| directory.with_file_name(name).is_file();
    let is_build_output = match directory.file_name().and_then(|name| name.to_str()) {
        Some("node_modules") => true,
        Some("target") => has_sibling("Cargo.toml") || has_sibling("pom.xml"),
        Some("build") => has_sibling("build.gradle") || has_sibling("build.gradle.kts"),
        _ => false,
    };
    // CACHEDIR.TAG は、作り直せるファイルを置くディレクトリの印(cargo などが書く)。pyvenv.cfg は Python の仮想環境
    is_build_output || directory.join("CACHEDIR.TAG").is_file() || directory.join("pyvenv.cfg").is_file()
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
        // 直に指定されたディレクトリは、名前に関わらず検査する
        let walk = WalkBuilder::new(root)
            .filter_entry(|entry| {
                entry.depth() == 0
                    || !entry.file_type().is_some_and(|file_type| file_type.is_dir())
                    || !is_generated_directory(entry.path())
            })
            .build();
        for entry in walk {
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
