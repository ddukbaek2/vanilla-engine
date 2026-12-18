//==============================================================================
//! 그림 풀기 일꾼 스레드. (데스크탑, 원본 DecodedImageStore 가 createImageBitmap 으로 브라우저 일꾼 스레드에서 푸는 자리)
//! - 그림 손잡이(AssetLoadHandle)가 바이트를 다 받으면 풀기 일을 맡기고, 일꾼 스레드가 Image::decode_premultiplied_pixels 로 알파를 곱한 픽셀까지 푼다.
//!   색 프로필 바꾸기(ICC, PNG 의 gAMA 와 cHRM 과 cICP, AVIF 의 nclx)와 EXIF 방향도 일꾼이 같은 함수로 한다. 그래서 주 스레드에서 푼 것과 바이트까지 같다.
//! - 주 스레드가 그림을 찾을 때(ImageAsset::get_image, 손잡이 await, AssetLoader) 일이 아직 줄에 있으면 그 자리에서 직접 풀고,
//!   일꾼이 푸는 중이면 끝날 때까지 기다리고, 다 풀렸으면 받아 간다. 그래서 그림을 바로 찾는 동기 쓰임은 앞과 같다. (기다리는 시간만 줄어든다)
//! - 일꾼은 Image 를 만들지 않는다. 인스턴스 식별자(노드, 트윈과 같이 쓰는 셈)는 주 스레드가 Image 를 만들 때 앞과 같은 차례로 받는다.
//! - 일꾼 수는 논리 코어 수에서 하나 뺀 것(주 스레드 몫), 1 에서 4 까지. 처음 일을 맡길 때 띄우고 엔진이 끝날 때까지 둔다.
//! - 받아 가지 않고 버린 일(손잡이를 다 놓음)은 아직 줄에 있으면 풀지 않는다.
//! - 툰 렌더러의 create_texture_async 도 같은 일꾼에 곧은 알파 텍스처 풀기(Image::decode_texture_straight_pixels)를 맡긴다. (start_with)
//==============================================================================
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// 일꾼 스레드 수의 끝.
const MAXIMUM_WORKER_COUNT: usize = 4;

/// 풀기 결과. (너비, 높이, RGBA 픽셀, 못 풀면 까닭)
pub(crate) type DecodedPixelsResult = Result<(u32, u32, Vec<u8>), String>;

/// 풀기 함수. (일꾼과 주 스레드가 같은 함수를 부른다)
pub(crate) type DecodePixelsFunction = fn(&[u8]) -> DecodedPixelsResult;

//==============================================================================
/// 풀기 일 하나의 상태.
//==============================================================================
enum ImageDecodeJobState {
	/// 줄에서 기다림. (풀 바이트)
	Queued(Vec<u8>),
	/// 일꾼이 푸는 중.
	Running,
	/// 일꾼이 다 풂.
	Done(DecodedPixelsResult),
	/// 주 스레드가 가져갔거나 버림.
	Taken,
}

//==============================================================================
/// 스레드끼리 나눠 드는 풀기 일.
//==============================================================================
struct ImageDecodeJobShared {
	state: Mutex<ImageDecodeJobState>,
	finished_condvar: Condvar,
	decode_function: DecodePixelsFunction,
}

//==============================================================================
/// 일꾼 묶음. (줄과 줄 알림, 띄운 일꾼 수)
//==============================================================================
struct ImageDecodePool {
	job_queue: Mutex<VecDeque<Arc<ImageDecodeJobShared>>>,
	job_condvar: Condvar,
	worker_count: Mutex<usize>,
}

//==============================================================================
/// 일꾼 묶음 반환. (처음 부를 때 만든다)
//==============================================================================
fn read_pool() -> &'static ImageDecodePool {
	static POOL: OnceLock<ImageDecodePool> = OnceLock::new();
	POOL.get_or_init(|| ImageDecodePool {
		job_queue: Mutex::new(VecDeque::new()),
		job_condvar: Condvar::new(),
		worker_count: Mutex::new(0),
	})
}

//==============================================================================
/// 띄울 일꾼 수. (논리 코어 수에서 주 스레드 몫 하나를 뺀 것, 1 에서 MAXIMUM_WORKER_COUNT 까지)
//==============================================================================
fn read_target_worker_count() -> usize {
	let parallelism = std::thread::available_parallelism().map(|count| count.get()).unwrap_or(1);
	parallelism.saturating_sub(1).clamp(1, MAXIMUM_WORKER_COUNT)
}

//==============================================================================
/// 일꾼을 모자라는 만큼 띄우기. (띄우지 못하면 그만이다, 그 일은 주 스레드가 찾을 때 직접 푼다)
///
/// # 돌려줌
/// 떠 있는 일꾼이 하나라도 있으면 true.
//==============================================================================
fn ensure_workers(pool: &'static ImageDecodePool) -> bool {
	let mut worker_count = pool.worker_count.lock().unwrap_or_else(|error| error.into_inner());
	let target_worker_count = read_target_worker_count();
	while *worker_count < target_worker_count {
		let spawn_result = std::thread::Builder::new().name(format!("vanilla-image-decode-{}", *worker_count)).spawn(move || {
			run_worker(pool);
		});
		if spawn_result.is_err() {
			break;
		}
		*worker_count += 1;
	}
	*worker_count > 0
}

//==============================================================================
/// 일꾼 고리. (줄에서 일을 꺼내 아직 기다리는 일이면 풀어 적는다)
//==============================================================================
fn run_worker(pool: &'static ImageDecodePool) {
	loop {
		let job = {
			let mut job_queue = pool.job_queue.lock().unwrap_or_else(|error| error.into_inner());
			loop {
				if let Some(job) = job_queue.pop_front() {
					break job;
				}
				job_queue = pool.job_condvar.wait(job_queue).unwrap_or_else(|error| error.into_inner());
			}
		};
		let bytes = {
			let mut state = job.state.lock().unwrap_or_else(|error| error.into_inner());
			match std::mem::replace(&mut *state, ImageDecodeJobState::Running) {
				ImageDecodeJobState::Queued(bytes) => {
					bytes
				}
				other_state => {
					// 주 스레드가 먼저 가져갔거나 버린 일.
					*state = other_state;
					continue;
				}
			}
		};
		let result = (job.decode_function)(&bytes);
		let mut state = job.state.lock().unwrap_or_else(|error| error.into_inner());
		*state = ImageDecodeJobState::Done(result);
		job.finished_condvar.notify_all();
	}
}

//==============================================================================
/// 그림 풀기 일. (주 스레드가 든다, 놓으면 아직 줄에 있는 일은 풀지 않는다)
//==============================================================================
pub(crate) struct ImageDecodeJob {
	shared: Arc<ImageDecodeJobShared>,
	/// 일꾼이 하나라도 떴는지. (못 띄웠으면 주 스레드가 찾을 때 푼다)
	has_worker: bool,
}

impl ImageDecodeJob {
	//==============================================================================
	/// 풀기 일 맡기기. (바이트를 베껴 줄에 넣고 일꾼을 깨운다)
	///
	/// # 인자
	/// - `bytes`: 그림 파일의 바이트.
	///
	/// # 돌려줌
	/// 맡긴 일. (take_result 로 결과를 받는다)
	//==============================================================================
	pub(crate) fn start(bytes: &[u8]) -> ImageDecodeJob {
		ImageDecodeJob::start_with(bytes.to_vec(), crate::core::image::Image::decode_premultiplied_pixels)
	}

	//==============================================================================
	/// 풀기 함수를 골라 일 맡기기. (바이트를 넘겨받아 줄에 넣고 일꾼을 깨운다)
	///
	/// # 인자
	/// - `bytes`: 그림 파일의 바이트.
	/// - `decode_function`: 풀기 함수. (일꾼이 부르고, 주 스레드가 먼저 찾으면 주 스레드가 부른다)
	///
	/// # 돌려줌
	/// 맡긴 일. (take_result 로 결과를 받는다)
	//==============================================================================
	pub(crate) fn start_with(bytes: Vec<u8>, decode_function: DecodePixelsFunction) -> ImageDecodeJob {
		let shared = Arc::new(ImageDecodeJobShared {
			state: Mutex::new(ImageDecodeJobState::Queued(bytes)),
			finished_condvar: Condvar::new(),
			decode_function,
		});
		let pool = read_pool();
		let has_worker = ensure_workers(pool);
		if has_worker {
			pool.job_queue.lock().unwrap_or_else(|error| error.into_inner()).push_back(shared.clone());
			pool.job_condvar.notify_one();
		}
		ImageDecodeJob {
			shared,
			has_worker,
		}
	}

	//==============================================================================
	/// 일꾼에게 맡겼는지. (일꾼을 띄우지 못했으면 false, 그때는 take_result 가 그 자리에서 푼다)
	//==============================================================================
	pub(crate) fn has_worker(&self) -> bool {
		self.has_worker
	}

	//==============================================================================
	/// 일꾼이 그림을 다 풀었는지. (막지 않는다)
	///
	/// # 돌려줌
	/// 일꾼이 풀기를 마쳐 픽셀이 있고 아직 가져가지 않았으면 true. (풀기에 실패했으면 false)
	//==============================================================================
	pub(crate) fn is_decoded(&self) -> bool {
		matches!(*self.shared.state.lock().unwrap_or_else(|error| error.into_inner()), ImageDecodeJobState::Done(Ok(_)))
	}

	//==============================================================================
	/// 일꾼이 풀기를 마쳤는지. (막지 않는다, 실패도 마친 것이다)
	///
	/// # 돌려줌
	/// 일꾼이 풀기를 마쳤고 아직 가져가지 않았으면 true.
	//==============================================================================
	pub(crate) fn is_finished(&self) -> bool {
		matches!(*self.shared.state.lock().unwrap_or_else(|error| error.into_inner()), ImageDecodeJobState::Done(_))
	}

	//==============================================================================
	/// 결과 받기. (줄에 있으면 이 스레드에서 직접 풀고, 일꾼이 푸는 중이면 끝날 때까지 기다린다)
	///
	/// # 돌려줌
	/// (일꾼이 풀었는지, 풀기 결과). 이미 가져간 일이면 Err.
	//==============================================================================
	pub(crate) fn take_result(&self) -> (bool, DecodedPixelsResult) {
		let mut state = self.shared.state.lock().unwrap_or_else(|error| error.into_inner());
		loop {
			match std::mem::replace(&mut *state, ImageDecodeJobState::Taken) {
				ImageDecodeJobState::Queued(bytes) => {
					drop(state);
					return (false, (self.shared.decode_function)(&bytes));
				}
				ImageDecodeJobState::Running => {
					*state = ImageDecodeJobState::Running;
					state = self.shared.finished_condvar.wait(state).unwrap_or_else(|error| error.into_inner());
				}
				ImageDecodeJobState::Done(result) => {
					return (true, result);
				}
				ImageDecodeJobState::Taken => {
					return (false, Err(String::from("이미 결과를 가져간 그림 풀기 일입니다.")));
				}
			}
		}
	}
}

impl Drop for ImageDecodeJob {
	//==============================================================================
	/// 놓기. (아직 줄에 있으면 풀지 않게 하고, 다 푼 픽셀은 버린다)
	//==============================================================================
	fn drop(&mut self) {
		let mut state = self.shared.state.lock().unwrap_or_else(|error| error.into_inner());
		if !matches!(*state, ImageDecodeJobState::Running) {
			*state = ImageDecodeJobState::Taken;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 일꾼이 푼 것과 주 스레드가 푼 것이 바이트까지 같고, 깨진 바이트는 까닭으로 끝난다.
	//==============================================================================
	#[test]
	fn worker_result_matches_main_thread_decode() {
		let bytes = std::fs::read("examples/assets/atlas/icons.png").expect("png");
		let expected = crate::core::image::Image::decode_premultiplied_pixels(&bytes).expect("decode");
		let job_list: Vec<ImageDecodeJob> = (0..6).map(|_| ImageDecodeJob::start(&bytes)).collect();
		for job in job_list.iter() {
			let (_, result) = job.take_result();
			assert_eq!(result.expect("job"), expected);
			assert!(job.take_result().1.is_err());
		}
		let broken_job = ImageDecodeJob::start(&[1, 2, 3, 4]);
		assert!(broken_job.take_result().1.is_err());
		drop(ImageDecodeJob::start(&bytes));
	}

	//==============================================================================
	/// 일꾼이 다 풀 때까지 두면 일꾼이 푼 것으로 받는다. (주 스레드는 풀지 않는다)
	//==============================================================================
	#[test]
	fn finished_job_is_taken_from_worker() {
		let bytes = std::fs::read("examples/assets/atlas/icons.png").expect("png");
		let job = ImageDecodeJob::start(&bytes);
		assert!(job.has_worker());
		let started_instant = std::time::Instant::now();
		while !job.is_finished() {
			assert!(started_instant.elapsed().as_secs() < 20, "일꾼이 풀지 않음");
			std::thread::sleep(std::time::Duration::from_millis(1));
		}
		assert!(job.is_decoded());
		let (is_decoded_by_worker, result) = job.take_result();
		assert!(is_decoded_by_worker);
		assert_eq!(result.expect("decode").0, 128);
		assert!(!job.is_finished());
	}
}
