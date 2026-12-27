//! Topological lanes shared by the terminal view and plain-text graph.
//! Each occupied column ends at one specific visible parent. Two columns
//! targeting the same commit meet on that commit, never on an earlier row.
use super::Entry;
use std::collections::HashMap;

const MAX_LANES: usize = 32;

#[derive(Clone, Debug, Default)]
pub struct GraphNode {
    pub(super) parents: Vec<String>,
    pub(super) position: Option<usize>,
    pub(super) boundary: bool,
    pub refs: String,
    pub author: String,
    pub date: String,
    pub lane: usize,
    pub cells: Vec<Cell>,
    pub hidden: usize,
    pub overflow: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub mark: char,
    pub below: char,
    /// Lane that supplies the colour of the horizontal stroke to the right.
    pub link: Option<usize>,
}

impl GraphNode {
    pub fn merge(&self) -> bool {
        self.parents.len() > 1
    }

    fn symbol(&self) -> char {
        if self.boundary {
            '◇'
        } else if self.merge() {
            '◉'
        } else if self.parents.is_empty() {
            '◆'
        } else {
            '●'
        }
    }

    fn text(&self) -> String {
        let mut line = String::new();
        for cell in &self.cells {
            line.push(cell.mark);
            line.push(if cell.link.is_some() { '─' } else { ' ' });
        }
        if self.overflow {
            line.push_str("… ");
        }
        if self.hidden != 0 {
            line.push_str(&format!("⋮{} ", self.hidden));
        }
        line
    }
}

fn vacant(lanes: &[Option<usize>], used: &[bool; MAX_LANES]) -> usize {
    lanes
        .iter()
        .enumerate()
        .position(|(i, v)| v.is_none() && !used[i])
        .unwrap_or(lanes.len())
}

pub fn layout<'a>(entries: impl IntoIterator<Item = &'a mut Entry>) {
    let mut entries = entries.into_iter().collect::<Vec<_>>();
    let positions = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.node.is_some())
        .map(|(i, e)| (e.oid.clone(), i))
        .collect::<HashMap<_, _>>();
    let mut lanes = Vec::<Option<usize>>::new();
    let mut next = 0;
    for (row, entry) in entries.iter_mut().enumerate() {
        let Some(node) = &mut entry.node else {
            continue;
        };
        node.cells.clear();
        node.overflow = false;
        node.hidden = node.position.map_or(0, |pos| pos.saturating_sub(next));
        if let Some(pos) = node.position {
            next = pos + 1;
        }

        let mut ends = [false; MAX_LANES];
        let mut starts = [false; MAX_LANES];
        for (i, target) in lanes.iter_mut().enumerate() {
            if *target == Some(row) {
                ends[i] = true;
                *target = None;
            }
        }
        let lane = ends
            .iter()
            .position(|&x| x)
            .unwrap_or_else(|| vacant(&lanes, &ends));
        node.lane = lane;
        if lane == MAX_LANES {
            node.overflow = true;
        } else {
            if lane == lanes.len() {
                lanes.push(None);
            }
            // A side parent cannot reuse an incoming stroke on the same row.
            ends[lane] = true;
        }
        let mut missing = false;
        if node.position.is_some() && !node.boundary && !node.overflow {
            for (p, id) in node.parents.iter().enumerate() {
                let Some(&target) = positions.get(id).filter(|&&i| i > row) else {
                    missing = true;
                    continue;
                };
                let col = if p == 0 { lane } else { vacant(&lanes, &ends) };
                if col == MAX_LANES {
                    node.overflow = true;
                    break;
                }
                if col == lanes.len() {
                    lanes.push(None);
                }
                lanes[col] = Some(target);
                starts[col] = true;
            }
        }
        let mut left = lane;
        let mut right = lane;
        for i in 0..lanes.len() {
            if starts[i] || ends[i] {
                left = left.min(i);
                right = right.max(i);
            }
        }
        for (i, target) in lanes.iter().enumerate() {
            let mark = if i == lane {
                node.symbol()
            } else if ends[i] {
                if i == left {
                    '╰'
                } else if i == right {
                    '╯'
                } else {
                    '┴'
                }
            } else if starts[i] {
                if i == left {
                    '╭'
                } else if i == right {
                    '╮'
                } else {
                    '┬'
                }
            } else if target.is_some() {
                '│'
            } else if left < i && i < right {
                '─'
            } else {
                ' '
            };
            let below = if target.is_some() {
                '│'
            } else if i == lane && missing {
                '┊'
            } else {
                ' '
            };
            let link = (left <= i && i < right).then_some(if i < lane { left } else { right });
            node.cells.push(Cell { mark, below, link });
        }
        if lane == MAX_LANES {
            node.cells.push(Cell {
                mark: node.symbol(),
                below: ' ',
                link: None,
            });
        }
        entry.graph = node.text();
        while lanes.last() == Some(&None) {
            lanes.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commits(parents: &[&[usize]]) -> Vec<Entry> {
        parents
            .iter()
            .enumerate()
            .map(|(i, parents)| Entry {
                oid: i.to_string(),
                node: Some(Box::new(GraphNode {
                    position: Some(i),
                    parents: parents.iter().map(usize::to_string).collect(),
                    ..Default::default()
                })),
                ..Default::default()
            })
            .collect()
    }

    fn below(entry: &Entry) -> String {
        entry
            .node
            .as_ref()
            .unwrap()
            .cells
            .iter()
            .map(|c| c.below)
            .collect()
    }

    #[test]
    fn lanes_meet_at_the_common_parent_and_continue_through_metadata() {
        let mut rows = commits(&[&[2, 1], &[3], &[3], &[]]);
        layout(&mut rows);
        let lines: Vec<_> = rows.iter().map(|e| e.graph.trim_end()).collect();
        assert_eq!(lines, ["◉─╮", "│ ●", "● │", "◆─╯"]);
        assert_eq!(
            rows.iter().map(below).collect::<Vec<_>>(),
            ["││", "││", "││", "  "]
        );
    }

    #[test]
    fn octopus_preserves_each_parent_and_its_lane() {
        let mut rows = commits(&[&[3, 1, 2], &[4], &[4], &[4], &[]]);
        layout(&mut rows);
        assert_eq!(rows[0].graph.trim_end(), "◉─┬─╮");
        assert_eq!(rows[4].graph.trim_end(), "◆─┴─╯");
        assert_eq!(below(&rows[3]), "│││");
    }

    #[test]
    fn relayout_after_filtering_does_not_invent_direct_ancestry() {
        let mut rows = commits(&[&[1], &[2], &[]]);
        layout(&mut rows);
        rows.remove(1);
        layout(&mut rows);
        assert_eq!(below(&rows[0]), "┊");
        assert_eq!(rows[1].graph.trim_end(), "◆ ⋮1");
    }

    #[test]
    fn shallow_boundaries_and_date_order_do_not_draw_spurious_edges() {
        let mut rows = commits(&[&[1], &[2], &[]]);
        for row in &mut rows {
            row.node.as_mut().unwrap().position = None;
        }
        rows[1].node.as_mut().unwrap().boundary = true;
        layout(&mut rows);
        assert_eq!(below(&rows[0]), " ");
        assert_eq!(rows[1].graph.trim_end(), "◇");
        assert_eq!(below(&rows[1]), " ");
    }
}
