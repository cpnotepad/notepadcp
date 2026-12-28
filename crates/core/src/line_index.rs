// SPDX-License-Identifier: MIT
//! Dense, block-relative line offsets. A typical local edit updates one small
//! block and the bases of subsequent blocks, rather than every line offset.
//! Offset bases remain usize; an exceptionally long line starts another block
//! when its following offset cannot fit u32, without truncating a byte position.
use std::ops::Range;

const BLOCK: usize = 1024;

#[derive(Debug)]
struct Block {
    first: usize,
    base: usize,
    relative: Vec<u32>,
    longest: u32,
}

#[derive(Debug)]
pub(super) struct LineIndex {
    blocks: Vec<Block>,
}
pub(super) fn starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    std::iter::once(0).chain(
        memchr::memchr2_iter(b'\r', b'\n', bytes).filter_map(move |at| {
            if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
                None
            } else {
                // With CRLF only the LF contributes the next line start.
                Some(at + 1)
            }
        }),
    )
}
impl LineIndex {
    fn build(offsets: impl IntoIterator<Item = usize>, first: usize) -> Vec<Block> {
        let mut result: Vec<Block> = Vec::new();
        let mut line = first;
        for offset in offsets {
            if let Some(last) = result.last_mut() {
                if last.relative.len() < BLOCK {
                    if let Ok(local) = u32::try_from(offset - last.base) {
                        last.longest = last.longest.max(local - last.relative.last().unwrap());
                        last.relative.push(local);
                        line += 1;
                        continue;
                    }
                }
            }
            result.push(Block {
                first: line,
                base: offset,
                relative: vec![0],
                longest: 0,
            });
            line += 1;
        }
        result
    }
    pub(super) fn new(text: &str) -> Self {
        Self {
            blocks: Self::build(starts(text), 0),
        }
    }
    pub(super) fn len(&self) -> usize {
        self.blocks.last().map_or(0, |b| b.first + b.relative.len())
    }
    fn block_at_line(&self, line: usize) -> usize {
        self.blocks
            .partition_point(|b| b.first <= line)
            .saturating_sub(1)
    }
    pub(super) fn get(&self, line: usize) -> Option<usize> {
        let b = self.blocks.get(self.block_at_line(line))?;
        b.relative.get(line - b.first).map(|&r| b.base + r as usize)
    }
    pub(super) fn line_at(&self, byte: usize) -> usize {
        let i = self
            .blocks
            .partition_point(|b| b.base <= byte)
            .saturating_sub(1);
        let b = &self.blocks[i];
        b.first
            + b.relative
                .partition_point(|&r| b.base + r as usize <= byte)
                .saturating_sub(1)
    }
    /// Maximum raw line span, including at most two newline bytes. No need to
    /// scan every byte or line just to size a scrollbar in a big unwrapped file.
    pub(super) fn longest_span(&self, text_len: usize) -> usize {
        self.blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let end = self.blocks.get(i + 1).map_or(text_len, |next| next.base);
                let last = b.base + *b.relative.last().unwrap() as usize;
                (b.longest as usize).max(end - last)
            })
            .max()
            .unwrap_or(0)
    }
    pub(super) fn replace(
        &mut self,
        old: Range<usize>,
        incoming: impl IntoIterator<Item = usize>,
        removed: usize,
        inserted: usize,
    ) {
        assert!(!old.is_empty() && old.end <= self.len());
        let first = self.block_at_line(old.start);
        let last = self.block_at_line(old.end - 1);
        let before = &self.blocks[first];
        let after = &self.blocks[last];
        let shifted = |p: usize| p - removed + inserted;
        let prefix = before.relative[..old.start - before.first]
            .iter()
            .map(|&r| before.base + r as usize);
        let suffix = after.relative[old.end - after.first..]
            .iter()
            .map(|&r| shifted(after.base + r as usize));
        let line = before.first;
        let mut replacement = Self::build(prefix.chain(incoming).chain(suffix), line);
        let old_end = after.first + after.relative.len();
        let next = replacement
            .last()
            .map_or(line, |b| b.first + b.relative.len());
        // Coalesce sparse neighbouring blocks after many line-boundary edits.
        // Packing a neighbouring block is bounded work and avoids one tiny
        // allocation per insertion when an edit crosses block boundaries.
        let mut tail_at = last + 1;
        let mut expected = next;
        if let Some(neighbor) = self.blocks.get(tail_at) {
            if let Some(tail) = replacement.last_mut() {
                if tail.relative.len() + neighbor.relative.len() <= BLOCK {
                    let neighbor_base = shifted(neighbor.base);
                    if u32::try_from(
                        neighbor_base + *neighbor.relative.last().unwrap() as usize - tail.base,
                    )
                    .is_ok()
                    {
                        for r in &neighbor.relative {
                            let local = (neighbor_base + *r as usize - tail.base) as u32;
                            tail.longest = tail.longest.max(local - tail.relative.last().unwrap());
                            tail.relative.push(local);
                        }
                        tail_at += 1;
                        // Original next untouched block now also includes neighbor's lines.
                        expected += neighbor.relative.len();
                    }
                }
            }
        }
        let source_end = self.blocks.get(tail_at).map_or(self.len(), |b| b.first);
        debug_assert!(source_end >= old_end);
        for b in &mut self.blocks[tail_at..] {
            b.first = b.first - source_end + expected;
            b.base = shifted(b.base);
        }
        self.blocks.splice(first..tail_at, replacement.drain(..));
        debug_assert!(!self.blocks.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexes_crlf_and_extremely_distant_lines_without_truncating() {
        let text = "one\r\ntwo\rthree\n\n";
        let l = LineIndex::new(text);
        assert_eq!(starts(text).collect::<Vec<_>>(), vec![0, 5, 9, 15, 16]);
        for (line, start) in starts(text).enumerate() {
            assert_eq!(l.get(line), Some(start));
            assert_eq!(l.line_at(start), line);
        }
        if let Ok(distant) = usize::try_from(u64::from(u32::MAX) + 10) {
            let index = LineIndex {
                blocks: LineIndex::build([0, 2, distant, distant + 5], 0),
            };
            assert_eq!(index.get(2), Some(distant));
            assert_eq!(index.line_at(distant + 2), 2);
            assert_eq!(index.longest_span(distant + 8), distant - 2);
        }
    }
}
