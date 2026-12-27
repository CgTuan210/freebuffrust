use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use crate::{parse_markdown, MdBlock};

#[derive(Debug, Clone, Default)]
pub struct CacheStats {
    pub settled_hits: u64,
    pub settled_misses: u64,
    pub tail_parses: u64,
    pub cached_segments: usize,
}

#[derive(Debug)]
struct DocCache {
    /// Cached parsed blocks per settled segment index, keyed by content hash.
    settled: Vec<(u64, Arc<Vec<MdBlock>>)>,
    /// Last full text length + hash for instant no-op checks.
    last_hash: u64,
    last_result: Arc<Vec<MdBlock>>,
}

/// Incremental markdown parser & segment cache tailored for streaming AI chat on weak CPUs.
///
/// Splits the markdown document into settled top-level segments (separated by blank lines
/// outside fenced code blocks) and one mutable active tail segment. When streaming tokens
/// append to the tail, every unchanged settled segment is reused in O(1) without re-parsing.
#[derive(Debug, Default)]
pub struct IncrementalMarkdownCache {
    docs: HashMap<String, DocCache>,
    stats: CacheStats,
}

impl IncrementalMarkdownCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stats(&self) -> &CacheStats {
        &self.stats
    }

    pub fn remove(&mut self, doc_id: &str) {
        if let Some(removed) = self.docs.remove(doc_id) {
            self.stats.cached_segments = self
                .stats
                .cached_segments
                .saturating_sub(removed.settled.len());
        }
    }

    pub fn clear(&mut self) {
        self.docs.clear();
        self.stats.cached_segments = 0;
    }

    /// Update a document and return its complete parsed block list.
    /// Reuses cached settled segments whenever their content hash matches.
    pub fn update(&mut self, doc_id: &str, full_text: &str) -> Arc<Vec<MdBlock>> {
        let full_hash = hash_str(full_text);
        if let Some(existing) = self.docs.get(doc_id) {
            if existing.last_hash == full_hash {
                return Arc::clone(&existing.last_result);
            }
        }

        let segments = split_markdown_segments(full_text);
        let (settled_slices, tail_slice) = if segments.is_empty() {
            (&[][..], "")
        } else {
            let split_at = segments.len() - 1;
            (&segments[..split_at], segments[split_at])
        };

        let old_settled_len = self
            .docs
            .get(doc_id)
            .map(|d| d.settled.len())
            .unwrap_or(0);

        let mut new_settled: Vec<(u64, Arc<Vec<MdBlock>>)> =
            Vec::with_capacity(settled_slices.len());
        let mut combined: Vec<MdBlock> = Vec::new();

        for (idx, slice) in settled_slices.iter().enumerate() {
            let seg_hash = hash_str(slice);
            let cached_blocks = self
                .docs
                .get(doc_id)
                .and_then(|d| d.settled.get(idx))
                .and_then(|(h, blocks)| if *h == seg_hash { Some(Arc::clone(blocks)) } else { None });

            let blocks = match cached_blocks {
                Some(b) => {
                    self.stats.settled_hits += 1;
                    b
                }
                None => {
                    self.stats.settled_misses += 1;
                    Arc::new(parse_markdown(slice))
                }
            };
            combined.extend(blocks.iter().cloned());
            new_settled.push((seg_hash, blocks));
        }

        if !tail_slice.trim().is_empty() {
            self.stats.tail_parses += 1;
            combined.extend(parse_markdown(tail_slice));
        }

        let result = Arc::new(combined);
        let new_settled_len = new_settled.len();
        self.stats.cached_segments = self
            .stats
            .cached_segments
            .saturating_sub(old_settled_len)
            + new_settled_len;

        self.docs.insert(
            doc_id.to_string(),
            DocCache {
                settled: new_settled,
                last_hash: full_hash,
                last_result: Arc::clone(&result),
            },
        );

        result
    }
}

fn hash_str(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

/// Split markdown into top-level chunks at blank-line boundaries outside fenced code blocks.
///
/// Link reference definitions or indented continuation blocks could span blank lines in
/// rare documents, so we also keep consecutive indented/continuation lines or open fences
/// attached to the active chunk.
pub fn split_markdown_segments(src: &str) -> Vec<&str> {
    if src.is_empty() {
        return Vec::new();
    }

    let mut segments = Vec::new();
    let mut seg_start = 0usize;
    let mut offset = 0usize;
    let mut fence_char: Option<u8> = None;
    let mut fence_len: usize = 0;
    let mut saw_content_in_seg = false;
    let mut pending_blank_end: Option<usize> = None;

    for raw_line in src.split_inclusive('\n') {
        let line_end = offset + raw_line.len();
        let line = raw_line.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line.trim_start();

        if let Some(fc) = fence_char {
            if is_closing_fence(trimmed, fc, fence_len) {
                fence_char = None;
                fence_len = 0;
            }
            saw_content_in_seg = true;
            pending_blank_end = None;
        } else if let Some((fc, flen)) = parse_opening_fence(trimmed) {
            if let Some(split_pos) = pending_blank_end.take() {
                if saw_content_in_seg && should_split_before(trimmed) {
                    let chunk = &src[seg_start..split_pos];
                    if !chunk.trim().is_empty() {
                        segments.push(chunk);
                    }
                    seg_start = offset;
                }
            }
            fence_char = Some(fc);
            fence_len = flen;
            saw_content_in_seg = true;
        } else if trimmed.is_empty() {
            if saw_content_in_seg {
                pending_blank_end = Some(line_end);
            }
        } else {
            if let Some(split_pos) = pending_blank_end.take() {
                if saw_content_in_seg && should_split_before(line) {
                    let chunk = &src[seg_start..split_pos];
                    if !chunk.trim().is_empty() {
                        segments.push(chunk);
                    }
                    seg_start = offset;
                }
            }
            saw_content_in_seg = true;
        }

        offset = line_end;
    }

    if seg_start < src.len() {
        segments.push(&src[seg_start..]);
    }
    segments
}

fn should_split_before(line: &str) -> bool {
    let leading_spaces = line.bytes().take_while(|b| *b == b' ').count();
    let trimmed = line.trim_start();
    // Do not split loose lists, indented paragraphs, or blockquotes away from their predecessor.
    if leading_spaces >= 2 || line.starts_with('\t') {
        return false;
    }
    if trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
        || trimmed.starts_with('>')
    {
        return false;
    }
    if is_ordered_list_marker(trimmed) {
        return false;
    }
    true
}

fn is_ordered_list_marker(trimmed: &str) -> bool {
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return false;
    }
    let rest = &trimmed[digits..];
    rest.starts_with(". ") || rest.starts_with(") ")
}

fn parse_opening_fence(trimmed: &str) -> Option<(u8, usize)> {
    let bytes = trimmed.as_bytes();
    let first = *bytes.first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = bytes.iter().take_while(|b| **b == first).count();
    if count >= 3 {
        // CommonMark: backtick info strings cannot contain backticks.
        if first == b'`' && trimmed[count..].contains('`') {
            return None;
        }
        Some((first, count))
    } else {
        None
    }
}

fn is_closing_fence(trimmed: &str, fc: u8, min_len: usize) -> bool {
    let bytes = trimmed.as_bytes();
    let count = bytes.iter().take_while(|b| **b == fc).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}
