//! Parse Git's working-tree markers as byte ranges. Clean regions and line
//! endings must survive unchanged, including a final line without a newline.
use std::ops::Range;

#[derive(Debug)]
pub struct Block {
    pub line: usize,
    pub full: Range<usize>,
    pub left: Range<usize>,
    pub right: Range<usize>,
    pub base: Option<Range<usize>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    Left,
    Right,
    Both,
}

fn marker(line: &str, width: usize) -> Option<u8> {
    let line = line.trim_end_matches(['\n', '\r']).as_bytes();
    let first = *line.first()?;
    (matches!(first, b'<' | b'|' | b'=' | b'>')
        && line.get(..width)?.iter().all(|c| *c == first)
        && line.get(width).is_none_or(|c| c.is_ascii_whitespace()))
    .then_some(first)
}

pub(super) fn markers(text: &str, width: usize) -> bool {
    text.lines()
        .any(|line| matches!(marker(line, width), Some(b'<' | b'>')))
}

// Fail closed for incomplete, nested or unexpected markers. A manually
// edited file can still be reviewed as a whole in the external editor.
pub(super) fn parse(text: &str, width: usize) -> Option<Vec<Block>> {
    let mut result = Vec::new();
    let mut offset = 0;
    let mut active: Option<Block> = None;
    for (number, line) in text.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.len();
        let Some(kind) = marker(line, width) else {
            continue;
        };
        match kind {
            b'<' if active.is_none() => {
                active = Some(Block {
                    line: number + 1,
                    full: start..offset,
                    left: offset..offset,
                    right: 0..0,
                    base: None,
                });
            }
            b'|' => {
                let b = active.as_mut()?;
                if b.base.is_some() || b.right.start != 0 {
                    return None;
                }
                b.left.end = start;
                b.base = Some(offset..offset);
            }
            b'=' if active.is_some() => {
                let b = active.as_mut()?;
                if b.right.start != 0 {
                    return None;
                }
                b.base.as_mut().unwrap_or(&mut b.left).end = start;
                b.right = offset..offset;
            }
            b'=' => (), // A Markdown underline outside a conflict.
            b'>' => {
                let mut b = active.take()?;
                if b.right.start == 0 {
                    return None;
                }
                b.right.end = start;
                b.full.end = offset;
                result.push(b);
            }
            _ => return None,
        }
    }
    active.is_none().then_some(result)
}

pub(super) fn compose(source: &str, blocks: &[Block], picks: &[Option<Take>]) -> String {
    let mut out = String::new();
    let mut offset = 0;
    for (block, pick) in blocks.iter().zip(picks) {
        out.push_str(&source[offset..block.full.start]);
        match pick {
            None => out.push_str(&source[block.full.clone()]),
            Some(take) => {
                if *take != Take::Right {
                    out.push_str(&source[block.left.clone()]);
                }
                if *take != Take::Left {
                    out.push_str(&source[block.right.clone()]);
                }
            }
        }
        offset = block.full.end;
    }
    out.push_str(&source[offset..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combine_diff3_and_empty_sides_preserves_crlf_and_tail() {
        let input = "前\r\n<<<<<<< HEAD\r\nL\r\n||||||| base\r\nB\r\n=======\r\nR\r\n>>>>>>> tip\r\nmiddle\r\n<<<<<<< HEAD\r\n=======\r\ntwo\r\n>>>>>>> tip\r\nlast";
        let blocks = parse(input, 7).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(&input[blocks[0].base.clone().unwrap()], "B\r\n");
        assert_eq!(
            compose(input, &blocks, &[Some(Take::Both), Some(Take::Left)]),
            "前\r\nL\r\nR\r\nmiddle\r\nlast"
        );
        assert_eq!(compose(input, &blocks, &[None, None]), input);
        assert!(parse("<<<<<<< nested\n<<<<<<< HEAD\n=======\n>>>>>>> end", 7).is_none());
        assert!(parse("<<<<<<< HEAD\n=======\n", 7).is_none());
        assert!(parse("=======\nordinary", 7).unwrap().is_empty());
        assert_eq!(parse("<<< left\na\n===\nb\n>>> right", 3).unwrap().len(), 1);
    }
}
