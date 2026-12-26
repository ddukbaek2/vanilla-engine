//==============================================================================
//! 뒤에서 짓는 일꾼. (꾸러미 읽기와 파이프라인 짓기)
//! - 일은 받은 차례로 스레드 몇 개가 나눠 한다. 첫 일을 받을 때 스레드를 세우고, 모음을 버리면 하던 일만 끝내고 멈춘다.
//! - 일은 장치를 붙들고 있다. 윈도우는 같은 GPU 의 장치를 하나만 두므로, 잃은 장치를 붙든 일이 남아 있으면 새로 지어도 잃은 그 장치를 다시 받는다. 그래서 잃은 장치를 버릴 때는 stop 으로 스레드가 끝나기까지 기다린다.
//! - 결과는 자리(BuildSlot) 하나에 담긴다. 그리는 스레드는 끝났는지 묻거나(기다리지 않는다) 끝날 때까지 기다린다.
//==============================================================================
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

/// 일꾼의 수. (파이프라인 하나가 수십 ms 까지 걸려 여럿이 나눠 짓는다, 그리는 스레드의 몫은 남긴다)
const WORKER_COUNT: usize = 3;

/// 맡긴 일.
type Job = Box<dyn FnOnce() + Send>;

/// 결과가 담길 자리.
pub(crate) struct BuildSlot<T> {
	result: Mutex<Option<T>>,
	is_done: Condvar,
}

impl<T: Clone> BuildSlot<T> {
	//==============================================================================
	/// 빈 자리.
	//==============================================================================
	pub(crate) fn new() -> Arc<BuildSlot<T>> {
		Arc::new(BuildSlot { result: Mutex::new(None), is_done: Condvar::new() })
	}

	//==============================================================================
	/// 결과 담기.
	//==============================================================================
	pub(crate) fn finish(&self, value: T) {
		*self.result.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
		self.is_done.notify_all();
	}

	//==============================================================================
	/// 끝났는지. (기다리지 않는다)
	//==============================================================================
	pub(crate) fn is_finished(&self) -> bool {
		self.result.lock().unwrap_or_else(PoisonError::into_inner).is_some()
	}

	//==============================================================================
	/// 끝날 때까지 기다려 결과 읽기.
	//==============================================================================
	pub(crate) fn wait(&self) -> T {
		let mut result = self.result.lock().unwrap_or_else(PoisonError::into_inner);
		loop {
			if let Some(value) = result.as_ref() {
				return value.clone();
			}
			result = self.is_done.wait(result).unwrap_or_else(PoisonError::into_inner);
		}
	}
}

/// 일꾼의 모음.
#[derive(Default)]
pub(crate) struct WorkerPool {
	sender: Option<Sender<Job>>,
	thread_list: Vec<JoinHandle<()>>,
	/// 남은 일을 하지 않고 버리는지.
	is_closed: Arc<AtomicBool>,
}

impl WorkerPool {
	//==============================================================================
	/// 일 맡기기.
	///
	/// # 인자
	/// - `job`: 일. (스스로 결과를 자리에 담는다)
	//==============================================================================
	pub(crate) fn run(&mut self, job: impl FnOnce() + Send + 'static) {
		let sender = self.sender.get_or_insert_with(|| {
			let (sender, receiver) = channel::<Job>();
			let receiver = Arc::new(Mutex::new(receiver));
			for _ in 0..WORKER_COUNT {
				let (receiver, is_closed) = (receiver.clone(), self.is_closed.clone());
				let thread = std::thread::Builder::new().name(String::from("vanilla-engine-directx12"));
				self.thread_list.push(thread.spawn(move || run_jobs(&receiver, &is_closed)).expect("파이프라인을 지을 스레드를 세우지 못했습니다."));
			}
			sender
		});
		sender.send(Box::new(job)).expect("일꾼은 모음이 사는 동안 산다");
	}

	//==============================================================================
	/// 남은 일을 버리고 스레드가 끝나기를 기다리기. (잃은 장치를 버릴 때, 하던 일은 잃은 장치라 바로 실패한다)
	//==============================================================================
	pub(crate) fn stop(&mut self) {
		self.is_closed.store(true, Ordering::Relaxed);
		self.sender = None;
		for thread in self.thread_list.drain(..) {
			let _ = thread.join();
		}
	}
}

impl Drop for WorkerPool {
	//==============================================================================
	/// 버리기. (스레드는 하던 일을 끝내고 스스로 사라진다)
	//==============================================================================
	fn drop(&mut self) {
		self.is_closed.store(true, Ordering::Relaxed);
	}
}

//==============================================================================
/// 일 하나씩 받아 하기. (모음이 버려지면 끝난다)
//==============================================================================
fn run_jobs(receiver: &Mutex<Receiver<Job>>, is_closed: &AtomicBool) {
	loop {
		// 자물쇠는 일을 받을 때만 쥔다.
		let job = receiver.lock().unwrap_or_else(PoisonError::into_inner).recv();
		let Ok(job) = job else {
			return;
		};
		// 버린 모음의 남은 일은 붙든 것만 놓는다.
		if !is_closed.load(Ordering::Relaxed) {
			job();
		}
	}
}
