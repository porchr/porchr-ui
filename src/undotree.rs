//! 입력창의 실행 취소 나무 (nvim undo.c와 같은 모양).
//!
//! 상태마다 글 전체와 그때 붙어 있던 그림 묶음을 둔다 (입력창 글은 작다, 그림은 같이 쓰는 고리라 싸다). 되돌린 뒤 새로 고치면 되돌렸던 상태는 지우지 않고 갈래로 남는다.
//! `u` `Ctrl+r`은 나무를 위·아래로 한 칸, `g-` `g+`는 바꾼 차례(nvim의 change number)로 갈래를 건너 간다.
//! 나무는 어느 글로 갈지와 그 바꾸기를 시작한 커서만 준다. 커서를 어디에 둘지는 `input.rs`가 정한다

/// 상태를 몇 개까지 두나 (처음 상태 빼고). 넘으면 가장 오래 쓰지 않은 갈래부터, 갈래가 없으면 가장 오래된 바꾸기를 버린다.
/// nvim의 undolevels와 같은 일이다 (nvim 기본값은 1000. 입력창은 글 전체를 두어 더 적게)
const MAX: usize = 200;

#[derive(Debug, Clone)]
struct Node {
    text: String,
    /// 바꾼 차례 (처음 상태는 0)
    seq: u64,
    /// 부모는 늘 자기보다 앞 칸에 있다 (만든 차례로 둔다)
    parent: Option<usize>,
    /// 이 상태를 만든 바꾸기를 시작할 때의 커서: 부모 글의 (줄, 줄 안 바이트)
    cursor: (usize, usize),
    /// `Ctrl+r`이 갈 아이: 마지막으로 지나온 갈래 (nvim은 그 갈래를 갈래 목록 맨 앞에 둔다)
    redo: Option<usize>,
    /// 이 갈래를 마지막으로 갈래 목록 맨 앞에 둔 때 (새로 만들 때·`g-` `g+`가 지날 때. nvim은 목록 맨 끝 갈래부터 버린다)
    used: u64,
    /// 이 상태의 입력에 붙어 있던 그림 (되돌리면 글과 같이 돌아온다: 글을 통째로 바꿀 때 그림도 통째로 바뀐다)
    images: Images,
}

/// 입력에 붙인 그림 묶음
pub type Images = Vec<std::sync::Arc<crate::attach::InputImage>>;

/// 한 칸 옮기기: 이 글로 간다. `cursor`는 그 사이 바꾸기를 시작할 때의 커서 (앞 글의 줄, 줄 안 바이트)
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub text: String,
    pub cursor: (usize, usize),
}

#[derive(Debug, Clone)]
pub struct UndoTree {
    /// 0은 늘 처음 상태 (뿌리)
    nodes: Vec<Node>,
    cur: usize,
    last_seq: u64,
    clock: u64,
}

impl Default for UndoTree {
    fn default() -> Self {
        UndoTree { nodes: vec![Node { text: String::new(), seq: 0, parent: None, cursor: (0, 0), redo: None, used: 0, images: vec![] }], cur: 0, last_seq: 0, clock: 0 }
    }
}

impl UndoTree {
    /// 지금 상태의 글
    pub fn text(&self) -> &str {
        &self.nodes[self.cur].text
    }

    /// 지금 상태의 그림 묶음
    pub fn images(&self) -> &Images {
        &self.nodes[self.cur].images
    }

    /// 지금 상태의 그림 묶음을 적는다 (글을 적을 때 같이)
    pub fn set_images(&mut self, images: Images) {
        self.nodes[self.cur].images = images;
    }

    /// 기록하지 않고 바뀐 글을 지금 상태로 삼는다 (그 바꾸기는 지금 상태를 만든 바꾸기와 같이 되돌린다)
    pub fn absorb(&mut self, text: &str) {
        self.nodes[self.cur].text = text.to_string();
    }

    /// 바꾸기 하나: 지금 상태 아래에 새 상태. 되돌렸던 아이들은 갈래로 남는다
    pub fn push(&mut self, text: String, cursor: (usize, usize)) {
        self.last_seq += 1;
        self.clock += 1;
        let i = self.nodes.len();
        self.nodes.push(Node { text, seq: self.last_seq, parent: Some(self.cur), cursor, redo: None, used: self.clock, images: vec![] });
        self.nodes[self.cur].redo = Some(i);
        self.cur = i;
        self.trim();
    }

    /// `u`: 부모로. 처음 상태면 None
    pub fn undo(&mut self) -> Option<Step> {
        let c = self.cur;
        let p = self.nodes[c].parent?;
        self.nodes[p].redo = Some(c);
        self.cur = p;
        Some(Step { text: self.nodes[p].text.clone(), cursor: self.nodes[c].cursor })
    }

    /// `Ctrl+r`: 마지막으로 지나온 아이로. 없으면 None
    pub fn redo(&mut self) -> Option<Step> {
        let c = self.nodes[self.cur].redo?;
        self.cur = c;
        Some(Step { text: self.nodes[c].text.clone(), cursor: self.nodes[c].cursor })
    }

    /// `g-`(step < 0)·`g+`: 바꾼 차례로 |step|칸. 지나는 칸들을 차례로 준다 (갈래가 갈리는 곳까지 되돌리고 거기서 다시 한다).
    /// 더 갈 곳이 없으면 None
    pub fn time(&mut self, step: isize) -> Option<Vec<Step>> {
        let seq = self.nodes[self.cur].seq;
        let n = step.unsigned_abs() as u64;
        let target = if step < 0 {
            self.nodes[self.cur].parent?;
            // 그 차례가 버려졌으면 그 앞에서 가장 가까운 것, 그것도 없으면 처음 상태
            let t = seq.saturating_sub(n);
            self.nearest(|s| s <= t, true).unwrap_or(0)
        } else {
            // 넘으면 가장 나중 상태
            let t = seq.saturating_add(n);
            self.nearest(|s| s >= t, false).or_else(|| self.nearest(|s| s > seq, true))?
        };
        let mut up = vec![target];
        while let Some(p) = self.nodes[*up.last().unwrap()].parent {
            up.push(p);
        }
        let mut steps = vec![];
        while !up.contains(&self.cur) {
            steps.extend(self.undo());
        }
        let at = up.iter().position(|&i| i == self.cur).unwrap_or(0);
        for &i in up[..at].iter().rev() {
            self.nodes[self.cur].redo = Some(i);
            self.clock += 1;
            self.nodes[i].used = self.clock;
            steps.extend(self.redo());
        }
        Some(steps)
    }

    /// 차례가 `ok`인 상태 중 차례가 가장 큰 것(`max`) 또는 가장 작은 것
    fn nearest(&self, ok: impl Fn(u64) -> bool, max: bool) -> Option<usize> {
        let it = self.nodes.iter().enumerate().filter(|(_, n)| ok(n.seq));
        if max {
            it.max_by_key(|(_, n)| n.seq).map(|(i, _)| i)
        } else {
            it.min_by_key(|(_, n)| n.seq).map(|(i, _)| i)
        }
    }

    /// 상태가 너무 많으면 버린다: 처음 상태 바로 아래 갈래 중 지금 상태로 가는 길이 아니고 가장 오래 쓰지 않은 것을 통째로,
    /// 갈래가 없으면 처음 상태를 버리고 그 아이가 처음 상태가 된다 (nvim u_savecommon의 버리기와 같은 차례)
    fn trim(&mut self) {
        while self.nodes.len() > MAX + 1 {
            let mut path = vec![self.cur];
            while let Some(p) = self.nodes[*path.last().unwrap()].parent {
                path.push(p);
            }
            let kids: Vec<usize> = (0..self.nodes.len()).filter(|&i| self.nodes[i].parent == Some(0)).collect();
            let drop = if kids.len() > 1 {
                kids.into_iter().filter(|k| !path.contains(k)).min_by_key(|&k| self.nodes[k].used).unwrap_or(0)
            } else {
                0
            };
            // 부모가 늘 앞 칸이라 앞에서부터 한 번 훑으면 버리는 것의 아래가 모두 버려진다
            let mut keep = vec![true; self.nodes.len()];
            if drop != 0 {
                for i in drop..self.nodes.len() {
                    keep[i] = i != drop && self.nodes[i].parent.is_none_or(|p| keep[p]);
                }
            } else {
                keep[0] = false;
            }
            self.compact(&keep);
        }
    }

    fn compact(&mut self, keep: &[bool]) {
        let mut map = vec![usize::MAX; keep.len()];
        let mut j = 0;
        for (i, k) in keep.iter().enumerate() {
            if *k {
                map[i] = j;
                j += 1;
            }
        }
        let old = std::mem::take(&mut self.nodes);
        for (i, mut n) in old.into_iter().enumerate() {
            if !keep[i] {
                continue;
            }
            // 버린 부모의 아이는 새 처음 상태다
            n.parent = n.parent.filter(|p| keep[*p]).map(|p| map[p]);
            n.redo = n.redo.filter(|r| keep[*r]).map(|r| map[r]);
            self.nodes.push(n);
        }
        self.cur = map[self.cur];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(first: &str) -> UndoTree {
        let mut t = UndoTree::default();
        t.absorb(first);
        t
    }

    fn texts(steps: &[Step]) -> Vec<&str> {
        steps.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn a_change_after_undo_keeps_the_undone_branch_and_time_crosses_it() {
        // x → u → ~ (nvim `xu~`): 차례 1 "bc"는 갈래로 남는다
        let mut t = tree("abc");
        t.push("bc".into(), (0, 0));
        assert_eq!(t.undo().map(|s| s.text), Some("abc".into()));
        t.push("Abc".into(), (0, 0));
        assert_eq!(t.redo(), None, "새로 고친 곳은 잎이다");
        let s = t.time(-1).unwrap();
        assert_eq!(texts(&s), ["abc", "bc"], "g-: 갈래가 갈리는 곳까지 되돌리고 거기서 다시 한다");
        assert_eq!(t.text(), "bc");
        assert_eq!(texts(&t.time(-1).unwrap()), ["abc"]);
        assert_eq!(t.time(-1), None, "처음 상태에서 g-");
        assert_eq!(texts(&t.time(2).unwrap()), ["Abc"], "2g+: 차례 2");
        assert_eq!(t.time(1), None, "가장 나중 상태에서 g+");
    }

    #[test]
    fn redo_follows_the_branch_time_went_through() {
        let mut t = tree("abc");
        t.push("bc".into(), (0, 0));
        t.undo();
        t.push("Abc".into(), (0, 0));
        t.time(-1);
        t.undo();
        assert_eq!(t.redo().map(|s| s.text), Some("bc".into()), "g-가 지난 갈래로 다시 한다 (nvim `xu~g-u<C-r>`)");
        // 그 갈래에서 또 고치고 두 번 되돌리면 Ctrl+r도 그 길로
        t.push("c".into(), (0, 0));
        t.undo();
        t.undo();
        assert_eq!(t.redo().map(|s| s.text), Some("bc".into()));
        assert_eq!(t.redo().map(|s| s.text), Some("c".into()));
    }

    #[test]
    fn time_past_the_ends_goes_to_the_first_or_newest_state() {
        let mut t = tree("a");
        t.push("ab".into(), (0, 1));
        t.push("abc".into(), (0, 2));
        assert_eq!(texts(&t.time(-9).unwrap()), ["ab", "a"]);
        assert_eq!(texts(&t.time(9).unwrap()), ["ab", "abc"]);
    }

    #[test]
    fn steps_carry_the_cursor_where_the_change_began() {
        let mut t = tree("x");
        t.push("ax".into(), (0, 0));
        t.push("abx".into(), (0, 1));
        assert_eq!(t.undo(), Some(Step { text: "ax".into(), cursor: (0, 1) }), "되돌리기: 되돌린 바꾸기의 시작 커서");
        assert_eq!(t.redo(), Some(Step { text: "abx".into(), cursor: (0, 1) }), "다시 하기도 같은 커서 (nvim uh_cursor)");
    }

    #[test]
    fn too_many_states_drop_the_oldest_branch_first_then_the_oldest_change() {
        let mut t = tree("0");
        // 처음 상태 아래 갈래 둘: "old"(차례 1)는 되돌린 갈래
        t.push("old".into(), (0, 0));
        t.undo();
        for i in 1..=MAX {
            t.push(format!("{i}"), (0, 0));
        }
        assert_eq!(t.nodes.len(), MAX + 1, "갈래 old를 먼저 버렸다");
        assert!(t.nodes.iter().all(|n| n.text != "old"));
        assert_eq!(t.nodes[0].text, "0", "처음 상태는 그대로");
        t.push("next".into(), (0, 0));
        assert_eq!(t.nodes.len(), MAX + 1);
        assert_eq!(t.nodes[0].text, "1", "갈래가 없으면 가장 오래된 바꾸기를 버린다");
        assert!(t.nodes[0].parent.is_none());
        // 끝까지 되돌리면 새 처음 상태, g-도 거기서 멈춘다
        while t.undo().is_some() {}
        assert_eq!(t.text(), "1");
        assert_eq!(t.time(-1), None);
        assert_eq!(texts(&t.time(1).unwrap()), ["2"]);
    }

    #[test]
    fn the_branch_dropped_first_is_the_one_least_recently_gone_through() {
        // 처음 상태 아래 a(차례 1)·b(차례 2). g-로 a를 지나면 b가 가장 오래 쓰지 않은 갈래다 (차례로는 a가 앞서도)
        let mut t = tree("0");
        t.push("a".into(), (0, 0));
        t.undo();
        t.push("b".into(), (0, 0));
        assert_eq!(texts(&t.time(-1).unwrap()), ["0", "a"]);
        t.undo();
        for i in 1..MAX {
            t.push(format!("{i}"), (0, 0));
        }
        assert_eq!(t.nodes.len(), MAX + 1, "갈래 b를 버렸다");
        assert!(t.nodes.iter().any(|n| n.text == "a"));
        assert!(t.nodes.iter().all(|n| n.text != "b"));
    }
}
