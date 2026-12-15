//! 바꾸면 판이 바뀌는 값: 대화 창이 그린 줄을 다시 쓸 수 있는지 볼 때 쓴다 (view.rs `transcript_rows`).
//!
//! - 값을 고칠 수 있게 꺼내면(`DerefMut`) 새 판을 받는다. 읽기만 하면(`Deref`) 그대로다. 그래서 고친 자리를 하나하나 적지 않아도 바뀐 것을
//!   놓치지 않는다 (고치지 않고 꺼내기만 해도 새 판이다: 다시 그릴 뿐 틀리지는 않는다)
//! - 판 번호는 프로그램 전체에서 하나씩 늘어난다: 서로 다른 값(다른 세션의 대화 글)이 같은 판을 갖지 않는다. 복제는 같은 판 (같은 값이다)
//! - [`TrackedVec`]: 값마다 판을 드는 목록 (대화 블록). 고칠 수 있게 꺼낸 값만 새 판이라, 글 조각 하나에 바뀐 블록만 다시 그린다

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// 새 판 번호 (판을 따로 드는 것들이 같이 쓴다: 본문 버퍼를 만든 판 …)
pub fn fresh() -> u64 {
    next()
}

#[derive(Clone)]
pub struct Tracked<T> {
    value: T,
    gen: u64,
}

impl<T> Tracked<T> {
    pub fn new(value: T) -> Self {
        Tracked { value, gen: next() }
    }

    /// 지금 판 (고칠 수 있게 꺼낼 때마다 바뀐다)
    pub fn generation(&self) -> u64 {
        self.gen
    }
}

impl<T: Default> Default for Tracked<T> {
    fn default() -> Self {
        Tracked::new(T::default())
    }
}

impl<T> From<T> for Tracked<T> {
    fn from(value: T) -> Self {
        Tracked::new(value)
    }
}

impl<T> Deref for Tracked<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Tracked<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.gen = next();
        &mut self.value
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Tracked<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Tracked<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<'a, T> IntoIterator for &'a Tracked<Vec<T>> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.value.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Tracked<Vec<T>> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.deref_mut().iter_mut()
    }
}

/// 값마다 판을 드는 목록. 읽기는 `Vec`처럼(`Deref`), 고치기는 아래 메서드로만: 고칠 수 있게 꺼낸 값은 새 판, 목록의 판은 무엇을 고치든 새 판.
/// 새로 넣은 값도 새 판이라, 값의 판이 같으면 같은 값이다 (자리가 옮겨져도)
#[derive(Clone)]
pub struct TrackedVec<T> {
    values: Vec<T>,
    gens: Vec<u64>,
    gen: u64,
}

impl<T> TrackedVec<T> {
    pub fn new() -> Self {
        TrackedVec { values: vec![], gens: vec![], gen: next() }
    }

    /// 목록의 판 (값 하나라도 고칠 수 있게 꺼내거나 넣고 빼면 바뀐다)
    pub fn generation(&self) -> u64 {
        self.gen
    }

    /// `i`째 값의 판
    pub fn generation_of(&self, i: usize) -> Option<u64> {
        self.gens.get(i).copied()
    }

    pub fn push(&mut self, v: T) {
        self.gen = next();
        self.values.push(v);
        self.gens.push(next());
    }

    pub fn insert(&mut self, i: usize, v: T) {
        self.gen = next();
        self.values.insert(i, v);
        self.gens.insert(i, next());
    }

    pub fn remove(&mut self, i: usize) -> T {
        self.gen = next();
        self.gens.remove(i);
        self.values.remove(i)
    }

    pub fn truncate(&mut self, n: usize) {
        self.gen = next();
        self.values.truncate(n);
        self.gens.truncate(n);
    }

    pub fn clear(&mut self) {
        self.truncate(0);
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.gen = next();
        let mut i = 0;
        let gens = &mut self.gens;
        self.values.retain(|v| {
            let k = keep(v);
            if !k {
                gens.remove(i);
            } else {
                i += 1;
            }
            k
        });
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        let v = self.values.get_mut(i)?;
        self.gen = next();
        self.gens[i] = next();
        Some(v)
    }

    pub fn last_mut(&mut self) -> Option<&mut T> {
        let i = self.values.len().checked_sub(1)?;
        self.get_mut(i)
    }

    /// `pick`(차례, 값)이 고른 값만 `f`로 고친다: 고른 값만 새 판 (다른 값의 판은 그대로). 고른 수
    pub fn update_where(&mut self, mut pick: impl FnMut(usize, &T) -> bool, mut f: impl FnMut(&mut T)) -> usize {
        let mut n = 0;
        for (i, v) in self.values.iter_mut().enumerate() {
            if pick(i, v) {
                f(v);
                self.gens[i] = next();
                n += 1;
            }
        }
        if n > 0 {
            self.gen = next();
        }
        n
    }

    /// 모든 값을 고칠 수 있게 (모두 새 판)
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.gen = next();
        for g in &mut self.gens {
            *g = next();
        }
        self.values.iter_mut()
    }
}

impl<T> Default for TrackedVec<T> {
    fn default() -> Self {
        TrackedVec::new()
    }
}

impl<T> From<Vec<T>> for TrackedVec<T> {
    fn from(values: Vec<T>) -> Self {
        let gens = values.iter().map(|_| next()).collect();
        TrackedVec { values, gens, gen: next() }
    }
}

impl<T> FromIterator<T> for TrackedVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> Self {
        it.into_iter().collect::<Vec<T>>().into()
    }
}

impl<T> Extend<T> for TrackedVec<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, it: I) {
        for v in it {
            self.push(v);
        }
    }
}

impl<T> Deref for TrackedVec<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.values
    }
}

impl<T, I: std::slice::SliceIndex<[T]>> std::ops::Index<I> for TrackedVec<T> {
    type Output = I::Output;
    fn index(&self, i: I) -> &I::Output {
        &self.values[i]
    }
}

/// 값 하나를 고칠 수 있게 (그 값만 새 판)
impl<T> std::ops::IndexMut<usize> for TrackedVec<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        self.get_mut(i).expect("index out of range")
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for TrackedVec<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.values.fmt(f)
    }
}

impl<T: PartialEq> PartialEq for TrackedVec<T> {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
    }
}

impl<'a, T> IntoIterator for &'a TrackedVec<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.values.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut TrackedVec<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_access_gives_a_new_generation() {
        let mut v: Tracked<Vec<u32>> = vec![1, 2].into();
        let g = v.generation();
        assert_eq!(v.len(), 2);
        let _ = v.iter().count();
        for _ in &v {}
        assert_eq!(v.generation(), g, "읽기만 하면 그대로");
        v.push(3);
        let g2 = v.generation();
        assert_ne!(g2, g, "고치면 새 판");
        v[0] = 9;
        assert_ne!(v.generation(), g2);
        let g3 = v.generation();
        for x in &mut v {
            *x += 1;
        }
        assert_ne!(v.generation(), g3, "고칠 수 있게 돌아도 새 판");
        let other: Tracked<Vec<u32>> = vec![].into();
        assert_ne!(other.generation(), v.generation(), "다른 값은 다른 판");
        assert_eq!(v.clone().generation(), v.generation(), "복제는 같은 판");
    }

    #[test]
    fn tracked_vec_gives_new_generations_only_to_what_changed() {
        let mut v: TrackedVec<u32> = vec![1, 2, 3].into();
        let (g, g0, g1) = (v.generation(), v.generation_of(0).unwrap(), v.generation_of(1).unwrap());
        assert_eq!(v.len(), 3);
        assert_eq!(v.iter().sum::<u32>(), 6);
        for _ in &v {}
        assert_eq!((v.generation(), v.generation_of(0).unwrap()), (g, g0), "읽기만 하면 그대로");
        *v.last_mut().unwrap() = 9;
        assert_ne!(v.generation(), g, "목록은 새 판");
        assert_eq!((v.generation_of(0).unwrap(), v.generation_of(1).unwrap()), (g0, g1), "고치지 않은 값은 그대로");
        let g2 = v.generation_of(2).unwrap();
        v[1] = 7;
        assert_ne!(v.generation_of(1).unwrap(), g1);
        assert_eq!(v.generation_of(2).unwrap(), g2);
        // 앞에 넣고 빼도 값의 판은 값을 따라간다
        v.insert(0, 5);
        assert_eq!(v.generation_of(1).unwrap(), g0);
        assert!(v.generation_of(0).unwrap() > g2, "넣은 값은 새 판");
        v.retain(|x| *x != 5);
        assert_eq!((v.generation_of(0).unwrap(), v.generation_of(2).unwrap(), v.len()), (g0, g2, 3));
        v.remove(0);
        assert_eq!(v.generation_of(1).unwrap(), g2);
        let all: Vec<u64> = (0..v.len()).map(|i| v.generation_of(i).unwrap()).collect();
        for x in &mut v {
            *x += 1;
        }
        assert!((0..v.len()).all(|i| v.generation_of(i).unwrap() != all[i]), "고칠 수 있게 돌면 모두 새 판");
        assert_eq!(v.clone().generation_of(0), v.generation_of(0), "복제는 같은 판");
        v.truncate(1);
        assert_eq!((v.len(), v.generation_of(1)), (1, None));
    }
}
