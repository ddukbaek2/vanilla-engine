//==============================================================================
//! 이미지 애셋. (원본 resource/imageasset.js)
//! - 원본은 HTMLImageElement 에 src 를 넣고 onload 를 기다린다.
//!   러스트 판은 엔진에게 바이트를 부탁하고, 다 오면 처음 get_image 할 때 풀어서 Image 로 만든다. (Image::load_from_memory 의 형식, 웹은 받을 때 브라우저가 푼 그림을 손잡이에서 쓴다)
//!   AssetLoader 로 받은 것은 다 받았을 때 이미 풀어 둔 그림(손잡이의 get_decoded_image)을 그대로 쓴다. (풀지 못했으면 손잡이가 실패다)
//!   데스크탑은 바이트가 다 오면 그림 풀기 일꾼 스레드가 미리 푼다. 처음 그림을 찾을 때 일꾼이 아직 닿지 않았으면 그 자리에서 풀고, 푸는 중이면 끝나기를 기다린다. (바이트는 같다, is_image_decoded_off_main_thread 로 누가 풀었는지 본다)
//! - load, load_from_bytes 는 원본처럼 await 할 수 있는 읽기 손잡이를 돌려준다. await 는 원본 img.onload 처럼 풀기까지 끝나야 끝나고,
//!   풀지 못하면 실패(원본 onerror 의 reject)로 끝난다. 푼 그림은 손잡이에 담겨 get_image 가 다시 풀지 않는다.
//! - 그림이 다 풀려 쓸 수 있는지는 is_image_ready 로 묻고, 풀리기를 기다릴 때는 wait_for_image_ready(퓨처)나 add_image_ready_handler(함수)를 쓴다. (원본 isImageReady, waitForImageReady, addImageReadyHandler)
//!   웹은 브라우저가 다 풀어야 준비되고, 데스크탑은 읽기가 곧 풀기라 바이트가 오면 처음 물을 때 풀어 같은 API 로 답한다. 기다림은 부른 때의 읽기 하나에 묶인다.
//==============================================================================
use crate::base::vector2::Vector2;
use crate::core::asset::{Asset, AssetBase, AssetLoadFuture, AssetLoadHandle, AssetType};
use crate::core::engine::Engine;
use crate::core::image::Image;
use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

/// 그림이 다 풀리면 부를 함수. (다 풀린 그림, 실패면 None. ImageAsset::add_image_ready_handler, 원본 addImageReadyHandler 의 함수)
pub type ImageReadyHandler = Box<dyn FnOnce(Option<Rc<Image>>)>;

//==============================================================================
/// 이미지 애셋.
/// - 바이트가 다 오면 처음 get_image 할 때 풀어 Image 로 든다. (PNG, JPEG 같은 Image::load_from_memory 의 형식)
///
/// # 예제
/// 저장소의 PNG 를 읽어 크기 보기
/// ```rust
/// use vanilla::{Engine, EngineConfiguration, ImageAsset, Vector2};
///
/// let engine = Engine::new(EngineConfiguration::new());
/// let mut image_asset = ImageAsset::new();
/// let load_handle = image_asset.load(&engine, "examples/assets/atlas/icons.png");
/// assert!(load_handle.is_loaded());
/// let image = image_asset.get_image().expect("decoded image");
/// assert_eq!(image.get_width(), 128);
/// assert_eq!(image_asset.get_image_size(), Vector2::create(128.0, 128.0));
/// ```
//==============================================================================
pub struct ImageAsset {
	asset_base: AssetBase,
	image: Option<Rc<Image>>,
	is_decode_failed: bool,
	/// 읽기 차례 번호. (새로 읽거나 내리면 늘고, 기다리는 퓨처가 나눠 들고 자기 읽기가 바뀌었는지 본다)
	load_number: Rc<Cell<u64>>,
}

impl ImageAsset {
	//==============================================================================
	/// 생성.
	///
	/// # 돌려줌
	/// 요청 전의 빈 이미지 애셋.
	//==============================================================================
	pub fn new() -> ImageAsset {
		ImageAsset {
			asset_base: AssetBase::new(AssetType::Image),
			image: None,
			is_decode_failed: false,
			load_number: Rc::new(Cell::new(0)),
		}
	}

	//==============================================================================
	/// 읽기 요청. (원본 load, await 할 수 있는 읽기 손잡이를 돌려준다. 풀기까지 끝나야 끝난다)
	/// - 이미 요청했으면 다시 하지 않고 처음 손잡이를 돌려준다.
	///
	/// # 인자
	/// - `engine`: 바이트를 부탁할 엔진.
	/// - `asset_path`: 애셋 경로. (데스크탑은 애셋 폴더 기준, 웹은 asset_base_url 기준, data: 주소도 된다)
	///
	/// # 돌려줌
	/// 읽기 손잡이. (데스크탑은 그 자리에서 바이트가 읽혀 있다. 못 읽으면 실패로 끝난다)
	//==============================================================================
	pub fn load(&mut self, engine: &Engine, asset_path: &str) -> AssetLoadHandle {
		let previous_load_handle = self.asset_base.get_load_handle().cloned();
		let load_handle = self.asset_base.request_load(engine, asset_path);
		let is_same_load = previous_load_handle.is_some_and(|previous_load_handle| previous_load_handle.is_same_load(&load_handle));
		if !is_same_load {
			self.advance_load_number();
		}
		load_handle.request_image_decode();
		// 풀린 그림은 이 엔진의 Graphic 이 로딩 화면 동안 올린다. (그래픽을 내어 준 동안이면 주인을 모른다)
		load_handle.set_image_owner(engine.get_graphic().map(|graphic| graphic.read_image_owner()));
		load_handle
	}

	//==============================================================================
	/// 이미 가진 바이트로 읽기. (원본 loadFromBytes, await 할 수 있는 읽기 손잡이를 돌려준다. 풀지 못하면 실패로 끝난다)
	/// - 앞서 푼 그림은 버리고 이 바이트로 다시 푼다.
	///
	/// # 인자
	/// - `asset_path`: 적어 둘 경로. (알림 글에 쓴다)
	/// - `bytes`: 그림 파일 바이트.
	///
	/// # 돌려줌
	/// 바이트가 다 읽힌 읽기 손잡이.
	///
	/// # 예제
	/// 파일 바이트로 읽기와 깨진 바이트
	/// ```rust
	/// use vanilla::ImageAsset;
	///
	/// let png_bytes = std::fs::read("examples/assets/atlas/icons.png").expect("png file");
	/// let mut image_asset = ImageAsset::new();
	/// image_asset.load_from_bytes("icons.png", png_bytes);
	/// assert_eq!(image_asset.get_image_size().x, 128.0);
	/// image_asset.load_from_bytes("broken.png", vec![0, 1, 2, 3]);
	/// assert!(image_asset.get_image().is_none());
	/// assert_eq!(image_asset.get_image_size().x, 0.0);
	/// ```
	//==============================================================================
	pub fn load_from_bytes(&mut self, asset_path: &str, bytes: Vec<u8>) -> AssetLoadHandle {
		self.image = None;
		self.is_decode_failed = false;
		self.advance_load_number();
		// 웹: 원본처럼 브라우저가 형 없는 Blob 으로 풀 때까지 읽는 중이다. (풀면 바이트로 끝나고, 못 풀면 실패로 끝난다)
		#[cfg(target_arch = "wasm32")]
		{
			let load_handle = crate::core::asset::AssetLoadHandle::create_pending(asset_path);
			load_handle.request_image_decode();
			self.asset_base.unload();
			self.asset_base.load_from_handle(load_handle.clone());
			crate::platform::web::request_image_bytes_decode(bytes, load_handle.clone());
			return load_handle;
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			let load_handle = self.asset_base.load_from_bytes(asset_path, bytes);
			load_handle.request_image_decode();
			load_handle
		}
	}

	//==============================================================================
	/// 내리기.
	//==============================================================================
	pub fn unload(&mut self) {
		self.asset_base.unload();
		self.image = None;
		self.is_decode_failed = false;
		self.advance_load_number();
	}

	//==============================================================================
	/// 읽기 차례 넘기기. (새로 읽거나 내릴 때, 앞 차례를 기다리던 퓨처는 실패로 끝난다)
	//==============================================================================
	fn advance_load_number(&mut self) {
		let load_number = self.load_number.get();
		self.load_number.set(load_number.wrapping_add(1));
	}

	//==============================================================================
	/// 그림이 다 풀려 쓸 수 있는지. (원본 isImageReady, 웹 HTMLImageElement.decode 가 풀린 뒤, 유니티 AsyncOperation.isDone 자리)
	/// - 웹은 브라우저가 다 풀었으면 true 다. 데스크탑은 바이트가 왔으면 이 자리에서 풀어 본다. (get_image 와 같다, 푼 것은 담아 둔다)
	/// - 요청 전, 읽는 중, 읽기나 풀기에 실패했거나 내린 뒤에는 false 다.
	///
	/// # 돌려줌
	/// 그림을 바로 쓸 수 있으면 true. (get_image 가 Some)
	///
	/// # 예제
	/// 요청 전에는 false, 읽어 풀리면 true
	/// ```rust
	/// use vanilla::ImageAsset;
	///
	/// let mut image_asset = ImageAsset::new();
	/// assert!(!image_asset.is_image_ready());
	/// let png_bytes = std::fs::read("examples/assets/atlas/icons.png").expect("png file");
	/// image_asset.load_from_bytes("icons.png", png_bytes);
	/// assert!(image_asset.is_image_ready());
	/// image_asset.load_from_bytes("broken.png", vec![0, 1, 2, 3]);
	/// assert!(!image_asset.is_image_ready());
	/// ```
	//==============================================================================
	pub fn is_image_ready(&mut self) -> bool {
		self.get_image().is_some()
	}

	//==============================================================================
	/// 그림을 주 스레드 밖에서 미리 풀었는지. (읽기만 하고 막거나 풀지 않는다, 원본 isImageDecodedOffMainThread)
	/// - 데스크탑은 다 받은 그림 바이트를 일꾼 스레드가 미리 푼다. 일꾼이 푼 그림을 받았거나 다 풀어 두었으면 true 다.
	///   일꾼이 닿기 전에 get_image 같은 것이 그림을 찾으면 주 스레드가 그 자리에서 풀고 false 다. (화소는 같다)
	/// - 웹은 브라우저가 img.decode 로 비동기로 푼 그림이면 true 다.
	/// - 요청 전, 읽는 중, 읽기나 풀기에 실패했거나 내린 뒤에는 false 다.
	///
	/// # 돌려줌
	/// 그림을 주 스레드 밖에서 풀었으면 true.
	///
	/// # 예제
	/// 요청 전에는 false, 그림을 찾고 나면 누가 풀었는지 남는다
	/// ```rust
	/// use vanilla::ImageAsset;
	///
	/// let mut image_asset = ImageAsset::new();
	/// assert!(!image_asset.is_image_decoded_off_main_thread());
	/// let png_bytes = std::fs::read("examples/assets/atlas/icons.png").expect("png file");
	/// image_asset.load_from_bytes("icons.png", png_bytes);
	/// let is_decoded_off_main_thread = image_asset.is_image_decoded_off_main_thread();
	/// assert!(image_asset.is_image_ready());
	/// assert!(!is_decoded_off_main_thread || image_asset.is_image_decoded_off_main_thread());
	/// image_asset.unload();
	/// assert!(!image_asset.is_image_decoded_off_main_thread());
	/// ```
	//==============================================================================
	pub fn is_image_decoded_off_main_thread(&self) -> bool {
		if self.is_decode_failed {
			return false;
		}
		self.asset_base.get_load_handle().is_some_and(|load_handle| load_handle.is_loaded() && load_handle.is_image_decoded_off_main_thread())
	}

	//==============================================================================
	/// 그림이 다 풀리기를 기다리는 퓨처. (원본 waitForImageReady, 웹 HTMLImageElement.decode 처럼 엔진 작업 안에서 await 한다)
	/// - 이미 풀렸으면 바로 그 그림으로 끝나고, 지금 차례의 읽기나 풀기가 실패하면 그 까닭으로 끝난다.
	/// - 요청 전이거나 내린 뒤면 바로 실패로 끝난다. 기다리는 동안 다시 읽거나 내리면 실패로 끝난다. (decode 가 src 를 바꾸면 거부되는 것과 같다)
	/// - 퓨처는 애셋을 빌리지 않아서 씬이 든 애셋에도 쓸 수 있다. 데스크탑은 읽기가 곧 풀기라 처음 볼 때 끝난다.
	///
	/// # 돌려줌
	/// 다 풀린 그림(get_image 와 같은 것)이나 실패 까닭으로 끝나는 퓨처.
	///
	/// # 예제
	/// 엔진 작업에서 풀리기를 기다리기
	/// ```rust
	/// use vanilla::{Engine, EngineConfiguration, ImageAsset};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let mut image_asset = ImageAsset::new();
	/// image_asset.load(&engine, "examples/assets/atlas/icons.png");
	/// let image_ready_future = image_asset.wait_for_image_ready();
	/// let empty_future = ImageAsset::new().wait_for_image_ready();
	/// let task_handle = engine.spawn_task(|_engine_context| async move {
	/// 	let image = image_ready_future.await.expect("decoded image");
	/// 	assert_eq!(image.get_width(), 128);
	/// 	assert!(empty_future.await.is_err());
	/// });
	/// assert!(task_handle.is_finished());
	/// assert!(image_asset.is_image_ready());
	/// ```
	//==============================================================================
	pub fn wait_for_image_ready(&self) -> ImageReadyFuture {
		ImageReadyFuture {
			ready_image: self.image.clone(),
			is_decode_failed: self.is_decode_failed,
			load_handle: self.asset_base.get_load_handle().cloned(),
			load_number: self.load_number.get(),
			current_load_number: self.load_number.clone(),
		}
	}

	//==============================================================================
	/// 그림이 다 풀리면 부를 함수 넣기. (원본 addImageReadyHandler, 유니티 AsyncOperation.completed 자리, 한 번만 부른다)
	/// - 이미 풀렸으면 이 자리에서 그림으로, 요청 전이거나 실패했으면 이 자리에서 None 으로 부른다.
	/// - 읽는 중이면 엔진 작업으로 기다렸다가 그 읽기가 끝나는 프레임에 그림이나 None 으로 부른다. 기다리는 동안 다시 읽거나 내리면 None 으로 부른다.
	///
	/// # 인자
	/// - `engine`: 기다릴 엔진 작업을 맡을 엔진. (spawn_task)
	/// - `image_ready_handler`: 다 풀린 그림을 받는 함수. (실패면 None)
	///
	/// # 예제
	/// 그림이 풀리면 크기 적기
	/// ```rust
	/// use std::cell::Cell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, ImageAsset};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let mut image_asset = ImageAsset::new();
	/// image_asset.load(&engine, "examples/assets/atlas/icons.png");
	/// let image_width = Rc::new(Cell::new(0));
	/// let image_width_for_handler = image_width.clone();
	/// image_asset.add_image_ready_handler(&engine, Box::new(move |image| {
	/// 	if let Some(image) = image {
	/// 		image_width_for_handler.set(image.get_width());
	/// 	}
	/// }));
	/// assert_eq!(image_width.get(), 128);
	/// ```
	//==============================================================================
	pub fn add_image_ready_handler(&self, engine: &Engine, image_ready_handler: ImageReadyHandler) {
		let image_ready_future = self.wait_for_image_ready();
		engine.spawn_task(move |_engine_context| async move {
			let image_ready_result = image_ready_future.await;
			image_ready_handler(image_ready_result.ok());
		});
	}

	//==============================================================================
	/// 이미지. (다 읽히기 전이거나 풀기에 실패하면 None)
	/// - 처음 부를 때 한 번 풀고 그 뒤로는 푼 것을 돌려준다. 풀지 못하면 표준 에러에 까닭을 찍고 다시 풀지 않는다.
	///
	/// # 돌려줌
	/// 푼 이미지. 요청 전이거나 읽는 중이거나 읽기나 풀기에 실패했으면 None.
	//==============================================================================
	pub fn get_image(&mut self) -> Option<Rc<Image>> {
		if let Some(image) = &self.image {
			return Some(image.clone());
		}
		if self.is_decode_failed {
			return None;
		}
		if let Some(decoded_image) = self.asset_base.get_load_handle().and_then(|load_handle| load_handle.get_decoded_image()) {
			self.image = Some(decoded_image.clone());
			return Some(decoded_image);
		}
		let load_handle = self.asset_base.get_load_handle()?.clone();
		let bytes = self.asset_base.get_bytes()?;
		match load_handle.decode_image_bytes(&bytes) {
			Ok(image) => {
				self.image = Some(image.clone());
				Some(image)
			}
			Err(error) => {
				eprintln!("ImageAsset: {} ({})", error, self.asset_base.get_asset_path());
				self.is_decode_failed = true;
				None
			}
		}
	}

	//==============================================================================
	/// 이미지 크기. (픽셀, 아직 없으면 0)
	///
	/// # 돌려줌
	/// 이미지의 가로와 세로. (픽셀) 이미지가 없으면 (0, 0).
	//==============================================================================
	pub fn get_image_size(&mut self) -> Vector2 {
		match self.get_image() {
			Some(image) => {
				Vector2::create(image.get_width() as f64, image.get_height() as f64)
			}
			None => {
				Vector2::zero()
			}
		}
	}
}

//==============================================================================
/// 그림이 다 풀리기를 기다리는 퓨처. (ImageAsset::wait_for_image_ready, 원본 waitForImageReady 의 프로미스 자리)
/// - 엔진 작업 안에서 await 한다. 아직이면 다음 프레임에 다시 본다. 끝나면 다 풀린 그림, 실패하면 까닭이다.
///
/// # 예제
/// 읽는 중에는 기다리고, 바이트가 오면 풀린 그림으로 끝난다
/// ```rust
/// use std::future::Future;
/// use std::pin::Pin;
/// use std::task::{Context, Poll, Waker};
/// use vanilla::{Asset, AssetLoadHandle, ImageAsset};
///
/// let load_handle = AssetLoadHandle::create_pending("icons.png");
/// let mut image_asset = ImageAsset::new();
/// image_asset.get_asset_base_mut().load_from_handle(load_handle.clone());
/// let mut image_ready_future = image_asset.wait_for_image_ready();
/// let mut context = Context::from_waker(Waker::noop());
/// assert!(Pin::new(&mut image_ready_future).poll(&mut context).is_pending());
/// load_handle.finish(Ok(std::fs::read("examples/assets/atlas/icons.png").expect("png file")));
/// match Pin::new(&mut image_ready_future).poll(&mut context) {
/// 	Poll::Ready(Ok(image)) => {
/// 		assert_eq!(image.get_width(), 128);
/// 	}
/// 	_ => {
/// 		panic!("image not ready");
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct ImageReadyFuture {
	/// 만들 때 이미 풀려 있던 그림. (있으면 바로 끝난다)
	ready_image: Option<Rc<Image>>,
	/// 만들 때 이미 풀기에 실패했는지.
	is_decode_failed: bool,
	/// 기다릴 읽기 손잡이. (요청 전이면 None)
	load_handle: Option<AssetLoadHandle>,
	/// 만들 때의 읽기 차례 번호.
	load_number: u64,
	/// 애셋의 지금 읽기 차례 번호. (다르면 기다리는 동안 다시 읽거나 내린 것)
	current_load_number: Rc<Cell<u64>>,
}

impl std::fmt::Debug for ImageReadyFuture {
	//==============================================================================
	/// 디버그 출력. (읽기 손잡이와 차례 번호, 풀려 있던 그림은 있는지만)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("ImageReadyFuture").field("has_ready_image", &self.ready_image.is_some()).field("is_decode_failed", &self.is_decode_failed).field("load_handle", &self.load_handle).field("load_number", &self.load_number).finish()
	}
}

impl Future for ImageReadyFuture {
	type Output = Result<Rc<Image>, String>;

	//==============================================================================
	/// 다 풀렸는지 보기. (풀렸으면 그림, 실패했으면 까닭, 아직이면 다음 프레임에 다시 본다)
	/// - 바이트가 왔는데 아무도 풀지 않았으면 여기서 풀어 손잡이에 둔다. (ImageAsset::get_image, AssetLoader 가 그대로 쓴다)
	//==============================================================================
	fn poll(self: Pin<&mut ImageReadyFuture>, context: &mut Context<'_>) -> Poll<Result<Rc<Image>, String>> {
		if let Some(ready_image) = &self.ready_image {
			return Poll::Ready(Ok(ready_image.clone()));
		}
		let load_handle = match &self.load_handle {
			Some(load_handle) => {
				load_handle.clone()
			}
			None => {
				return Poll::Ready(Err(String::from("ImageAsset: 읽기를 요청하기 전에 기다렸습니다")));
			}
		};
		if self.current_load_number.get() != self.load_number {
			return Poll::Ready(Err(format!("ImageAsset: 기다리는 동안 다시 읽거나 내렸습니다 ({})", load_handle.get_asset_path())));
		}
		if self.is_decode_failed {
			return Poll::Ready(Err(format!("그림을 풀지 못했습니다 ({})", load_handle.get_asset_path())));
		}
		let mut load_future = AssetLoadFuture::new(Some(load_handle.clone()));
		let bytes = match Pin::new(&mut load_future).poll(context) {
			Poll::Pending => {
				return Poll::Pending;
			}
			Poll::Ready(Err(error_message)) => {
				return Poll::Ready(Err(error_message));
			}
			Poll::Ready(Ok(bytes)) => {
				bytes
			}
		};
		if let Some(decoded_image) = load_handle.get_decoded_image() {
			return Poll::Ready(Ok(decoded_image));
		}
		match load_handle.decode_image_bytes(&bytes) {
			Ok(image) => {
				load_handle.set_decoded_image(image.clone());
				Poll::Ready(Ok(image))
			}
			Err(error_message) => {
				Poll::Ready(Err(format!("그림을 풀지 못했습니다 ({}): {}", load_handle.get_asset_path(), error_message)))
			}
		}
	}
}

impl Default for ImageAsset {
	//==============================================================================
	/// 요청 전의 빈 이미지 애셋. (new 와 같다)
	//==============================================================================
	fn default() -> ImageAsset {
		ImageAsset::new()
	}
}

impl Asset for ImageAsset {
	//==============================================================================
	/// 공통 상태.
	//==============================================================================
	fn get_asset_base(&self) -> &AssetBase {
		&self.asset_base
	}

	//==============================================================================
	/// 공통 상태. (변경용)
	//==============================================================================
	fn get_asset_base_mut(&mut self) -> &mut AssetBase {
		&mut self.asset_base
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::engine::EngineConfiguration;
	use std::cell::RefCell;
	use std::task::Waker;

	//==============================================================================
	/// 시험 그림 바이트.
	//==============================================================================
	fn read_png_bytes() -> Vec<u8> {
		std::fs::read("examples/assets/atlas/icons.png").expect("png file")
	}

	//==============================================================================
	/// 퓨처를 한 번 보기.
	//==============================================================================
	fn poll_once(image_ready_future: &mut ImageReadyFuture) -> Poll<Result<Rc<Image>, String>> {
		let mut context = Context::from_waker(Waker::noop());
		Pin::new(image_ready_future).poll(&mut context)
	}

	//==============================================================================
	/// 함수가 받은 것 모으기. (그림이면 가로, 실패면 None)
	//==============================================================================
	fn create_handler_log() -> (Rc<RefCell<Vec<Option<u32>>>>, ImageReadyHandler) {
		let handler_log = Rc::new(RefCell::new(Vec::new()));
		let handler_log_for_handler = handler_log.clone();
		let image_ready_handler: ImageReadyHandler = Box::new(move |image: Option<Rc<Image>>| {
			handler_log_for_handler.borrow_mut().push(image.map(|image| image.get_width()));
		});
		(handler_log, image_ready_handler)
	}

	//==============================================================================
	/// 요청 전: false, 기다리면 바로 실패, 함수는 그 자리에서 None. (원본 tests/resource/imageassetready.test.mjs 와 같은 경우)
	//==============================================================================
	#[test]
	fn image_ready_before_request_fails_at_once() {
		let engine = Engine::new(EngineConfiguration::new());
		let mut image_asset = ImageAsset::new();
		assert!(!image_asset.is_image_ready());
		assert!(matches!(poll_once(&mut image_asset.wait_for_image_ready()), Poll::Ready(Err(_))));
		let (handler_log, image_ready_handler) = create_handler_log();
		image_asset.add_image_ready_handler(&engine, image_ready_handler);
		assert_eq!(*handler_log.borrow(), vec![None]);
	}

	//==============================================================================
	/// 읽는 중: false 이고, 바이트가 오면 기다린 것이 모두 풀린 그림으로 끝난다. 풀린 뒤에는 바로 끝난다.
	//==============================================================================
	#[test]
	fn image_ready_waits_for_pending_load() {
		let engine = Engine::new(EngineConfiguration::new());
		let load_handle = AssetLoadHandle::create_pending("icons.png");
		let mut image_asset = ImageAsset::new();
		image_asset.get_asset_base_mut().load_from_handle(load_handle.clone());
		assert!(!image_asset.is_image_ready());
		let mut image_ready_future = image_asset.wait_for_image_ready();
		assert!(poll_once(&mut image_ready_future).is_pending());
		let (handler_log, image_ready_handler) = create_handler_log();
		image_asset.add_image_ready_handler(&engine, image_ready_handler);
		assert!(handler_log.borrow().is_empty());
		load_handle.finish(Ok(read_png_bytes()));
		let image = match poll_once(&mut image_ready_future) {
			Poll::Ready(Ok(image)) => {
				image
			}
			_ => {
				panic!("image not ready");
			}
		};
		assert_eq!(image.get_width(), 128);
		crate::core::task::poll_tasks(&engine, &mut [], &mut []);
		assert_eq!(*handler_log.borrow(), vec![Some(128)]);
		assert!(image_asset.is_image_ready());
		assert!(Rc::ptr_eq(&image_asset.get_image().expect("image"), &image));

		let (ready_handler_log, ready_image_ready_handler) = create_handler_log();
		image_asset.add_image_ready_handler(&engine, ready_image_ready_handler);
		assert_eq!(*ready_handler_log.borrow(), vec![Some(128)]);
		assert!(matches!(poll_once(&mut image_asset.wait_for_image_ready()), Poll::Ready(Ok(_))));

		image_asset.unload();
		assert!(!image_asset.is_image_ready());
		assert!(matches!(poll_once(&mut image_asset.wait_for_image_ready()), Poll::Ready(Err(_))));
	}

	//==============================================================================
	/// 데스크탑 미리 풀기: 받은 그림은 일꾼 스레드가 풀고, 다 푼 뒤 찾으면 일꾼이 푼 것이라고 남는다. 화소는 그 자리에서 푼 것과 같다.
	//==============================================================================
	#[test]
	fn worker_decoded_image_is_reported() {
		let png_bytes = std::fs::read("examples/assets/atlas/icons.png").expect("png file");
		let expected_image = Image::load_from_memory(&png_bytes).expect("decode");
		let mut image_asset = ImageAsset::new();
		assert!(!image_asset.is_image_decoded_off_main_thread());
		let load_handle = image_asset.load_from_bytes("icons.png", png_bytes);
		let started_instant = std::time::Instant::now();
		while !image_asset.is_image_decoded_off_main_thread() {
			assert!(started_instant.elapsed().as_secs() < 20, "일꾼이 풀지 않음");
			std::thread::sleep(std::time::Duration::from_millis(1));
		}
		let image = image_asset.get_image().expect("image");
		assert!(image_asset.is_image_decoded_off_main_thread());
		assert!(load_handle.is_image_decoded_off_main_thread());
		assert_eq!(&*image.get_pixels(), &*expected_image.get_pixels());
		// 일꾼이 닿기 전에 찾으면 그 자리에서 풀어 false 다. (바로 찾는 것은 일꾼보다 빠를 수도 느릴 수도 있어 화소만 본다)
		let mut other_asset = ImageAsset::new();
		other_asset.load_from_bytes("icons.png", std::fs::read("examples/assets/atlas/icons.png").expect("png file"));
		assert_eq!(&*other_asset.get_image().expect("image").get_pixels(), &*expected_image.get_pixels());
		other_asset.load_from_bytes("broken.png", vec![0, 1, 2, 3]);
		assert!(other_asset.get_image().is_none());
		assert!(!other_asset.is_image_decoded_off_main_thread());
	}

	//==============================================================================
	/// 받기 실패와 풀기 실패: 기다림은 실패, 함수는 None, 준비되지 않음.
	//==============================================================================
	#[test]
	fn image_ready_fails_on_load_or_decode_failure() {
		let engine = Engine::new(EngineConfiguration::new());
		for result in [Err(String::from("not found")), Ok(vec![1, 2, 3, 4])] {
			let load_handle = AssetLoadHandle::create_pending("broken.png");
			load_handle.request_image_decode();
			let mut image_asset = ImageAsset::new();
			image_asset.get_asset_base_mut().load_from_handle(load_handle.clone());
			let mut image_ready_future = image_asset.wait_for_image_ready();
			let (handler_log, image_ready_handler) = create_handler_log();
			image_asset.add_image_ready_handler(&engine, image_ready_handler);
			load_handle.finish(result);
			assert!(matches!(poll_once(&mut image_ready_future), Poll::Ready(Err(_))));
			crate::core::task::poll_tasks(&engine, &mut [], &mut []);
			assert_eq!(*handler_log.borrow(), vec![None]);
			assert!(!image_asset.is_image_ready());
			assert!(matches!(poll_once(&mut image_asset.wait_for_image_ready()), Poll::Ready(Err(_))));
		}
		let mut image_asset = ImageAsset::new();
		image_asset.load_from_bytes("broken.png", vec![0, 1, 2, 3]);
		let (handler_log, image_ready_handler) = create_handler_log();
		image_asset.add_image_ready_handler(&engine, image_ready_handler);
		assert_eq!(*handler_log.borrow(), vec![None]);
	}

	//==============================================================================
	/// 기다리는 동안 다시 읽거나 내리면 그 기다림은 실패로 끝나고, 새 읽기를 기다린 것은 새 그림으로 끝난다.
	//==============================================================================
	#[test]
	fn image_ready_fails_when_load_is_replaced() {
		let load_handle = AssetLoadHandle::create_pending("icons.png");
		let mut image_asset = ImageAsset::new();
		image_asset.get_asset_base_mut().load_from_handle(load_handle.clone());
		let mut replaced_future = image_asset.wait_for_image_ready();
		image_asset.load_from_bytes("icons.png", read_png_bytes());
		load_handle.finish(Ok(read_png_bytes()));
		assert!(matches!(poll_once(&mut replaced_future), Poll::Ready(Err(_))));
		assert!(matches!(poll_once(&mut image_asset.wait_for_image_ready()), Poll::Ready(Ok(_))));

		let pending_handle = AssetLoadHandle::create_pending("icons.png");
		let mut pending_image_asset = ImageAsset::new();
		pending_image_asset.get_asset_base_mut().load_from_handle(pending_handle.clone());
		let mut unloaded_future = pending_image_asset.wait_for_image_ready();
		pending_image_asset.unload();
		pending_handle.finish(Ok(read_png_bytes()));
		assert!(matches!(poll_once(&mut unloaded_future), Poll::Ready(Err(_))));
	}

	//==============================================================================
	/// 같은 손잡이로 다시 load 하면 차례가 바뀌지 않아 기다림이 이어진다. (load 는 이미 요청했으면 처음 손잡이를 돌려준다)
	//==============================================================================
	#[test]
	fn image_ready_keeps_waiting_on_same_load() {
		let engine = Engine::new(EngineConfiguration::new());
		let mut image_asset = ImageAsset::new();
		image_asset.load(&engine, "examples/assets/atlas/icons.png");
		let mut image_ready_future = image_asset.wait_for_image_ready();
		image_asset.load(&engine, "examples/assets/atlas/icons.png");
		assert!(matches!(poll_once(&mut image_ready_future), Poll::Ready(Ok(_))));
	}
}
