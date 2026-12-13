//! 바꾸면 판이 바뀌는 값: 대화 창이 그린 줄을 다시 쓸 수 있는지 볼 때 쓴다 (view.rs `transcript_rows`).
//!
//! - 값을 고칠 수 있게 꺼내면(`DerefMut`) 새 판을 받는다. 읽기만 하면(`Deref`) 그대로다. 그래서 고친 자리를 하나하나 적지 않아도 바뀐 것을
//!   놓치지 않는다 (고치지 않고 꺼내기만 해도 새 판이다: 다시 그릴 뿐 틀리지는 않는다)
//! - 판 번호는 프로그램 전체에서 하나씩 늘어난다: 서로 다른 값(다른 세션의 대화 글)이 같은 판을 갖지 않는다. 복제는 같은 판 (같은 값이다)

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
}
