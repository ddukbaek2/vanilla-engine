//==============================================================================
//! 플랫폼 서비스. (출시처와 기기의 계정, 도전 과제, 클라우드 세이브)
//! - 게임은 PlatformService 트레이트 하나로 쓰고, 기기마다 다른 SDK 는 그 뒤에 숨긴다. 기기를 바꿔도 게임 코드는 그대로다.
//! - 엔진에 든 구현: 엑스박스 PC(윈도우) 의 GdkPlatformService. (platform/service/gdk.rs, Microsoft GDK)
//! - 비공개 SDK 를 쓰는 기기(콘솔)의 구현은 이 저장소에 두지 않는다. 따로 둔 크레이트가 PlatformService 를 구현하고, 게임이 그것을 Engine::set_platform_service 에 넘긴다.
//! - 기다리는 일은 모두 Promise 를 돌려준다. 끝난 일은 엔진이 프레임마다 PlatformService::update 를 불러 주 스레드에서 푼다.
//! - 하지 않는 일은 구현하지 않으면 된다. 기본 구현은 PlatformServiceErrorKind::NotSupported 로 끝난다.
//!
//! # 예제
//! 로그인하고, 플랫폼의 세이브 저장소를 쓰고, 도전 과제를 채우기
//! ```rust,no_run
//! use vanilla::{Engine, EngineContext, PlatformServiceError, PlatformSignInMode, SaveGameManager};
//!
//! async fn start(engine_context: &mut EngineContext) -> Result<(), PlatformServiceError> {
//! 	let Some(sign_in) = engine_context.with(|engine| engine.with_platform_service(|service| service.sign_in(PlatformSignInMode::AllowUi))) else {
//! 		return Ok(());
//! 	};
//! 	println!("{}", sign_in.await?.display_name);
//! 	if let Some(save_storage) = engine_context.with(|engine| engine.with_platform_service(|service| service.request_save_storage())) {
//! 		let mut save_game_manager = SaveGameManager::new("game", 1);
//! 		save_game_manager.set_storage(save_storage.await?);
//! 	}
//! 	if let Some(progress) = engine_context.with(|engine| engine.with_platform_service(|service| service.set_achievement_progress("1", 100))) {
//! 		progress.await?;
//! 	}
//! 	Ok(())
//! }
//!
//! fn attach(engine: &Engine) {
//! 	engine.spawn_task(|mut engine_context: EngineContext| async move {
//! 		if let Err(error) = start(&mut engine_context).await {
//! 			println!("{}", error);
//! 		}
//! 	});
//! }
//! ```
//==============================================================================
use crate::core::task::Promise;
use crate::misc::savestorage::SaveStorage;

// 엑스박스 PC. (Microsoft GDK, 함수 표는 실행할 때 DLL 에서 읽는다. 시험은 가짜 함수 표로 어느 데스크탑에서나 돈다)
#[cfg(any(target_os = "windows", all(test, not(target_arch = "wasm32"))))]
pub mod gdk;
#[cfg(any(target_os = "windows", all(test, not(target_arch = "wasm32"))))]
pub(crate) mod gdkfunctions;

//==============================================================================
/// 플랫폼 서비스가 실패한 까닭의 갈래.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformServiceErrorKind {
	/// 이 플랫폼 서비스가 하지 않는 일이다.
	NotSupported,
	/// 플랫폼 서비스를 쓸 수 없다. (SDK 의 DLL 이나 실행 환경이 없다)
	NotAvailable,
	/// 아직 시작하지 않았거나 이미 끝났다.
	NotInitialized,
	/// 게임 등록 정보가 없거나 틀리다. (타이틀 번호, 서비스 구성 번호, 꾸러미 이름)
	NotConfigured,
	/// 로그인한 사용자가 없다. (화면 없이 로그인했는데 기본 사용자가 없는 것도 든다)
	NotSignedIn,
	/// 사용자가 닫았거나 엔진이 끝나며 그만두었다.
	Cancelled,
	/// 그 밖의 실패. (PlatformServiceError::code 로 본다)
	Failed,
}

//==============================================================================
/// 플랫폼 서비스의 실패.
///
/// # 예제
/// 갈래로 가르기
/// ```rust
/// use vanilla::{PlatformServiceError, PlatformServiceErrorKind};
///
/// let error = PlatformServiceError::new(PlatformServiceErrorKind::NotSignedIn, 0, "sign_in");
/// assert_eq!(error.kind, PlatformServiceErrorKind::NotSignedIn);
/// assert_eq!(error.to_string(), "sign_in: NotSignedIn");
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformServiceError {
	/// 갈래.
	pub kind: PlatformServiceErrorKind,
	/// 플랫폼이 준 오류 번호. (없으면 0, 윈도우는 HRESULT)
	pub code: i32,
	/// 실패한 일의 이름.
	pub operation: String,
}

impl PlatformServiceError {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `kind`: 갈래.
	/// - `code`: 플랫폼이 준 오류 번호. (없으면 0)
	/// - `operation`: 실패한 일의 이름.
	///
	/// # 돌려줌
	/// 새 오류.
	//==============================================================================
	pub fn new(kind: PlatformServiceErrorKind, code: i32, operation: &str) -> PlatformServiceError {
		PlatformServiceError {
			kind,
			code,
			operation: operation.to_string(),
		}
	}
}

impl std::fmt::Display for PlatformServiceError {
	//==============================================================================
	/// 글로 쓰기. (일 이름: 갈래, 번호가 있으면 16 진수를 붙인다)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		if self.code == 0 {
			write!(formatter, "{}: {:?}", self.operation, self.kind)
		}
		else {
			write!(formatter, "{}: {:?} (0x{:08X})", self.operation, self.kind, self.code as u32)
		}
	}
}

impl std::error::Error for PlatformServiceError {}

//==============================================================================
/// 플랫폼 계정의 사용자.
///
/// # 예제
/// 사용자 하나
/// ```rust
/// use vanilla::PlatformUser;
///
/// let user = PlatformUser {
/// 	id: String::from("1000"),
/// 	display_name: String::from("Player"),
/// 	is_guest: false,
/// };
/// assert_eq!(user.display_name, "Player");
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformUser {
	/// 사용자 번호. (플랫폼 안에서 하나뿐인 글, 화면에 보이지 않는다)
	pub id: String,
	/// 화면에 보일 이름.
	pub display_name: String,
	/// 손님 계정인지.
	pub is_guest: bool,
}

//==============================================================================
/// 로그인 방식.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformSignInMode {
	/// 화면 없이. (기기에 이미 로그인한 기본 사용자, 없으면 NotSignedIn 으로 끝난다)
	Silent,
	/// 기본 사용자가 없으면 플랫폼의 로그인 화면을 띄운다.
	AllowUi,
}

//==============================================================================
/// 플랫폼 서비스 하나. (엔진에 하나만 끼운다, Engine::set_platform_service)
/// - 모든 함수는 주 스레드에서 불린다.
///
/// # 예제
/// 이름만 있는 플랫폼 서비스 (하지 않는 일은 NotSupported 로 끝난다)
/// ```rust
/// use std::future::Future;
/// use std::pin::Pin;
/// use std::task::{Context, Poll, Waker};
/// use vanilla::{PlatformService, PlatformServiceErrorKind, PlatformSignInMode};
///
/// struct EmptyPlatformService;
///
/// impl PlatformService for EmptyPlatformService {
/// 	fn get_name(&self) -> &str {
/// 		"empty"
/// 	}
/// }
///
/// let mut service = EmptyPlatformService;
/// let mut sign_in = service.sign_in(PlatformSignInMode::Silent);
/// let mut context = Context::from_waker(Waker::noop());
/// match Pin::new(&mut sign_in).poll(&mut context) {
/// 	Poll::Ready(Err(error)) => assert_eq!(error.kind, PlatformServiceErrorKind::NotSupported),
/// 	_ => panic!(),
/// }
/// ```
//==============================================================================
pub trait PlatformService {
	//==============================================================================
	/// 이름. (기록과 화면 표시용)
	///
	/// # 돌려줌
	/// 플랫폼 서비스의 이름.
	//==============================================================================
	fn get_name(&self) -> &str;

	//==============================================================================
	/// 시작. (Engine::set_platform_service 가 한 번 부른다)
	///
	/// # 돌려줌
	/// 쓸 수 있으면 Ok(()). 못 쓰면 Err(까닭)이고 엔진은 이 서비스를 끼우지 않는다.
	//==============================================================================
	fn initialize(&mut self) -> Result<(), PlatformServiceError> {
		Ok(())
	}

	//==============================================================================
	/// 프레임마다. (끝난 일의 Promise 를 푼다, 엔진이 async 작업을 폴링하기 바로 앞에 부른다)
	//==============================================================================
	fn update(&mut self) {}

	//==============================================================================
	/// 끝. (엔진이 끝나거나 서비스를 뺄 때 한 번 부른다. 남은 일은 Cancelled 로 풀고 SDK 를 놓는다)
	//==============================================================================
	fn shutdown(&mut self) {}

	//==============================================================================
	/// 로그인.
	///
	/// # 인자
	/// - `sign_in_mode`: 로그인 방식.
	///
	/// # 돌려줌
	/// 로그인한 사용자로 끝나는 Promise.
	//==============================================================================
	fn sign_in(&mut self, sign_in_mode: PlatformSignInMode) -> Promise<Result<PlatformUser, PlatformServiceError>> {
		let _ = sign_in_mode;
		reject_not_supported("sign_in")
	}

	//==============================================================================
	/// 로그인한 사용자.
	///
	/// # 돌려줌
	/// 사용자. (로그인하지 않았으면 None)
	//==============================================================================
	fn get_signed_in_user(&self) -> Option<PlatformUser> {
		None
	}

	//==============================================================================
	/// 로그인한 사용자가 게임 밖에서 바뀌었는지 꺼내기. (엔진이 프레임마다 update 뒤에 부르고, 참이면 PageEvent::UserChanged 를 알린다)
	/// - 기기에서 로그아웃하거나 다른 사용자로 바뀐 것만 참이다. 게임이 부른 sign_in 으로 로그인한 것은 그 Promise 가 알리므로 들지 않는다.
	/// - 꺼내면 지운다. (바뀔 때마다 한 번만 참)
	///
	/// # 돌려줌
	/// 지난 부름 뒤에 바뀌었으면 true. 구현하지 않으면 false.
	///
	/// # 예제
	/// 로그아웃하면 처음 화면으로 돌아가기
	/// ```rust
	/// use std::cell::RefCell;
	/// use std::rc::Rc;
	/// use vanilla::{Engine, EngineConfiguration, PageEvent, PageEventListener};
	///
	/// let engine = Engine::new(EngineConfiguration::new());
	/// let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
	/// 	let is_signed_out = engine.with_platform_service(|service| service.get_signed_in_user().is_none()).unwrap_or(true);
	/// 	if page_event == PageEvent::UserChanged && is_signed_out {
	/// 		println!("back to title");
	/// 	}
	/// }));
	/// engine.add_page_event_listener(&page_event_listener);
	/// ```
	//==============================================================================
	fn take_user_changed(&mut self) -> bool {
		false
	}

	//==============================================================================
	/// 도전 과제의 진행도 정하기. (이미 그만큼 채운 도전 과제면 성공으로 끝난다)
	///
	/// # 인자
	/// - `achievement_id`: 도전 과제 이름. (플랫폼에 등록한 것)
	/// - `progress_percent`: 진행도. (0 ~ 100, 100 이면 풀린다)
	///
	/// # 돌려줌
	/// 플랫폼이 받으면 끝나는 Promise.
	//==============================================================================
	fn set_achievement_progress(&mut self, achievement_id: &str, progress_percent: u32) -> Promise<Result<(), PlatformServiceError>> {
		let _ = (achievement_id, progress_percent);
		reject_not_supported("set_achievement_progress")
	}

	//==============================================================================
	/// 로그인한 사용자의 세이브 저장소. (여기에 쓴 것은 플랫폼이 보관하고, 되는 플랫폼은 클라우드와 맞춘다)
	/// - 받은 저장소를 SaveGameManager::set_storage 에 그대로 준다.
	///
	/// # 돌려줌
	/// 세이브 저장소로 끝나는 Promise. (클라우드와 맞추는 동안 기다린다)
	//==============================================================================
	fn request_save_storage(&mut self) -> Promise<Result<Box<dyn SaveStorage>, PlatformServiceError>> {
		reject_not_supported("request_save_storage")
	}
}

//==============================================================================
/// 하지 않는 일이라고 바로 알리는 Promise.
//==============================================================================
fn reject_not_supported<T>(operation: &str) -> Promise<Result<T, PlatformServiceError>> {
	Promise::resolved(Err(PlatformServiceError::new(PlatformServiceErrorKind::NotSupported, 0, operation)))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::engine::{Engine, EngineConfiguration, PageEvent, PageEventListener};
	use std::cell::RefCell;
	use std::rc::Rc;

	//==============================================================================
	/// 부른 차례를 적는 플랫폼 서비스.
	//==============================================================================
	struct RecordingPlatformService {
		name: &'static str,
		is_available: bool,
		is_user_changed: bool,
		call_list: Rc<RefCell<Vec<String>>>,
	}

	impl RecordingPlatformService {
		//==============================================================================
		/// 부른 이름 적기.
		//==============================================================================
		fn record(&self, call_name: &str) {
			self.call_list.borrow_mut().push(format!("{} {}", self.name, call_name));
		}
	}

	impl PlatformService for RecordingPlatformService {
		//==============================================================================
		/// 이름.
		//==============================================================================
		fn get_name(&self) -> &str {
			self.name
		}

		//==============================================================================
		/// 시작. (쓸 수 없는 것으로 정했으면 실패)
		//==============================================================================
		fn initialize(&mut self) -> Result<(), PlatformServiceError> {
			self.record("initialize");
			if self.is_available {
				Ok(())
			}
			else {
				Err(PlatformServiceError::new(PlatformServiceErrorKind::NotAvailable, 0, "initialize"))
			}
		}

		//==============================================================================
		/// 사용자가 바뀌었는지 꺼내기.
		//==============================================================================
		fn take_user_changed(&mut self) -> bool {
			std::mem::take(&mut self.is_user_changed)
		}

		//==============================================================================
		/// 끝.
		//==============================================================================
		fn shutdown(&mut self) {
			self.record("shutdown");
		}
	}

	//==============================================================================
	/// 새것을 끼우면 앞의 것을 먼저 끝내고, 시작에 실패한 것은 끼우지 않는다.
	//==============================================================================
	#[test]
	fn engine_replaces_and_removes_platform_service() {
		let engine = Engine::new(EngineConfiguration::new());
		let call_list = Rc::new(RefCell::new(Vec::new()));
		let create_service = |name, is_available| {
			Box::new(RecordingPlatformService {
				name,
				is_available,
				is_user_changed: false,
				call_list: call_list.clone(),
			})
		};
		assert_eq!(engine.with_platform_service(|service| service.get_name().to_string()), None);
		assert_eq!(engine.set_platform_service(create_service("first", true)), Ok(()));
		assert_eq!(engine.with_platform_service(|service| service.get_name().to_string()).as_deref(), Some("first"));
		assert!(engine.set_platform_service(create_service("second", false)).is_err());
		assert!(engine.with_platform_service(|_| ()).is_none());
		assert_eq!(engine.set_platform_service(create_service("third", true)), Ok(()));
		engine.remove_platform_service();
		engine.remove_platform_service();
		assert_eq!(*call_list.borrow(), ["first initialize", "first shutdown", "second initialize", "third initialize", "third shutdown"]);
	}
	//==============================================================================
	/// 사용자가 바뀌면 다음 프레임에 한 번만 알리고, 리스너가 서비스를 빌릴 수 있다. (원본 크롬 시험 platformservicechrome 과 같은 검사)
	//==============================================================================
	#[test]
	fn user_change_reaches_page_event_listener() {
		let engine = Engine::new(EngineConfiguration::new());
		let call_list = Rc::new(RefCell::new(Vec::new()));
		engine.set_platform_service(Box::new(RecordingPlatformService { name: "service", is_available: true, is_user_changed: true, call_list })).unwrap();
		let received_list: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
		let received_list_for_listener = received_list.clone();
		let page_event_listener: PageEventListener = Rc::new(RefCell::new(move |page_event: PageEvent| {
			let service_name = engine.with_platform_service(|service| service.get_name().to_string()).unwrap();
			received_list_for_listener.borrow_mut().push(format!("{:?} {}", page_event, service_name));
		}));
		engine.add_page_event_listener(&page_event_listener);
		engine.update_platform_service();
		engine.update_platform_service();
		assert_eq!(*received_list.borrow(), ["UserChanged service"]);
	}
}
