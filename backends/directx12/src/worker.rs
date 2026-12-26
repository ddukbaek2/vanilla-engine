//==============================================================================
//! 뒤에서 짓는 일꾼. (꾸러미 읽기와 파이프라인 짓기)
//! - 지을 것 하나가 자리(BuildSlot) 하나다. 자리는 지을 일을 들고 있다가, 먼저 온 스레드가 그 일을 하고 결과를 담는다. 그래서 같은 것을 두 번 짓지 않는다.
//! - 그리는 스레드가 아직 시작하지 않은 자리를 기다리면 줄이 돌아오기를 기다리지 않고 스스로 짓는다. 이미 짓는 중인 것만 끝나기를 기다린다.
//! - 줄은 둘이다. 게임이 청한 것(맡긴 프로그램과 그 파이프라인)이 앞이고, 꾸러미를 보고 미리 짓는 것은 뒤다.
//! - 스레드 몇 개가 나눠 한다. 첫 일을 받을 때 세운다. 등급은 그리는 스레드보다 한 단계 낮다. (THREAD_PRIORITY_BELOW_NORMAL, 그리는 스레드의 몫을 빼앗지 않는다)
//! - 일은 장치를 붙들고 있다. 윈도우는 같은 GPU 의 장치를 하나만 두므로, 잃은 장치를 붙든 일이 남아 있으면 새로 지어도 잃은 그 장치를 다시 받는다. 그래서 장치를 버릴 때는 stop 으로 줄을 비우고 하던 일이 끝나기까지 기다린다. (게임을 끄는 때에 드라이버 안에서 짓던 스레드가 끊기지도 않는다)
//! - 여기의 자리와 줄은 backends/metal/src/worker.rs 와 같은 꼴이다. 다른 것은 스레드의 등급과 stop 뿐이다.
//==============================================================================
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// 일꾼의 수. (파이프라인 하나가 수십 ms 까지 걸려 여럿이 나눠 짓는다, 그리는 스레드의 몫은 남긴다)
const WORKER_COUNT: usize = 3;

//==============================================================================
/// 자물쇠 쥐기. (쥔 채 멈춘 스레드가 있어도 담긴 것은 온전하다)
//==============================================================================
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

//==============================================================================
/// 그리는 스레드가 짓느라 멈춘 시간 적기. (환경 변수 VANILLA_DIRECTX12_BUILD_LOG=1 일 때만)
///
/// # 인자
/// - `kind_name`: 지은 것의 갈래. (셰이더, 맡긴 셰이더, 파이프라인, 네모)
/// - `label`: 이름.
/// - `start_instant`: 멈춘 때.
//==============================================================================
pub(crate) fn log_build(kind_name: &str, label: &str, start_instant: Instant) {
	static IS_BUILD_LOGGED: OnceLock<bool> = OnceLock::new();
	if *IS_BUILD_LOGGED.get_or_init(|| std::env::var("VANILLA_DIRECTX12_BUILD_LOG").is_ok_and(|value| value == "1")) {
		eprintln!("DirectX 12 장치: 그리는 스레드가 {} '{}' 을 짓느라 {:.2} ms 멈췄습니다.", kind_name, label, start_instant.elapsed().as_secs_f64() * 1000.0);
	}
}

/// 급한 정도.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuildPriority {
	/// 게임이 청한 것.
	Requested,
	/// 꾸러미를 보고 미리 짓는 것.
	Ahead,
}

/// 짓기의 결과.
pub(crate) type BuildResult<T> = Result<T, String>;

/// 지을 일.
type BuildJob<T> = Box<dyn FnOnce() -> BuildResult<T> + Send>;

/// 자리의 상태.
enum BuildState<T> {
	/// 아직 아무도 시작하지 않았다.
	Waiting(BuildJob<T>),
	/// 어느 스레드가 짓는 중이다.
	Running,
	/// 끝났다.
	Done(BuildResult<T>),
}

/// 지을 것 하나의 자리.
pub(crate) struct BuildSlot<T> {
	state: Mutex<BuildState<T>>,
	is_done: Condvar,
}

impl<T: Clone> BuildSlot<T> {
	//==============================================================================
	/// 지을 일을 든 자리. (run 이나 wait 를 부르기 전에는 시작하지 않는다)
	//==============================================================================
	pub(crate) fn new(job: impl FnOnce() -> BuildResult<T> + Send + 'static) -> Arc<BuildSlot<T>> {
		Arc::new(BuildSlot { state: Mutex::new(BuildState::Waiting(Box::new(job))), is_done: Condvar::new() })
	}

	//==============================================================================
	/// 이미 지은 것을 담은 자리.
	//==============================================================================
	pub(crate) fn new_done(value: T) -> Arc<BuildSlot<T>> {
		Arc::new(BuildSlot { state: Mutex::new(BuildState::Done(Ok(value))), is_done: Condvar::new() })
	}

	//==============================================================================
	/// 끝난 것의 결과. (기다리지 않는다, 끝나지 않았으면 None)
	//==============================================================================
	pub(crate) fn find_result(&self) -> Option<BuildResult<T>> {
		match &*lock(&self.state) {
			BuildState::Done(result) => Some(result.clone()),
			_ => None,
		}
	}

	//==============================================================================
	/// 끝났는지. (기다리지 않는다)
	//==============================================================================
	pub(crate) fn is_finished(&self) -> bool {
		matches!(&*lock(&self.state), BuildState::Done(_))
	}

	//==============================================================================
	/// 결과 읽기. (아무도 시작하지 않았으면 이 스레드가 짓고, 짓는 중이면 끝날 때까지 기다린다)
	//==============================================================================
	pub(crate) fn wait(&self) -> BuildResult<T> {
		self.build();
		let mut state = lock(&self.state);
		loop {
			if let BuildState::Done(result) = &*state {
				return result.clone();
			}
			state = self.is_done.wait(state).unwrap_or_else(PoisonError::into_inner);
		}
	}

	//==============================================================================
	/// 아무도 시작하지 않았으면 이 스레드에서 짓기.
	//==============================================================================
	fn build(&self) {
		let job = {
			let mut state = lock(&self.state);
			match std::mem::replace(&mut *state, BuildState::Running) {
				BuildState::Waiting(job) => job,
				previous_state => {
					*state = previous_state;
					return;
				}
			}
		};
		// 짓다 멈춰도 기다리는 쪽이 영영 서지 않게 까닭으로 바꿔 담는다.
		let result = catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| Err(String::from("DirectX 12 장치: 셰이더를 짓다가 멈췄습니다.")));
		*lock(&self.state) = BuildState::Done(result);
		self.is_done.notify_all();
	}
}

/// 줄에 서는 일. (지을 것의 타입을 가린 자리)
pub(crate) trait QueuedBuild: Send + Sync {
	/// 아무도 시작하지 않았으면 이 스레드에서 짓기.
	fn run(&self);
}

impl<T: Clone + Send> QueuedBuild for BuildSlot<T> {
	fn run(&self) {
		self.build();
	}
}

/// 두 줄.
#[derive(Default)]
struct BuildQueue {
	requested_list: VecDeque<Arc<dyn QueuedBuild>>,
	ahead_list: VecDeque<Arc<dyn QueuedBuild>>,
	thread_list: Vec<JoinHandle<()>>,
	is_closed: bool,
}

/// 일꾼의 모음.
#[derive(Default)]
pub(crate) struct WorkerPool {
	shared: Arc<(Mutex<BuildQueue>, Condvar)>,
}

impl WorkerPool {
	//==============================================================================
	/// 줄의 끝에 세우기. (이미 시작했거나 끝난 것이면 차례가 와도 하는 일이 없다)
	///
	/// # 인자
	/// - `build`: 지을 것의 자리.
	/// - `priority`: 급한 정도.
	//==============================================================================
	pub(crate) fn add(&self, build: Arc<dyn QueuedBuild>, priority: BuildPriority) {
		self.change_queue(|queue| match priority {
			BuildPriority::Requested => queue.requested_list.push_back(build),
			BuildPriority::Ahead => queue.ahead_list.push_back(build),
		});
	}

	//==============================================================================
	/// 미리 짓는 줄의 맨 앞에 세우기.
	///
	/// # 인자
	/// - `build`: 지을 것의 자리.
	//==============================================================================
	pub(crate) fn add_next(&self, build: Arc<dyn QueuedBuild>) {
		self.change_queue(|queue| queue.ahead_list.push_front(build));
	}

	//==============================================================================
	/// 줄을 고치고 일꾼 하나 깨우기. (처음이면 일꾼을 세운다, 멈춘 뒤면 받지 않는다)
	//==============================================================================
	fn change_queue(&self, change: impl FnOnce(&mut BuildQueue)) {
		let (queue, is_changed) = &*self.shared;
		let mut queue = lock(queue);
		if queue.is_closed {
			return;
		}
		change(&mut queue);
		if queue.thread_list.is_empty() {
			for _ in 0..WORKER_COUNT {
				let shared = self.shared.clone();
				let thread = std::thread::Builder::new().name(String::from("vanilla-engine-directx12"));
				queue.thread_list.push(thread.spawn(move || run_builds(&shared)).expect("파이프라인을 지을 스레드를 세우지 못했습니다."));
			}
		}
		is_changed.notify_one();
	}

	//==============================================================================
	/// 줄에 남은 일을 버리고 하던 일이 끝나기를 기다리기. (장치를 버릴 때, 그리는 스레드에서만 부른다)
	//==============================================================================
	pub(crate) fn stop(&self) {
		let (queue, is_changed) = &*self.shared;
		let abandoned_queue = std::mem::replace(&mut *lock(queue), BuildQueue { is_closed: true, ..BuildQueue::default() });
		is_changed.notify_all();
		for thread in abandoned_queue.thread_list {
			let _ = thread.join();
		}
	}
}

//==============================================================================
/// 일 하나씩 받아 하기. (줄이 닫히면 끝난다)
//==============================================================================
fn run_builds(shared: &(Mutex<BuildQueue>, Condvar)) {
	let (queue, is_changed) = shared;
	// SAFETY: 이 스레드의 등급만 바꾼다. 받지 않으면 보통 등급으로 돈다.
	unsafe {
		let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
	}
	loop {
		let build = {
			let mut queue = lock(queue);
			loop {
				if queue.is_closed {
					return;
				}
				if let Some(build) = queue.requested_list.pop_front().or_else(|| queue.ahead_list.pop_front()) {
					break build;
				}
				queue = is_changed.wait(queue).unwrap_or_else(PoisonError::into_inner);
			}
		};
		build.run();
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::atomic::{AtomicUsize, Ordering};
	use std::sync::mpsc::channel;

	//==============================================================================
	/// 일꾼이 모두 바빠도 기다리는 스레드가 시작하지 않은 것을 스스로 짓고, 게임이 청한 것이 미리 짓는 것보다 먼저다. 멈추면 하던 일은 끝내고 남은 일은 하지 않는다.
	//==============================================================================
	#[test]
	fn builds_run_once_and_in_order() {
		let workers = WorkerPool::default();
		let (release_sender, release_receiver) = channel::<()>();
		let release_receiver = Arc::new(Mutex::new(release_receiver));
		let blocked_list: Vec<_> = (0..WORKER_COUNT).map(|_| {
			let release_receiver = release_receiver.clone();
			BuildSlot::new(move || lock(&release_receiver).recv().map_err(|error| error.to_string()))
		}).collect();
		blocked_list.iter().for_each(|blocked| workers.add(blocked.clone(), BuildPriority::Requested));
		let build_count = Arc::new(AtomicUsize::new(0));
		let counter = build_count.clone();
		let slot = BuildSlot::new(move || {
			counter.fetch_add(1, Ordering::Relaxed);
			Ok(std::thread::current().id())
		});
		workers.add(slot.clone(), BuildPriority::Ahead);
		assert!(!slot.is_finished() && slot.find_result().is_none());
		assert_eq!(slot.wait(), Ok(std::thread::current().id()));
		let (order_sender, order_receiver) = channel();
		let create_slot = |name: &'static str| {
			let order_sender = order_sender.clone();
			BuildSlot::new(move || order_sender.send(name).map_err(|error| error.to_string()))
		};
		workers.add(create_slot("미리"), BuildPriority::Ahead);
		workers.add_next(create_slot("미리의 앞"));
		workers.add(create_slot("청한 것"), BuildPriority::Requested);
		// 일꾼 하나만 풀어 준다. 나머지는 막힌 채라 한 스레드가 차례대로 한다.
		release_sender.send(()).expect("보내기");
		assert_eq!([order_receiver.recv(), order_receiver.recv(), order_receiver.recv()], [Ok("청한 것"), Ok("미리의 앞"), Ok("미리")]);
		let broken: Arc<BuildSlot<()>> = BuildSlot::new(|| panic!("일부러"));
		workers.add(broken.clone(), BuildPriority::Requested);
		assert!(broken.wait().is_err_and(|error| error.contains("멈췄습니다")));
		release_sender.send(()).expect("보내기");
		release_sender.send(()).expect("보내기");
		blocked_list.iter().for_each(|blocked| assert_eq!(blocked.wait(), Ok(())));
		workers.stop();
		let late = create_slot("늦은 것");
		workers.add(late.clone(), BuildPriority::Requested);
		assert!(!late.is_finished());
		assert_eq!((slot.wait(), build_count.load(Ordering::Relaxed)), (Ok(std::thread::current().id()), 1));
	}
}
