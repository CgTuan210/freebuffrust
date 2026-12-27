pub mod cache;

pub use cache::{split_markdown_segments, CacheStats, IncrementalMarkdownCache};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq)]
pub struct MdSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub link: Option<String>,
}

impl MdSpan {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MdListItem {
    pub depth: usize,
    pub ordered_index: Option<u64>,
    pub checked: Option<bool>,
    pub spans: Vec<MdSpan>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MdTable {
    pub alignments: Vec<TableAlign>,
    pub headers: Vec<Vec<MdSpan>>,
    pub rows: Vec<Vec<Vec<MdSpan>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAlign {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MdBlock {
    Heading {
        level: u8,
        spans: Vec<MdSpan>,
    },
    Paragraph {
        spans: Vec<MdSpan>,
    },
    CodeBlock {
        language: Option<String>,
        code: String,
    },
    List {
        items: Vec<MdListItem>,
    },
    Blockquote {
        blocks: Vec<MdBlock>,
    },
    Table(MdTable),
    Rule,
}

/// Parse markdown (with GFM tables, strikethrough, and task lists) into a render-friendly AST.
pub fn parse_markdown(src: &str) -> Vec<MdBlock> {
    if src.trim().is_empty() {
        return Vec::new();
    }

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(src, options);
    let mut builder = AstBuilder::default();
    for event in parser {
        builder.push(event);
    }
    builder.finish()
}

#[derive(Default)]
struct InlineStyle {
    bold: usize,
    italic: usize,
    strikethrough: usize,
    link_stack: Vec<String>,
}

impl InlineStyle {
    fn span(&self, text: impl Into<String>, code: bool) -> MdSpan {
        MdSpan {
            text: text.into(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strikethrough: self.strikethrough > 0,
            code,
            link: self.link_stack.last().cloned(),
        }
    }
}

struct ListFrame {
    next_index: Option<u64>,
    current_item: Option<MdListItem>,
    items_target_len: usize,
}

#[derive(Default)]
struct AstBuilder {
    root: Vec<MdBlock>,
    blockquote_stack: Vec<Vec<MdBlock>>,
    style: InlineStyle,
    spans: Vec<MdSpan>,
    heading_level: Option<u8>,
    in_paragraph: bool,
    code_block: Option<(Option<String>, String)>,
    list_stack: Vec<ListFrame>,
    list_items: Vec<MdListItem>,
    in_table: bool,
    table: Option<MdTable>,
    in_table_head: bool,
    current_row: Vec<Vec<MdSpan>>,
    current_cell: Vec<MdSpan>,
    in_table_cell: bool,
}

impl AstBuilder {
    fn target_blocks(&mut self) -> &mut Vec<MdBlock> {
        self.blockquote_stack.last_mut().unwrap_or(&mut self.root)
    }

    fn flush_list_item_if_open(&mut self) {
        if let Some(frame) = self.list_stack.last_mut() {
            if let Some(mut item) = frame.current_item.take() {
                if !self.spans.is_empty() {
                    item.spans.extend(std::mem::take(&mut self.spans));
                }
                self.list_items.push(item);
            }
        }
    }

    fn push_span(&mut self, span: MdSpan) {
        if span.text.is_empty() {
            return;
        }
        let target = if self.in_table_cell {
            &mut self.current_cell
        } else {
            &mut self.spans
        };
        // Coalesce adjacent spans with identical styling to cut rendering allocations.
        if let Some(last) = target.last_mut() {
            if last.bold == span.bold
                && last.italic == span.italic
                && last.strikethrough == span.strikethrough
                && last.code == span.code
                && last.link == span.link
            {
                last.text.push_str(&span.text);
                return;
            }
        }
        target.push(span);
    }

    fn push(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start_tag(tag),
            Event::End(tag) => self.end_tag(tag),
            Event::Text(text) => {
                if let Some((_, ref mut code)) = self.code_block {
                    code.push_str(&text);
                } else {
                    self.push_span(self.style.span(text.into_string(), false));
                }
            }
            Event::Code(code) => {
                self.push_span(self.style.span(code.into_string(), true));
            }
            Event::SoftBreak => {
                if let Some((_, ref mut code)) = self.code_block {
                    code.push('\n');
                } else {
                    self.push_span(self.style.span(" ", false));
                }
            }
            Event::HardBreak => {
                if let Some((_, ref mut code)) = self.code_block {
                    code.push('\n');
                } else {
                    self.push_span(self.style.span("\n", false));
                }
            }
            Event::Rule => {
                self.target_blocks().push(MdBlock::Rule);
            }
            Event::TaskListMarker(checked) => {
                if let Some(frame) = self.list_stack.last_mut() {
                    if let Some(ref mut item) = frame.current_item {
                        item.checked = Some(checked);
                    }
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                if let Some((_, ref mut code)) = self.code_block {
                    code.push_str(&html);
                } else {
                    self.push_span(self.style.span(html.into_string(), false));
                }
            }
            _ => {}
        }
    }

    fn start_tag(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.heading_level = Some(heading_to_u8(level));
                self.spans.clear();
            }
            Tag::Paragraph => {
                if self.list_stack.is_empty() && !self.in_table {
                    self.in_paragraph = true;
                    self.spans.clear();
                } else if !self.spans.is_empty() && self.list_stack.last().is_some() {
                    // Loose list continuation paragraph.
                    self.push_span(self.style.span("\n", false));
                }
            }
            Tag::BlockQuote(_) => {
                self.blockquote_stack.push(Vec::new());
            }
            Tag::CodeBlock(kind) => {
                self.flush_list_item_if_open();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        let first = info.split_whitespace().next().unwrap_or("");
                        if first.is_empty() {
                            None
                        } else {
                            Some(first.to_string())
                        }
                    }
                    CodeBlockKind::Indented => None,
                };
                self.code_block = Some((lang, String::new()));
            }
            Tag::List(start) => {
                // Flush parent item text before descending into nested items.
                self.flush_list_item_if_open();
                let items_target_len = self.list_items.len();
                self.list_stack.push(ListFrame {
                    next_index: start,
                    current_item: None,
                    items_target_len,
                });
            }
            Tag::Item => {
                let depth = self.list_stack.len().saturating_sub(1);
                if let Some(frame) = self.list_stack.last_mut() {
                    let ordered_index = frame.next_index.inspect(|&n| {
                        frame.next_index = Some(n + 1);
                    });
                    frame.current_item = Some(MdListItem {
                        depth,
                        ordered_index,
                        checked: None,
                        spans: Vec::new(),
                    });
                }
                self.spans.clear();
            }
            Tag::Table(aligns) => {
                self.in_table = true;
                self.table = Some(MdTable {
                    alignments: aligns
                        .into_iter()
                        .map(|a| match a {
                            Alignment::None => TableAlign::None,
                            Alignment::Left => TableAlign::Left,
                            Alignment::Center => TableAlign::Center,
                            Alignment::Right => TableAlign::Right,
                        })
                        .collect(),
                    headers: Vec::new(),
                    rows: Vec::new(),
                });
            }
            Tag::TableHead => {
                self.in_table_head = true;
                self.current_row.clear();
            }
            Tag::TableRow => {
                self.current_row.clear();
            }
            Tag::TableCell => {
                self.in_table_cell = true;
                self.current_cell.clear();
            }
            Tag::Strong => self.style.bold += 1,
            Tag::Emphasis => self.style.italic += 1,
            Tag::Strikethrough => self.style.strikethrough += 1,
            Tag::Link { dest_url, .. } => {
                self.style.link_stack.push(dest_url.into_string());
            }
            _ => {}
        }
    }

    fn end_tag(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Heading(_) => {
                let level = self.heading_level.take().unwrap_or(1);
                let spans = std::mem::take(&mut self.spans);
                self.target_blocks().push(MdBlock::Heading { level, spans });
            }
            TagEnd::Paragraph => {
                if self.in_paragraph {
                    self.in_paragraph = false;
                    let spans = std::mem::take(&mut self.spans);
                    if !spans.is_empty() {
                        self.target_blocks().push(MdBlock::Paragraph { spans });
                    }
                }
            }
            TagEnd::BlockQuote(_) => {
                if let Some(blocks) = self.blockquote_stack.pop() {
                    self.target_blocks().push(MdBlock::Blockquote { blocks });
                }
            }
            TagEnd::CodeBlock => {
                if let Some((language, mut code)) = self.code_block.take() {
                    if code.ends_with('\n') {
                        code.pop();
                    }
                    self.target_blocks().push(MdBlock::CodeBlock { language, code });
                }
            }
            TagEnd::Item => {
                self.flush_list_item_if_open();
            }
            TagEnd::List(_) => {
                if let Some(frame) = self.list_stack.pop() {
                    let _ = frame.items_target_len;
                    if self.list_stack.is_empty() && !self.list_items.is_empty() {
                        let items = std::mem::take(&mut self.list_items);
                        self.target_blocks().push(MdBlock::List { items });
                    }
                }
            }
            TagEnd::TableCell => {
                self.in_table_cell = false;
                self.current_row
                    .push(std::mem::take(&mut self.current_cell));
            }
            TagEnd::TableHead => {
                self.in_table_head = false;
                if let Some(ref mut table) = self.table {
                    table.headers = std::mem::take(&mut self.current_row);
                }
            }
            TagEnd::TableRow => {
                if let Some(ref mut table) = self.table {
                    table.rows.push(std::mem::take(&mut self.current_row));
                }
            }
            TagEnd::Table => {
                self.in_table = false;
                if let Some(table) = self.table.take() {
                    self.target_blocks().push(MdBlock::Table(table));
                }
            }
            TagEnd::Strong => self.style.bold = self.style.bold.saturating_sub(1),
            TagEnd::Emphasis => self.style.italic = self.style.italic.saturating_sub(1),
            TagEnd::Strikethrough => {
                self.style.strikethrough = self.style.strikethrough.saturating_sub(1)
            }
            TagEnd::Link => {
                self.style.link_stack.pop();
            }
            _ => {}
        }
    }

    fn finish(mut self) -> Vec<MdBlock> {
        if let Some((language, mut code)) = self.code_block.take() {
            if code.ends_with('\n') {
                code.pop();
            }
            self.target_blocks().push(MdBlock::CodeBlock { language, code });
        }
        if !self.list_items.is_empty() {
            let items = std::mem::take(&mut self.list_items);
            self.target_blocks().push(MdBlock::List { items });
        }
        if !self.spans.is_empty() {
            let spans = std::mem::take(&mut self.spans);
            self.target_blocks().push(MdBlock::Paragraph { spans });
        }
        self.root
    }
}

fn heading_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn parses_headings_inline_styles_and_links() {
        let md = "# Title\n\nHello **bold** *italic* ~~gone~~ `code` [docs](https://example.com)";
        let blocks = parse_markdown(md);
        assert_eq!(blocks.len(), 2);
        match &blocks[0] {
            MdBlock::Heading { level, spans } => {
                assert_eq!(*level, 1);
                assert_eq!(spans[0].text, "Title");
            }
            other => panic!("expected heading, got {other:?}"),
        }
        match &blocks[1] {
            MdBlock::Paragraph { spans } => {
                assert!(spans.iter().any(|s| s.bold && s.text == "bold"));
                assert!(spans.iter().any(|s| s.italic && s.text == "italic"));
                assert!(spans.iter().any(|s| s.strikethrough && s.text == "gone"));
                assert!(spans.iter().any(|s| s.code && s.text == "code"));
                assert!(spans
                    .iter()
                    .any(|s| s.link.as_deref() == Some("https://example.com") && s.text == "docs"));
            }
            other => panic!("expected paragraph, got {other:?}"),
        }
    }

    #[test]
    fn parses_lists_tasklists_tables_blockquotes_and_unclosed_fences() {
        let md = "\
> Quoted line

- [x] Done
- [ ] Todo
  - Nested

| A | B |
|---|---|
| 1 | 2 |

```rust
fn main() {
    println!(\"streaming\");";

        let blocks = parse_markdown(md);
        assert!(matches!(blocks[0], MdBlock::Blockquote { .. }));
        match &blocks[1] {
            MdBlock::List { items } => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[0].checked, Some(true));
                assert_eq!(items[1].checked, Some(false));
                assert_eq!(items[2].depth, 1);
            }
            other => panic!("expected list, got {other:?}"),
        }
        match &blocks[2] {
            MdBlock::Table(table) => {
                assert_eq!(table.headers.len(), 2);
                assert_eq!(table.rows.len(), 1);
            }
            other => panic!("expected table, got {other:?}"),
        }
        match &blocks[3] {
            MdBlock::CodeBlock { language, code } => {
                assert_eq!(language.as_deref(), Some("rust"));
                assert!(code.contains("streaming"));
            }
            other => panic!("expected code block, got {other:?}"),
        }
    }

    #[test]
    fn incremental_cache_matches_oneshot_and_hits_settled_segments() {
        let mut full = String::new();
        full.push_str("# Analysis\n\n");
        for i in 0..10 {
            full.push_str(&format!(
                "Paragraph {i} with **bold** and `inline_{i}` explaining the change.\n\n"
            ));
        }
        full.push_str("```rust\n");
        for i in 0..40 {
            full.push_str(&format!("let x_{i} = {i} + 1;\n"));
        }
        full.push_str("```\n\nFinal summary line.");

        let mut cache = IncrementalMarkdownCache::new();
        let mut stream = String::new();
        let mut last = Arc::new(Vec::new());
        for chunk in full.as_bytes().chunks(7) {
            // Walk valid UTF-8 chunks cleanly.
            stream.push_str(std::str::from_utf8(chunk).unwrap());
            last = cache.update("msg-1", &stream);
        }

        let expected = parse_markdown(&full);
        assert_eq!(*last, expected);
        assert!(
            cache.stats().settled_hits > 100,
            "expected high cache hit rate, got {:?}",
            cache.stats()
        );
    }

    #[test]
    fn handles_10000_incremental_chunks_fast() {
        let mut cache = IncrementalMarkdownCache::new();
        let mut doc = String::from("# Stream Benchmark\n\n");
        let start = Instant::now();

        for i in 0..10_000 {
            if i % 200 == 0 {
                doc.push_str("\n\n");
                doc.push_str(&format!("Section {}:\n\n", i / 200));
            }
            doc.push_str("tok ");
            if i % 5 == 0 {
                let _ = cache.update("bench", &doc);
            }
        }
        let _ = cache.update("bench", &doc);
        let elapsed = start.elapsed();

        assert!(cache.stats().settled_hits > 0);
        // Debug builds should remain well under 1s (typically < 250ms).
        assert!(
            elapsed.as_millis() < 2_000,
            "incremental streaming too slow: {elapsed:?} stats={:?}",
            cache.stats()
        );
    }
}
