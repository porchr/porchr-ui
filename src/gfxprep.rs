//! 그림을 보낼 모양으로 고치는 무거운 일을 그리는 길 밖에서 한다: tmux 안 글 위 그림의 fill·cover·큰 contain은 상자 크기마다 GIF의
//! 모든 프레임을 풀고 늘이고 PNG로 다시 쓴다 (graphics.rs `reshape`, 프레임이 많으면 몇백 ms). 전에는 그리는 중에 해서 그동안 화면이
//! 멈췄다.
//!
//! 일꾼 스레드 하나가 가장 나중에 부탁한 것부터 한다 (창 크기를 끄는 동안 쌓인 옛 크기는 그 사이 `cancel`된다). 끝나면 `wake`로
//! 그리는 쪽을 깨운다. 그동안 그 그림은 보내지 않은 채로 남는다 (자리 글자 칸은 비어 보인다). 고친 것은 그 그림·크기를 쓰는 동안 담아
//! 둔다 (다시 붙어 다시 보낼 때 또 고치지 않게)

use crate::graphics::{Frame, Picture, Shape};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};

/// 고칠 그림 하나: 그림, 상자 칸 크기, 모양
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub uid: u64,
    pub cols: u16,
    pub rows: u16,
    pub shape: Shape,
}

struct Job {
    key: Key,
    pic: Arc<Picture>,
    cell: (u16, u16),
}

#[derive(Default)]
struct State {
    /// 부탁한 차례 (뒤가 나중)
    jobs: Vec<Job>,
    /// 부탁했고 취소하지 않은 것 (일꾼이 끝낸 결과를 둘지)
    wanted: HashSet<Key>,
    /// 고친 것: 칸 픽셀 크기와 프레임
    done: HashMap<Key, ((u16, u16), Arc<Vec<Frame>>)>,
    /// 일꾼이 지금 하는 것 (다시 부탁하지 않게)
    running: Option<(Key, (u16, u16))>,
    /// 일꾼이 한 일 수 (시험)
    runs: usize,
    /// 시험: 일꾼이 꺼낸 뒤 고치기 전에 기다린다
    #[cfg(test)]
    hold: bool,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

/// 그리는 쪽을 깨운다 (main.rs: 루프가 다시 그린다)
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Prep {
    shared: Shared,
    wake: Wake,
    started: bool,
}

impl std::fmt::Debug for Prep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prep").field("started", &self.started).finish()
    }
}

impl Prep {
    pub fn new(wake: Wake) -> Prep {
        Prep { shared: Arc::new((Mutex::new(State::default()), Condvar::new())), wake, started: false }
    }

    /// 고친 프레임 (그 칸 픽셀 크기로). 없으면 일을 부탁하고(이미 부탁했으면 그대로) None
    pub fn get_or_ask(&mut self, key: Key, pic: &Arc<Picture>, cell: (u16, u16)) -> Option<Arc<Vec<Frame>>> {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((c, frames)) = st.done.get(&key) {
            if *c == cell {
                return Some(frames.clone());
            }
            st.done.remove(&key);
        }
        if st.jobs.iter().any(|j| j.key == key && j.cell == cell) || st.running == Some((key, cell)) {
            // 하는 중인 것을 취소했다가 다시 부탁했으면 끝난 것을 둔다
            st.wanted.insert(key);
            return None;
        }
        st.jobs.retain(|j| j.key != key);
        st.wanted.insert(key);
        st.jobs.push(Job { key, pic: pic.clone(), cell });
        cv.notify_one();
        drop(st);
        self.start();
        None
    }

    /// 아직 고치는 중인가 (부탁했고 끝나지 않았다)
    pub fn pending(&self, key: &Key) -> bool {
        let st = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        st.wanted.contains(key) && !st.done.contains_key(key)
    }

    /// 그 그림·크기를 더 쓰지 않는다: 부탁을 빼고 담아 둔 것을 버린다 (일꾼이 하는 중이면 끝난 뒤 버린다)
    pub fn cancel(&mut self, key: &Key) {
        let mut st = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        st.jobs.retain(|j| j.key != *key);
        st.wanted.remove(key);
        st.done.remove(key);
    }

    /// 모두 버린다 (터미널을 떠날 때). 일꾼이 하는 중인 것은 끝난 뒤 버린다
    pub fn clear(&mut self) {
        let mut st = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        let (running, runs) = (st.running, st.runs);
        #[cfg(test)]
        let hold = st.hold;
        *st = State::default();
        st.running = running;
        st.runs = runs;
        #[cfg(test)]
        {
            st.hold = hold;
        }
    }

    /// 시험: 일꾼을 띄우지 않고 부탁만 쌓는다 (`go`로 띄운다)
    #[cfg(test)]
    pub fn held(wake: Wake) -> Prep {
        Prep { started: true, ..Prep::new(wake) }
    }

    #[cfg(test)]
    pub fn go(&mut self) {
        self.started = false;
        self.start();
    }

    /// 시험: 일꾼이 꺼낸 뒤 고치기 전에 붙잡는다·놓는다
    #[cfg(test)]
    pub fn set_hold(&self, hold: bool) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap_or_else(|e| e.into_inner()).hold = hold;
        cv.notify_all();
    }

    #[cfg(test)]
    pub fn runs(&self) -> usize {
        self.shared.0.lock().unwrap_or_else(|e| e.into_inner()).runs
    }

    fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let spawned = std::thread::Builder::new().name("porchr-gfxprep".into()).spawn(move || work(shared, wake));
        if spawned.is_err() {
            self.started = false;
        }
    }
}

fn work(shared: Shared, wake: Wake) {
    let (lock, cv) = &*shared;
    loop {
        let job = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(j) = st.jobs.pop() {
                    st.running = Some((j.key, j.cell));
                    break j;
                }
                st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        #[cfg(test)]
        {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            while st.hold {
                st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        }
        let frames = crate::graphics::reshape(&job.pic, job.key.shape, job.key.cols, job.key.rows, job.cell);
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.running = None;
        st.runs += 1;
        // 그동안 취소했거나 다른 칸 크기로 다시 부탁했으면 버린다
        if st.wanted.contains(&job.key) && !st.jobs.iter().any(|j| j.key == job.key) {
            st.done.insert(job.key, (job.cell, Arc::new(frames)));
            drop(st);
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::{Frame, Src};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn png(w: u32, h: u32) -> Vec<u8> {
        crate::image_api::encode_png(&image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255]))).unwrap()
    }

    fn pic(uid: u64, frames: usize) -> Arc<Picture> {
        Arc::new(Picture { uid, path: String::new(), width: 40, height: 20, frames: (0..frames).map(|_| Frame { png: png(40, 20), delay_ms: 50 }).collect() })
    }

    fn wait_until(f: impl Fn() -> bool) {
        let start = std::time::Instant::now();
        while !f() {
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "시간 넘김");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// 부탁하면 뒤에서 고치고 깨운다. 고친 것은 다시 부탁해도 그대로 (칸 크기가 바뀌면 다시)
    #[test]
    fn reshapes_in_background_and_wakes() {
        static WOKE: AtomicUsize = AtomicUsize::new(0);
        let mut p = Prep::new(Arc::new(|| {
            WOKE.fetch_add(1, Ordering::SeqCst);
        }));
        let key = Key { uid: 1, cols: 4, rows: 2, shape: Shape::Cut(Src::full(40, 20)) };
        let pic = pic(1, 3);
        assert!(p.get_or_ask(key, &pic, (10, 20)).is_none(), "처음에는 없다 (부탁만)");
        assert!(p.get_or_ask(key, &pic, (10, 20)).is_none(), "두 번 부탁해도 일은 하나");
        wait_until(|| WOKE.load(Ordering::SeqCst) == 1);
        let frames = p.get_or_ask(key, &pic, (10, 20)).expect("끝났다");
        assert_eq!(frames.len(), 3);
        assert_eq!(p.runs(), 1, "두 번 부탁해도 한 번만 고쳤다");
        let img = image::load_from_memory(&frames[0].png).unwrap();
        assert_eq!((img.width(), img.height()), (40, 40), "상자 픽셀(4×10, 2×20)로");
        assert!(!p.pending(&key));
        assert!(p.get_or_ask(key, &pic, (8, 16)).is_none(), "칸 크기가 바뀌면 다시 고친다");
        assert!(p.pending(&key));
        wait_until(|| WOKE.load(Ordering::SeqCst) == 2);
        p.cancel(&key);
        assert!(!p.pending(&key));
        assert!(p.get_or_ask(key, &pic, (8, 16)).is_none(), "취소한 것은 버렸다");
    }

    /// 일꾼이 하는 중에 같은 것을 다시 부탁해도 다시 하지 않고, 끝난 것을 버리지 않는다. 하는 중인 것을 취소했다가 다시 부탁해도 남는다
    #[test]
    fn asking_while_running_keeps_the_result() {
        static WOKE: AtomicUsize = AtomicUsize::new(0);
        let mut p = Prep::new(Arc::new(|| {
            WOKE.fetch_add(1, Ordering::SeqCst);
        }));
        p.set_hold(true);
        let one = pic(1, 2);
        let key = Key { uid: 1, cols: 8, rows: 4, shape: Shape::Cut(Src::full(40, 20)) };
        assert!(p.get_or_ask(key, &one, (10, 20)).is_none());
        wait_until(|| p.shared.0.lock().unwrap().running.is_some());
        for _ in 0..5 {
            assert!(p.get_or_ask(key, &one, (10, 20)).is_none());
        }
        assert!(p.shared.0.lock().unwrap().jobs.is_empty(), "하는 중인 것을 다시 쌓지 않는다");
        p.cancel(&key);
        assert!(p.get_or_ask(key, &one, (10, 20)).is_none(), "취소했다가 다시 부탁");
        assert!(p.pending(&key));
        p.set_hold(false);
        wait_until(|| WOKE.load(Ordering::SeqCst) > 0);
        assert!(p.get_or_ask(key, &one, (10, 20)).is_some(), "끝난 것이 남았다");
        assert_eq!(p.runs(), 1);
    }
}
