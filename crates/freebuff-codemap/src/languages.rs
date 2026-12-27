use std::path::Path;

use tree_sitter::{Language, Query};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SupportedLanguage {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
}

impl SupportedLanguage {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "js" | "jsx" | "mjs" | "cjs" => Some(Self::JavaScript),
            "py" => Some(Self::Python),
            "go" => Some(Self::Go),
            _ => None,
        }
    }

    pub fn ts_language(self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
        }
    }

    pub fn query_source(self) -> &'static str {
        match self {
            Self::Rust => include_str!(
                "../../../packages/code-map/src/tree-sitter-queries/tree-sitter-rust-tags.scm"
            ),
            Self::TypeScript | Self::Tsx => include_str!(
                "../../../packages/code-map/src/tree-sitter-queries/tree-sitter-typescript-tags.scm"
            ),
            Self::JavaScript => include_str!(
                "../../../packages/code-map/src/tree-sitter-queries/tree-sitter-javascript-tags.scm"
            ),
            Self::Python => include_str!(
                "../../../packages/code-map/src/tree-sitter-queries/tree-sitter-python-tags.scm"
            ),
            Self::Go => include_str!(
                "../../../packages/code-map/src/tree-sitter-queries/tree-sitter-go-tags.scm"
            ),
        }
    }

    pub fn compile_query(self) -> Result<Query, tree_sitter::QueryError> {
        Query::new(&self.ts_language(), self.query_source())
    }
}
