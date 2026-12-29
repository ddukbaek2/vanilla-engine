//==============================================================================
//! 드로어블을 뒤에서 받기. (그리는 스레드가 화면을 오래 기다리지 않게)
//! - CAMetalLayer 의 nextDrawable 은 빈 드로어블이 없으면 화면이 하나를 돌려줄 때까지 선다. 창이 다른 창에 가려지거나 다른 스페이스로 넘어가는(전체 화면) 사이에는 화면이 돌려주지 않아 1 초까지 선다.
//!   가려졌다는 알림은 주 스레드의 사건 고리로 오므로, 주 스레드가 그것을 기다리면 알림도 받지 못한다. (맥 27.2 의 보이는 창에서 1,018 ms 와 1,051 ms 를 재었다)
//! - 그래서 받는 일은 이 스레드가 하고, 그리는 스레드는 정한 시간까지만 기다린다. 늦은 것은 버리지 않는다. 다음에 물을 때 와 있으면 그것을 준다.
//! - 한 번 늦으면 하나가 올 때까지는 기다리지 않고 와 있는지만 본다. 프레임마다 정한 시간씩 서지 않는다.
//! - 스레드는 이것을 버리면 끝난다. 받는 중이면 다 받고 나서 끝나고, 버리는 쪽은 기다리지 않는다.
//==============================================================================
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

/// 뒤에서 받는 일꾼.
pub(crate) struct DrawableTaker<T: Send + 'static> {
	request_sender: Sender<()>,
	result_receiver: Receiver<Option<T>>,
	/// 맡긴 것이 아직 오지 않았는지.
	is_pending: bool,
	/// 앞의 것이 정한 시간 안에 오지 않았고, 그 뒤로 하나도 받지 못했는지.
	is_late: bool,
}

impl<T: Send + 'static> DrawableTaker<T> {
	//==============================================================================
	/// 스레드 세우기.
	///
	/// # 인자
	/// - `prepare`: 스레드가 시작할 때 한 번 하는 일. (등급 정하기)
	/// - `take`: 하나 받기. (오래 설 수 있다, 받지 못하면 None)
	//==============================================================================
	pub(crate) fn new(prepare: impl FnOnce() + Send + 'static, mut take: impl FnMut() -> Option<T> + Send + 'static) -> DrawableTaker<T> {
		let (request_sender, request_receiver) = channel::<()>();
		let (result_sender, result_receiver) = channel();
		std::thread::Builder::new().name(String::from("vanilla-metal-drawable")).spawn(move || {
			prepare();
			while request_receiver.recv().is_ok() {
				if result_sender.send(take()).is_err() {
					return;
				}
			}
		}).expect("드로어블을 받을 스레드를 세우지 못했습니다.");
		DrawableTaker { request_sender, result_receiver, is_pending: false, is_late: false }
	}

	//==============================================================================
	/// 하나 받기.
	///
	/// # 인자
	/// - `patience`: 기다릴 시간. (앞의 것이 늦었으면 기다리지 않는다)
	///
	/// # 돌려줌
	/// 받은 것. 시간 안에 오지 않았거나 화면이 주지 않았으면 None.
	//==============================================================================
	pub(crate) fn take(&mut self, patience: Duration) -> Option<T> {
		if !self.is_pending {
			self.request_sender.send(()).expect("드로어블을 받는 스레드는 이것보다 오래 산다");
			self.is_pending = true;
		}
		let result = if self.is_late {
			self.result_receiver.try_recv().map_err(|error| error == TryRecvError::Disconnected)
		}
		else {
			self.result_receiver.recv_timeout(patience).map_err(|error| error == RecvTimeoutError::Disconnected)
		};
		match result {
			Ok(taken) => {
				self.is_pending = false;
				self.is_late = taken.is_none();
				taken
			}
			Err(is_disconnected) => {
				assert!(!is_disconnected, "드로어블을 받는 스레드가 멈췄다");
				self.is_late = true;
				None
			}
		}
	}

	//==============================================================================
	/// 맡긴 것이 아직 오지 않았는지. (받는 스레드가 레이어를 쥐고 있어, 레이어를 고치면 같이 선다)
	//==============================================================================
	pub(crate) fn is_pending(&self) -> bool {
		self.is_pending
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::mpsc::sync_channel;
	use std::time::Instant;

	/// 시험이 기다리는 가장 긴 시간.
	const LONG_DURATION: Duration = Duration::from_secs(20);

	//==============================================================================
	/// 제때 오면 그대로 준다. 청한 만큼만 받는다.
	//==============================================================================
	#[test]
	fn gives_what_arrives_in_time() {
		let mut next = 0;
		let mut taker = DrawableTaker::new(|| {}, move || {
			next += 1;
			Some(next)
		});
		assert_eq!([taker.take(LONG_DURATION), taker.take(LONG_DURATION), taker.take(LONG_DURATION)], [Some(1), Some(2), Some(3)]);
		assert!(!taker.is_pending());
	}

	//==============================================================================
	/// 늦으면 정한 시간만 서고, 그 뒤로는 서지 않으며, 늦게 온 것을 버리지 않는다. 하나를 받은 뒤에는 다시 기다린다.
	//==============================================================================
	#[test]
	fn does_not_wait_for_a_late_one() {
		let (gate_sender, gate_receiver) = sync_channel::<i32>(8);
		let mut taker = DrawableTaker::new(|| {}, move || gate_receiver.recv().ok());
		assert_eq!(taker.take(Duration::from_millis(5)), None);
		assert!(taker.is_pending());
		let start_instant = Instant::now();
		for _ in 0..100 {
			assert_eq!(taker.take(LONG_DURATION), None);
		}
		assert!(start_instant.elapsed() < LONG_DURATION / 2);
		gate_sender.send(7).unwrap();
		let mut taken = None;
		while taken.is_none() && start_instant.elapsed() < LONG_DURATION {
			taken = taker.take(LONG_DURATION);
			std::thread::sleep(Duration::from_millis(1));
		}
		assert_eq!(taken, Some(7));
		gate_sender.send(8).unwrap();
		assert_eq!(taker.take(LONG_DURATION), Some(8));
	}

	//==============================================================================
	/// 받지 못한 것도 늦은 것으로 친다. (다음 프레임이 서지 않는다)
	//==============================================================================
	#[test]
	fn counts_a_failure_as_late() {
		let (gate_sender, gate_receiver) = sync_channel::<Option<i32>>(8);
		let mut taker = DrawableTaker::new(|| {}, move || gate_receiver.recv().ok().flatten());
		gate_sender.send(None).unwrap();
		assert_eq!(taker.take(LONG_DURATION), None);
		assert!(!taker.is_pending());
		let start_instant = Instant::now();
		assert_eq!(taker.take(LONG_DURATION), None);
		assert!(start_instant.elapsed() < LONG_DURATION / 2);
	}

	//==============================================================================
	/// 받는 중에 버려도 서지 않는다.
	//==============================================================================
	#[test]
	fn drops_without_waiting() {
		let (gate_sender, gate_receiver) = sync_channel::<i32>(8);
		let mut taker = DrawableTaker::new(|| {}, move || gate_receiver.recv_timeout(LONG_DURATION).ok());
		assert_eq!(taker.take(Duration::from_millis(5)), None);
		let start_instant = Instant::now();
		drop(taker);
		assert!(start_instant.elapsed() < LONG_DURATION / 2);
		drop(gate_sender);
	}
}
