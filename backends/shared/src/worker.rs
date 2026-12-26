//==============================================================================
//! 뒤에서 짓는 일꾼. (셰이더와 파이프라인의 컴파일)
//! - 지을 것 하나가 자리(BuildSlot) 하나다. 자리는 지을 일을 들고 있다가, 먼저 온 스레드가 그 일을 하고 결과를 담는다. 그래서 같은 것을 두 번 짓지 않는다.
//! - 그리는 스레드가 아직 시작하지 않은 자리를 기다리면 줄이 돌아오기를 기다리지 않고 스스로 짓는다. 이미 짓는 중인 것만 끝나기를 기다린다.
//! - 줄은 둘이다. 게임이 청한 것(맡긴 프로그램과 그 파이프라인)이 앞이고, 꾸러미를 보고 미리 짓는 것은 뒤다.
//! - 스레드 몇 개가 나눠 한다. 첫 일을 받을 때 세운다.
//! - 멈추는 길은 둘이다. 모음을 버리면 남은 일을 하지 않고 돌아가고, 하던 일이 끝나기를 기다리지 않는다. stop 은 하던 일이 끝나기까지 기다린다. 짓는 일이 장치를 붙들고 있어 그것이 끝나야 새 장치를 지을 수 있는 그래픽 API 가 쓴다. (DirectX 12)
//! - 운영체제마다 다른 것(스레드의 등급, 일을 감싸는 법, 글에 넣을 이름)은 BuildPlatform 이 준다.
//==============================================================================
use std::collections::VecDeque;
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

/// 일꾼의 수. (파이프라인 하나가 수십 ms 까지 걸려 여럿이 나눠 짓는다, 그리는 스레드의 몫은 남긴다)
const WORKER_COUNT: usize = 3;

/// 짓기에서 운영체제와 그래픽 API 마다 다른 것. (값이 아니라 타입으로 준다, 부르는 값이 없다)
pub trait BuildPlatform: 'static {
	/// 그래픽 API 의 이름. ("Metal", 까닭의 글에 든다)
	const DEVICE_NAME: &'static str;

	/// 일꾼 스레드의 이름. (디버거와 프로파일러에 보인다)
	const THREAD_NAME: &'static str;

	/// 1 이면 그리는 스레드가 짓느라 멈춘 시간을 표준 오류에 적는 환경 변수.
	const BUILD_LOG_VARIABLE: &'static str;

	//==============================================================================
	/// 일꾼 스레드가 시작할 때 한 번 하는 일. (스레드의 등급 정하기)
	//==============================================================================
	fn prepare_thread() {
	}

	//==============================================================================
	/// 짓는 일 하나를 감싸 하기. (맥은 자동 해제 풀을 두른다)
	///
	/// # 인자
	/// - `job`: 할 일.
	///
	/// # 돌려줌
	/// 일의 결과.
	//==============================================================================
	fn run<T>(job: impl FnOnce() -> T) -> T {
		job()
	}
}

//==============================================================================
/// 자물쇠 쥐기. (쥔 채 멈춘 스레드가 있어도 담긴 것은 온전하다)
///
/// # 인자
/// - `mutex`: 자물쇠.
///
/// # 돌려줌
/// 쥔 것. (버리면 놓는다)
//==============================================================================
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

//==============================================================================
/// 그리는 스레드가 짓느라 멈춘 시간 적기. (환경 변수 P::BUILD_LOG_VARIABLE 이 1 일 때만)
///
/// # 인자
/// - `kind_name`: 지은 것의 갈래. (셰이더, 맡긴 셰이더, 파이프라인, 네모)
/// - `label`: 이름.
/// - `start_instant`: 멈춘 때.
//==============================================================================
pub fn log_build<P: BuildPlatform>(kind_name: &str, label: &str, start_instant: Instant) {
	if std::env::var(P::BUILD_LOG_VARIABLE).is_ok_and(|value| value == "1") {
		eprintln!("{} 장치: 그리는 스레드가 {} '{}' 을 짓느라 {:.2} ms 멈췄습니다.", P::DEVICE_NAME, kind_name, label, start_instant.elapsed().as_secs_f64() * 1000.0);
	}
}

/// 급한 정도.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildPriority {
	/// 게임이 청한 것.
	Requested,
	/// 꾸러미를 보고 미리 짓는 것.
	Ahead,
}

/// 짓기의 결과. (짓지 못했으면 까닭)
pub type BuildResult<T> = Result<T, String>;

/// 지을 일.
pub type BuildJob<T> = Box<dyn FnOnce() -> BuildResult<T> + Send>;

/// 자리의 상태.
enum BuildState<T> {
	/// 아직 아무도 시작하지 않았다.
	Waiting(BuildJob<T>),
	/// 어느 스레드가 짓는 중이다.
	Running,
	/// 끝났다.
	Done(BuildResult<T>),
}

//==============================================================================
/// 지을 것 하나의 자리.
/// - 결과는 여럿이 나눠 가지므로 베낄 수 있는 것이다. (참조 수를 세는 손잡이)
///
/// # 예제
/// 뒤에 맡기고, 쓸 때 기다리기
/// ```rust
/// use vanilla_backendshared::{BuildPlatform, BuildPriority, BuildSlot, WorkerPool};
///
/// struct Platform;
/// impl BuildPlatform for Platform {
/// 	const DEVICE_NAME: &'static str = "Example";
/// 	const THREAD_NAME: &'static str = "example-builder";
/// 	const BUILD_LOG_VARIABLE: &'static str = "EXAMPLE_BUILD_LOG";
/// }
///
/// let workers = WorkerPool::<Platform>::default();
/// let slot = BuildSlot::<u32, Platform>::new(|| Ok(6 * 7));
/// workers.add(slot.clone(), BuildPriority::Ahead);
/// // Builds on this thread when no worker has started it yet.
/// assert_eq!(slot.wait(), Ok(42));
/// ```
//==============================================================================
pub struct BuildSlot<T, P> {
	state: Mutex<BuildState<T>>,
	is_done: Condvar,
	platform: PhantomData<fn() -> P>,
}

impl<T: Clone, P: BuildPlatform> BuildSlot<T, P> {
	//==============================================================================
	/// 지을 일을 든 자리. (일꾼에게 맡기거나 wait 를 부르기 전에는 시작하지 않는다)
	///
	/// # 인자
	/// - `job`: 지을 일. (어느 스레드에서나 한 번 불린다)
	//==============================================================================
	pub fn new(job: impl FnOnce() -> BuildResult<T> + Send + 'static) -> Arc<BuildSlot<T, P>> {
		Arc::new(BuildSlot { state: Mutex::new(BuildState::Waiting(Box::new(job))), is_done: Condvar::new(), platform: PhantomData })
	}

	//==============================================================================
	/// 이미 지은 것을 담은 자리.
	///
	/// # 인자
	/// - `value`: 지은 것.
	//==============================================================================
	pub fn new_done(value: T) -> Arc<BuildSlot<T, P>> {
		Arc::new(BuildSlot { state: Mutex::new(BuildState::Done(Ok(value))), is_done: Condvar::new(), platform: PhantomData })
	}

	//==============================================================================
	/// 끝난 것의 결과. (기다리지 않는다)
	///
	/// # 돌려줌
	/// 결과. 끝나지 않았으면 None.
	//==============================================================================
	pub fn find_result(&self) -> Option<BuildResult<T>> {
		match &*lock(&self.state) {
			BuildState::Done(result) => Some(result.clone()),
			_ => None,
		}
	}

	//==============================================================================
	/// 끝났는지. (기다리지 않는다, 짓지 못한 것도 끝난 것이다)
	///
	/// # 돌려줌
	/// 끝났으면 true.
	//==============================================================================
	pub fn is_finished(&self) -> bool {
		matches!(&*lock(&self.state), BuildState::Done(_))
	}

	//==============================================================================
	/// 결과 읽기. (아무도 시작하지 않았으면 이 스레드가 짓고, 짓는 중이면 끝날 때까지 기다린다)
	///
	/// # 돌려줌
	/// 결과.
	//==============================================================================
	pub fn wait(&self) -> BuildResult<T> {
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
		let result = P::run(|| catch_unwind(AssertUnwindSafe(job))).unwrap_or_else(|_| Err(format!("{} 장치: 셰이더를 짓다가 멈췄습니다.", P::DEVICE_NAME)));
		*lock(&self.state) = BuildState::Done(result);
		self.is_done.notify_all();
	}
}

/// 줄에 서는 일. (지을 것의 타입을 가린 자리)
pub trait QueuedBuild: Send + Sync {
	/// 아무도 시작하지 않았으면 이 스레드에서 짓기.
	fn run(&self);
}

impl<T: Clone + Send, P: BuildPlatform> QueuedBuild for BuildSlot<T, P> {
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

/// 줄과, 줄이 바뀐 것을 알리는 것.
type SharedQueue = (Mutex<BuildQueue>, Condvar);

/// 일꾼의 모음. (예제는 BuildSlot)
pub struct WorkerPool<P> {
	shared: Arc<SharedQueue>,
	platform: PhantomData<fn() -> P>,
}

impl<P> Default for WorkerPool<P> {
	//==============================================================================
	/// 빈 모음. (스레드는 첫 일을 받을 때 세운다)
	//==============================================================================
	fn default() -> WorkerPool<P> {
		WorkerPool { shared: Arc::default(), platform: PhantomData }
	}
}

impl<P: BuildPlatform> WorkerPool<P> {
	//==============================================================================
	/// 줄의 끝에 세우기. (이미 시작했거나 끝난 것이면 차례가 와도 하는 일이 없다)
	///
	/// # 인자
	/// - `build`: 지을 것의 자리.
	/// - `priority`: 급한 정도.
	//==============================================================================
	pub fn add(&self, build: Arc<dyn QueuedBuild>, priority: BuildPriority) {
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
	pub fn add_next(&self, build: Arc<dyn QueuedBuild>) {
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
				let thread = std::thread::Builder::new().name(String::from(P::THREAD_NAME));
				queue.thread_list.push(thread.spawn(move || run_builds::<P>(&shared)).expect("파이프라인을 지을 스레드를 세우지 못했습니다."));
			}
		}
		is_changed.notify_one();
	}

	//==============================================================================
	/// 줄에 남은 일을 버리고 하던 일이 끝나기를 기다리기. (장치를 버릴 때, 그리는 스레드에서만 부른다, 그 뒤에 맡긴 것은 받지 않는다)
	//==============================================================================
	pub fn stop(&self) {
		for thread in self.close() {
			let _ = thread.join();
		}
	}
}

impl<P> WorkerPool<P> {
	//==============================================================================
	/// 줄을 비우고 닫기. (일꾼은 하던 일을 끝내고 돌아간다)
	///
	/// # 돌려줌
	/// 일꾼들. (이미 닫았으면 비어 있다)
	//==============================================================================
	fn close(&self) -> Vec<JoinHandle<()>> {
		let (queue, is_changed) = &*self.shared;
		// 버린 일은 자물쇠를 놓은 뒤에 버려진다. (일이 붙든 것을 놓으며 다른 자물쇠를 쥘 수 있다)
		let mut abandoned_queue = std::mem::replace(&mut *lock(queue), BuildQueue { is_closed: true, ..BuildQueue::default() });
		is_changed.notify_all();
		std::mem::take(&mut abandoned_queue.thread_list)
	}
}

impl<P> Drop for WorkerPool<P> {
	//==============================================================================
	/// 버리기. (줄을 비우고 일꾼을 돌려보낸다, 기다리지 않는다. 일꾼의 스레드에서 버려질 수도 있다)
	//==============================================================================
	fn drop(&mut self) {
		drop(self.close());
	}
}

//==============================================================================
/// 일 하나씩 받아 하기. (줄이 닫히면 끝난다)
//==============================================================================
fn run_builds<P: BuildPlatform>(shared: &SharedQueue) {
	let (queue, is_changed) = shared;
	P::prepare_thread();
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
	use std::sync::mpsc::{channel, Sender};

	/// 시험의 운영체제. (세운 스레드의 수를 센다)
	struct TestPlatform;

	/// prepare_thread 를 부른 수.
	static PREPARED_COUNT: AtomicUsize = AtomicUsize::new(0);

	impl BuildPlatform for TestPlatform {
		const DEVICE_NAME: &'static str = "시험";
		const THREAD_NAME: &'static str = "시험의 일꾼";
		const BUILD_LOG_VARIABLE: &'static str = "VANILLA_TEST_BUILD_LOG";

		fn prepare_thread() {
			assert_eq!(std::thread::current().name(), Some("시험의 일꾼"));
			PREPARED_COUNT.fetch_add(1, Ordering::Relaxed);
		}
	}

	type TestSlot<T> = BuildSlot<T, TestPlatform>;

	//==============================================================================
	/// 풀어 줄 때까지 막힌 일을 일꾼의 수만큼 맡기기.
	///
	/// # 돌려줌
	/// 하나씩 풀어 주는 것과, 막힌 자리들.
	//==============================================================================
	fn block_workers(workers: &WorkerPool<TestPlatform>, priority: BuildPriority) -> (Sender<()>, Vec<Arc<TestSlot<()>>>) {
		let (release_sender, release_receiver) = channel::<()>();
		let release_receiver = Arc::new(Mutex::new(release_receiver));
		let blocked_list: Vec<_> = (0..WORKER_COUNT).map(|_| {
			let release_receiver = release_receiver.clone();
			TestSlot::new(move || lock(&release_receiver).recv().map_err(|error| error.to_string()))
		}).collect();
		blocked_list.iter().for_each(|blocked| workers.add(blocked.clone(), priority));
		(release_sender, blocked_list)
	}

	//==============================================================================
	/// 일꾼이 모두 바빠도 기다리는 스레드가 시작하지 않은 것을 스스로 짓고, 뒤에 줄의 차례가 와도 다시 짓지 않는다.
	//==============================================================================
	#[test]
	fn waiting_builds_are_taken_over() {
		let workers = WorkerPool::default();
		let (release_sender, blocked_list) = block_workers(&workers, BuildPriority::Ahead);
		let build_count = Arc::new(AtomicUsize::new(0));
		let counter = build_count.clone();
		let slot = TestSlot::new(move || {
			counter.fetch_add(1, Ordering::Relaxed);
			Ok(std::thread::current().id())
		});
		workers.add(slot.clone(), BuildPriority::Ahead);
		assert!(!slot.is_finished() && slot.find_result().is_none());
		assert_eq!(slot.wait(), Ok(std::thread::current().id()));
		for _ in &blocked_list {
			release_sender.send(()).expect("보내기");
		}
		blocked_list.iter().for_each(|blocked| assert_eq!(blocked.wait(), Ok(())));
		assert_eq!((slot.wait(), build_count.load(Ordering::Relaxed)), (Ok(std::thread::current().id()), 1));
	}

	//==============================================================================
	/// 게임이 청한 것이 미리 짓는 것보다 먼저이고, 멈춘 일은 까닭이 된다. 멈추면 하던 일은 끝내고 남은 일과 늦게 온 일은 하지 않는다. 모음을 그냥 버리면 기다리지 않는다.
	//==============================================================================
	#[test]
	fn requested_builds_come_first() {
		let workers = WorkerPool::default();
		let (release_sender, blocked_list) = block_workers(&workers, BuildPriority::Requested);
		let (order_sender, order_receiver) = channel();
		let create_slot = |name: &'static str| {
			let order_sender = order_sender.clone();
			TestSlot::new(move || order_sender.send(name).map_err(|error| error.to_string()))
		};
		workers.add(create_slot("미리"), BuildPriority::Ahead);
		workers.add_next(create_slot("미리의 앞"));
		workers.add(create_slot("청한 것"), BuildPriority::Requested);
		// 일꾼 하나만 풀어 준다. 나머지는 막힌 채라 한 스레드가 차례대로 한다.
		release_sender.send(()).expect("보내기");
		assert_eq!([order_receiver.recv(), order_receiver.recv(), order_receiver.recv()], [Ok("청한 것"), Ok("미리의 앞"), Ok("미리")]);
		assert!(PREPARED_COUNT.load(Ordering::Relaxed) > 0, "일꾼은 일보다 등급이 먼저다");
		let broken: Arc<TestSlot<()>> = TestSlot::new(|| panic!("일부러"));
		workers.add(broken.clone(), BuildPriority::Requested);
		assert_eq!(broken.wait(), Err(String::from("시험 장치: 셰이더를 짓다가 멈췄습니다.")));
		release_sender.send(()).expect("보내기");
		release_sender.send(()).expect("보내기");
		workers.stop();
		assert!(blocked_list.iter().all(|blocked| blocked.is_finished()));
		let late = create_slot("늦은 것");
		workers.add(late.clone(), BuildPriority::Requested);
		assert!(!late.is_finished());
		drop(workers);
		// 막힌 일꾼이 있는 모음을 버려도 돌아온다.
		let workers = WorkerPool::default();
		let (release_sender, blocked_list) = block_workers(&workers, BuildPriority::Requested);
		drop(workers);
		drop(release_sender);
		blocked_list.iter().for_each(|blocked| drop(blocked.wait()));
	}
}
