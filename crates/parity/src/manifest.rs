//! Screen manifest loading and filtering for the parity runner.

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::Path};

const EMBEDDED_MANIFEST: &str = include_str!("../manifest.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenStatus {
    Wired,
    Unwired,
}

impl ScreenStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wired => "wired",
            Self::Unwired => "unwired",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenEntry {
    pub name: String,
    pub status: ScreenStatus,
    pub png_count: usize,
    pub themes: Vec<String>,
    pub sizes: Vec<String>,
    pub source_prefixes: Vec<String>,
    #[serde(default)]
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub refs_dir: String,
    pub app_version: String,
    pub screens: Vec<ScreenEntry>,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("reading manifest {}", path.display()))?;
        serde_json::from_str(&raw).with_context(|| format!("parsing manifest {}", path.display()))
    }

    pub fn default_manifest() -> Result<Self> {
        serde_json::from_str(EMBEDDED_MANIFEST).context("parsing embedded manifest.json")
    }

    /// Maps repo-relative changed file paths to affected screen names via `source_prefixes`.
    pub fn changed_screens_from_paths(&self, paths: &[String]) -> Vec<String> {
        let mut affected = Vec::new();
        for screen in &self.screens {
            let matched = paths.iter().any(|raw| {
                let normalized = raw.trim().replace('\\', "/");
                let path = normalized.strip_prefix("./").unwrap_or(&normalized);
                screen
                    .source_prefixes
                    .iter()
                    .any(|prefix| prefix_matches(path, prefix))
            });
            if matched {
                affected.push(screen.name.clone());
            }
        }
        affected
    }

    /// Filters manifest entries by wiring status, explicit screen names, and changed files.
    pub fn filter_screens(
        &self,
        selected: &[String],
        changed_files: Option<&[String]>,
        include_unwired: bool,
    ) -> Vec<&ScreenEntry> {
        let selected_set: BTreeSet<&str> = selected.iter().map(String::as_str).collect();
        let changed_set: Option<BTreeSet<String>> =
            changed_files.map(|files| self.changed_screens_from_paths(files).into_iter().collect());

        self.screens
            .iter()
            .filter(|entry| include_unwired || entry.status == ScreenStatus::Wired)
            .filter(|entry| selected_set.is_empty() || selected_set.contains(entry.name.as_str()))
            .filter(|entry| {
                changed_set
                    .as_ref()
                    .is_none_or(|names| names.contains(&entry.name))
            })
            .collect()
    }
}

/// Parses a comma-separated `--screen` argument into trimmed, non-empty screen names.
pub fn parse_screen_arg(arg: &str) -> Vec<String> {
    arg.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn prefix_matches(path: &str, prefix: &str) -> bool {
    if prefix.ends_with('/') {
        path.starts_with(prefix)
    } else {
        path == prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    }
}
