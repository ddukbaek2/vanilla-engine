//==============================================================================
//! 엑스박스 PC 의 플랫폼 서비스. (Microsoft GDK 의 게이밍 런타임과 엑스박스 서비스)
//! - 로그인은 XUser, 세이브 폴더는 XGameSaveFiles, 도전 과제는 엑스박스 서비스(XSAPI)로 한다.
//! - GDK 의 비동기 일은 운영체제 스레드 풀에서 돌고, 끝남은 주 스레드의 update 가 프레임마다 물어봐서 푼다. 그래서 다른 스레드에서 게임 코드가 불리지 않는다.
//! - 쓰려면: 게임 실행 파일 옆에 MicrosoftGame.config, 자기 GDK 에서 옮긴 DLL(gdkfunctions.rs 의 머리말, 그리고 엑스박스 서비스가 기대는 libHttpClient.dll 과 XCurl.dll)을 두고, 윈도우에 게이밍 서비스가 깔려 있어야 한다.
//!
//! # 예제
//! 끼우기 (DLL 이나 게이밍 서비스가 없는 윈도우에서는 Err 이고 게임은 그대로 돈다)
//! ```rust,ignore
//! use vanilla::{Engine, GdkPlatformService, GdkPlatformServiceOptions};
//!
//! fn attach(engine: &Engine) {
//! 	let options = GdkPlatformServiceOptions {
//! 		service_configuration_id: String::from("00000000-0000-0000-0000-000000000000"),
//! 		is_xbox_service_enabled: true,
//! 	};
//! 	if let Err(error) = engine.set_platform_service(Box::new(GdkPlatformService::new(options))) {
//! 		println!("{}", error);
//! 	}
//! }
//! ```
//==============================================================================
use crate::core::task::{Promise, PromiseResolver};
use crate::misc::foldersavestorage::FolderSaveStorage;
use crate::misc::savestorage::SaveStorage;
use crate::platform::service::gdkfunctions::*;
use crate::platform::service::{PlatformService, PlatformServiceError, PlatformServiceErrorKind, PlatformSignInMode, PlatformUser};
use std::ffi::{c_char, CStr, CString};
use std::path::PathBuf;
use std::ptr::null_mut;

//==============================================================================
/// 엑스박스 PC 플랫폼 서비스의 설정. (파트너 센터의 제품 설정에 있는 값)
///
/// # 예제
/// 도전 과제를 쓰지 않는 게임의 설정 (윈도우에만 있는 타입이라 다른 운영체제에서는 컴파일되지 않는다)
/// ```rust,ignore
/// use vanilla::{GdkPlatformService, GdkPlatformServiceOptions};
///
/// let options = GdkPlatformServiceOptions {
/// 	service_configuration_id: String::from("00000000-0000-0000-0000-000000000000"),
/// 	is_xbox_service_enabled: false,
/// };
/// let service = GdkPlatformService::new(options);
/// ```
//==============================================================================
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GdkPlatformServiceOptions {
	/// 서비스 구성 번호(SCID). (세이브 폴더와 도전 과제에 쓴다. 비면 그 둘은 NotConfigured 로 끝난다)
	pub service_configuration_id: String,
	/// 엑스박스 서비스를 쓰는지. (도전 과제. 끄면 그 DLL 을 열지 않는다)
	pub is_xbox_service_enabled: bool,
}

//==============================================================================
/// 로그인한 사용자.
//==============================================================================
struct SignedInUser {
	user_handle: UserHandle,
	user_number: u64,
	platform_user: PlatformUser,
	/// 엑스박스 서비스 컨텍스트. (서비스를 안 쓰면 None, 못 지었으면 Err(오류 번호))
	service_context: Option<Result<ServiceContextHandle, i32>>,
}

//==============================================================================
/// 끝나기를 기다리는 일의 갈래와 풀 손잡이.
//==============================================================================
enum PendingOperationKind {
	SignIn(PromiseResolver<Result<PlatformUser, PlatformServiceError>>),
	SaveStorage(PromiseResolver<Result<Box<dyn SaveStorage>, PlatformServiceError>>),
	Achievement(PromiseResolver<Result<(), PlatformServiceError>>),
}

//==============================================================================
/// 끝나기를 기다리는 일 하나.
//==============================================================================
struct PendingOperation {
	/// GDK 가 쓰고 있는 칸. (Box 에서 꺼낸 주소, 끝난 뒤 release_async_block 으로 돌려준다)
	async_block: *mut AsyncBlock,
	kind: PendingOperationKind,
	/// GDK 에 넘긴 글. (일이 끝날 때까지 주소가 살아 있게 든다)
	_text: Option<CString>,
}

//==============================================================================
/// 엑스박스 PC 의 플랫폼 서비스.
///
/// # 예제
/// 설정으로 짓기 (Engine::set_platform_service 에 넘긴다, 윈도우에만 있는 타입이라 다른 운영체제에서는 컴파일되지 않는다)
/// ```rust,ignore
/// use vanilla::{GdkPlatformService, GdkPlatformServiceOptions};
///
/// let service = GdkPlatformService::new(GdkPlatformServiceOptions::default());
/// ```
//==============================================================================
pub struct GdkPlatformService {
	options: GdkPlatformServiceOptions,
	/// 게이밍 런타임 함수. (initialize 가 DLL 에서 채운다)
	runtime_functions: Option<RuntimeFunctions>,
	/// 엑스박스 서비스 함수. (is_xbox_service_enabled 일 때만)
	service_functions: Option<ServiceFunctions>,
	/// 작업 줄. (일은 스레드 풀, 끝남은 update. 시작하지 않았으면 널)
	task_queue: TaskQueueHandle,
	is_runtime_initialized: bool,
	is_service_initialized: bool,
	signed_in_user: Option<SignedInUser>,
	/// 기기에서 로그아웃한 사용자를 놓았는지. (take_user_changed 가 꺼낸다)
	is_user_changed: bool,
	pending_operation_list: Vec<PendingOperation>,
}

impl GdkPlatformService {
	//==============================================================================
	/// 생성. (DLL 은 Engine::set_platform_service 가 부르는 initialize 에서 연다)
	///
	/// # 인자
	/// - `options`: 설정.
	///
	/// # 돌려줌
	/// 새 플랫폼 서비스.
	//==============================================================================
	pub fn new(options: GdkPlatformServiceOptions) -> GdkPlatformService {
		GdkPlatformService {
			options,
			runtime_functions: None,
			service_functions: None,
			task_queue: null_mut(),
			is_runtime_initialized: false,
			is_service_initialized: false,
			signed_in_user: None,
			is_user_changed: false,
			pending_operation_list: Vec::new(),
		}
	}

	//==============================================================================
	/// 함수 표 채우기. (이미 있으면 그대로)
	//==============================================================================
	fn load_functions(&mut self) -> Result<(), PlatformServiceError> {
		#[cfg(target_os = "windows")]
		{
			if self.runtime_functions.is_none() {
				self.runtime_functions = Some(RuntimeFunctions::load_library().map_err(|name| PlatformServiceError::new(PlatformServiceErrorKind::NotAvailable, 0, &name))?);
			}
			if self.options.is_xbox_service_enabled && self.service_functions.is_none() {
				self.service_functions = Some(ServiceFunctions::load_library().map_err(|name| PlatformServiceError::new(PlatformServiceErrorKind::NotAvailable, 0, &name))?);
			}
		}
		if self.runtime_functions.is_none() || (self.options.is_xbox_service_enabled && self.service_functions.is_none()) {
			return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotAvailable, 0, "initialize"));
		}
		Ok(())
	}

	//==============================================================================
	/// 시작한 게이밍 런타임의 함수. (시작하지 않았으면 NotInitialized)
	//==============================================================================
	fn get_ready_functions(&self, operation: &str) -> Result<RuntimeFunctions, PlatformServiceError> {
		match self.runtime_functions {
			Some(runtime_functions) if !self.task_queue.is_null() => {
				Ok(runtime_functions)
			}
			_ => {
				Err(PlatformServiceError::new(PlatformServiceErrorKind::NotInitialized, 0, operation))
			}
		}
	}

	//==============================================================================
	/// 서비스 구성 번호를 C 글로. (비었거나 널 글자가 들었으면 NotConfigured)
	//==============================================================================
	fn create_service_configuration_text(&self, operation: &str) -> Result<CString, PlatformServiceError> {
		if self.options.service_configuration_id.is_empty() {
			return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotConfigured, 0, operation));
		}
		CString::new(self.options.service_configuration_id.as_str()).map_err(|_| PlatformServiceError::new(PlatformServiceErrorKind::NotConfigured, 0, operation))
	}

	//==============================================================================
	/// 비동기 일에 쓸 칸. (끝날 때까지 자리가 그대로여야 해서 힙에 두고 주소로 다룬다)
	//==============================================================================
	fn create_async_block(&self) -> *mut AsyncBlock {
		Box::into_raw(Box::new(AsyncBlock {
			queue: self.task_queue,
			context: null_mut(),
			callback: None,
			internal: [null_mut(); 4],
		}))
	}

	//==============================================================================
	/// 로그인 시작.
	//==============================================================================
	fn start_sign_in(&mut self, sign_in_mode: PlatformSignInMode, resolver: PromiseResolver<Result<PlatformUser, PlatformServiceError>>) {
		let runtime_functions = match self.get_ready_functions("sign_in") {
			Ok(runtime_functions) => {
				runtime_functions
			}
			Err(error) => {
				resolver.reject(error);
				return;
			}
		};
		if let Some(platform_user) = self.get_signed_in_user() {
			resolver.resolve(Ok(platform_user));
			return;
		}
		let add_options = match sign_in_mode {
			PlatformSignInMode::Silent => {
				USER_ADD_DEFAULT_SILENTLY
			}
			PlatformSignInMode::AllowUi => {
				USER_ADD_DEFAULT_ALLOWING_UI
			}
		};
		let async_block = self.create_async_block();
		let result_code = unsafe { (runtime_functions.user_add_async)(add_options, async_block) };
		self.keep_operation(async_block, result_code, PendingOperationKind::SignIn(resolver), None);
	}

	//==============================================================================
	/// 세이브 저장소 받기 시작. (GDK 가 준 폴더를 FolderSaveStorage 로 싼다)
	//==============================================================================
	fn start_save_storage(&mut self) -> Result<Promise<Result<Box<dyn SaveStorage>, PlatformServiceError>>, PlatformServiceError> {
		let operation = "request_save_storage";
		let runtime_functions = self.get_ready_functions(operation)?;
		let configuration_text = self.create_service_configuration_text(operation)?;
		let user_handle = match &self.signed_in_user {
			Some(signed_in_user) => {
				signed_in_user.user_handle
			}
			None => {
				return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotSignedIn, 0, operation));
			}
		};
		let (promise, resolver) = Promise::create();
		let async_block = self.create_async_block();
		let result_code = unsafe { (runtime_functions.save_directory_async)(user_handle, configuration_text.as_ptr(), async_block) };
		self.keep_operation(async_block, result_code, PendingOperationKind::SaveStorage(resolver), Some(configuration_text));
		Ok(promise)
	}

	//==============================================================================
	/// 도전 과제 진행도 보내기 시작.
	//==============================================================================
	fn start_achievement(&mut self, achievement_id: &str, progress_percent: u32) -> Result<Promise<Result<(), PlatformServiceError>>, PlatformServiceError> {
		let operation = "set_achievement_progress";
		self.get_ready_functions(operation)?;
		let service_functions = match self.service_functions {
			Some(service_functions) if self.is_service_initialized => {
				service_functions
			}
			_ => {
				return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotConfigured, 0, operation));
			}
		};
		let (user_number, service_context) = match &self.signed_in_user {
			Some(signed_in_user) => {
				match signed_in_user.service_context {
					Some(Ok(service_context)) => {
						(signed_in_user.user_number, service_context)
					}
					Some(Err(result_code)) => {
						return Err(create_error(result_code, operation));
					}
					None => {
						return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotConfigured, 0, operation));
					}
				}
			}
			None => {
				return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotSignedIn, 0, operation));
			}
		};
		let achievement_text = CString::new(achievement_id).map_err(|_| PlatformServiceError::new(PlatformServiceErrorKind::NotConfigured, 0, operation))?;
		let (promise, resolver) = Promise::create();
		let async_block = self.create_async_block();
		let result_code = unsafe { (service_functions.achievement_update_async)(service_context, user_number, achievement_text.as_ptr(), progress_percent.min(100), async_block) };
		self.keep_operation(async_block, result_code, PendingOperationKind::Achievement(resolver), Some(achievement_text));
		Ok(promise)
	}

	//==============================================================================
	/// 시작한 일을 목록에 둔다. (시작부터 실패했으면 GDK 가 칸을 쓰지 않으니 바로 풀고 칸을 돌려준다)
	//==============================================================================
	fn keep_operation(&mut self, async_block: *mut AsyncBlock, result_code: i32, kind: PendingOperationKind, text: Option<CString>) {
		if result_code < 0 {
			release_async_block(async_block);
			reject_operation(kind, result_code);
			return;
		}
		self.pending_operation_list.push(PendingOperation {
			async_block,
			kind,
			_text: text,
		});
	}

	//==============================================================================
	/// 끝난 일의 결과를 읽어 Promise 를 푼다.
	//==============================================================================
	fn finish_operation(&mut self, runtime_functions: &RuntimeFunctions, operation: PendingOperation, status_code: i32) {
		let async_block = operation.async_block;
		match operation.kind {
			PendingOperationKind::SignIn(resolver) => {
				resolver.resolve(self.finish_sign_in(runtime_functions, async_block, status_code));
			}
			PendingOperationKind::SaveStorage(resolver) => {
				resolver.resolve(read_save_directory(runtime_functions, async_block, status_code).map(|directory| Box::new(FolderSaveStorage::new(directory)) as Box<dyn SaveStorage>));
			}
			PendingOperationKind::Achievement(resolver) => {
				// 이미 그만큼 채운 도전 과제는 성공이다.
				if status_code >= 0 || status_code == RESULT_NOT_MODIFIED {
					resolver.resolve(Ok(()));
				}
				else {
					resolver.reject(create_error(status_code, "set_achievement_progress"));
				}
			}
		}
		release_async_block(async_block);
	}

	//==============================================================================
	/// 로그인 결과 읽기. (먼저 끝난 로그인이 있으면 새 손잡이를 놓고 그 사용자를 돌려준다)
	//==============================================================================
	fn finish_sign_in(&mut self, runtime_functions: &RuntimeFunctions, async_block: *mut AsyncBlock, status_code: i32) -> Result<PlatformUser, PlatformServiceError> {
		let operation = "sign_in";
		if status_code < 0 {
			return Err(create_error(status_code, operation));
		}
		let mut user_handle: UserHandle = null_mut();
		let result_code = unsafe { (runtime_functions.user_add_result)(async_block, &mut user_handle) };
		if result_code < 0 {
			return Err(create_error(result_code, operation));
		}
		if let Some(platform_user) = self.get_signed_in_user() {
			unsafe { (runtime_functions.user_close_handle)(user_handle) };
			return Ok(platform_user);
		}
		let mut user_number: u64 = 0;
		let result_code = unsafe { (runtime_functions.user_get_id)(user_handle, &mut user_number) };
		if result_code < 0 {
			unsafe { (runtime_functions.user_close_handle)(user_handle) };
			return Err(create_error(result_code, operation));
		}
		let mut is_guest = false;
		if unsafe { (runtime_functions.user_get_is_guest)(user_handle, &mut is_guest) } < 0 {
			is_guest = false;
		}
		let platform_user = PlatformUser {
			id: user_number.to_string(),
			display_name: read_gamertag(runtime_functions, user_handle),
			is_guest,
		};
		let service_context = match self.service_functions {
			Some(service_functions) if self.is_service_initialized => {
				let mut context_handle: ServiceContextHandle = null_mut();
				let result_code = unsafe { (service_functions.context_create_handle)(user_handle, &mut context_handle) };
				Some(if result_code < 0 { Err(result_code) } else { Ok(context_handle) })
			}
			_ => {
				None
			}
		};
		self.signed_in_user = Some(SignedInUser {
			user_handle,
			user_number,
			platform_user: platform_user.clone(),
			service_context,
		});
		Ok(platform_user)
	}

	//==============================================================================
	/// 사용자의 손잡이를 놓는다.
	//==============================================================================
	fn release_user(&mut self) {
		if let Some(signed_in_user) = self.signed_in_user.take() {
			if let (Some(service_functions), Some(Ok(service_context))) = (self.service_functions, signed_in_user.service_context) {
				unsafe { (service_functions.context_close_handle)(service_context) };
			}
			if let Some(runtime_functions) = self.runtime_functions {
				unsafe { (runtime_functions.user_close_handle)(signed_in_user.user_handle) };
			}
		}
	}

	//==============================================================================
	/// 엑스박스 서비스 시작. (SCID 는 이 함수가 끝날 때까지만 살아 있으면 된다, 서비스가 옮겨 적는다)
	//==============================================================================
	fn initialize_service(&mut self) -> Result<(), PlatformServiceError> {
		let operation = "XblInitialize";
		let Some(service_functions) = self.service_functions else {
			return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotAvailable, 0, operation));
		};
		let configuration_text = self.create_service_configuration_text(operation)?;
		let arguments = ServiceInitializeArguments {
			queue: self.task_queue,
			service_configuration_id: configuration_text.as_ptr(),
		};
		let result_code = unsafe { (service_functions.service_initialize)(&arguments) };
		if result_code < 0 {
			return Err(create_error(result_code, operation));
		}
		self.is_service_initialized = true;
		Ok(())
	}

	//==============================================================================
	/// 엑스박스 서비스 끝. (끝날 때까지 기다린다)
	//==============================================================================
	fn cleanup_service(&mut self, runtime_functions: &RuntimeFunctions) {
		if !self.is_service_initialized {
			return;
		}
		self.is_service_initialized = false;
		if let Some(service_functions) = self.service_functions {
			let async_block = self.create_async_block();
			unsafe {
				if (service_functions.service_cleanup_async)(async_block) >= 0 {
					(runtime_functions.async_get_status)(async_block, true);
				}
			}
			release_async_block(async_block);
		}
	}
}

impl PlatformService for GdkPlatformService {
	//==============================================================================
	/// 이름.
	//==============================================================================
	fn get_name(&self) -> &str {
		"gdk"
	}

	//==============================================================================
	/// 시작. (DLL 을 열고 게이밍 런타임, 작업 줄, 엑스박스 서비스 차례로 켠다. 하나라도 안 되면 켠 것을 되돌린다)
	//==============================================================================
	fn initialize(&mut self) -> Result<(), PlatformServiceError> {
		if self.is_runtime_initialized {
			return Ok(());
		}
		self.load_functions()?;
		let Some(runtime_functions) = self.runtime_functions else {
			return Err(PlatformServiceError::new(PlatformServiceErrorKind::NotAvailable, 0, "initialize"));
		};
		let result_code = unsafe { (runtime_functions.runtime_initialize)() };
		if result_code < 0 {
			return Err(create_error(result_code, "XGameRuntimeInitialize"));
		}
		self.is_runtime_initialized = true;
		let result_code = unsafe { (runtime_functions.task_queue_create)(DISPATCH_MODE_THREAD_POOL, DISPATCH_MODE_MANUAL, &mut self.task_queue) };
		if result_code < 0 {
			self.task_queue = null_mut();
			self.shutdown();
			return Err(create_error(result_code, "XTaskQueueCreate"));
		}
		if self.options.is_xbox_service_enabled {
			if let Err(error) = self.initialize_service() {
				self.shutdown();
				return Err(error);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 프레임마다. (끝남 알림을 주 스레드에서 돌리고, 끝난 일을 푼다. 로그아웃한 사용자는 놓는다)
	//==============================================================================
	fn update(&mut self) {
		let Ok(runtime_functions) = self.get_ready_functions("update") else {
			return;
		};
		while unsafe { (runtime_functions.task_queue_dispatch)(self.task_queue, TASK_QUEUE_PORT_COMPLETION, 0) } {}
		let mut operation_index = 0;
		while operation_index < self.pending_operation_list.len() {
			let status_code = unsafe { (runtime_functions.async_get_status)(self.pending_operation_list[operation_index].async_block, false) };
			if status_code == RESULT_PENDING {
				operation_index += 1;
				continue;
			}
			let operation = self.pending_operation_list.remove(operation_index);
			self.finish_operation(&runtime_functions, operation, status_code);
		}
		let is_signed_out = match &self.signed_in_user {
			Some(signed_in_user) => {
				let mut user_state = 0;
				unsafe { (runtime_functions.user_get_state)(signed_in_user.user_handle, &mut user_state) >= 0 && user_state == USER_STATE_SIGNED_OUT }
			}
			None => {
				false
			}
		};
		// 그 사용자의 손잡이를 쓰는 일이 다 끝난 뒤에 놓는다.
		if is_signed_out && self.pending_operation_list.is_empty() {
			self.release_user();
			self.is_user_changed = true;
		}
	}

	//==============================================================================
	/// 끝. (남은 일을 그만두게 하고 끝날 때까지 기다린 뒤, 켠 차례의 거꾸로 놓는다)
	//==============================================================================
	fn shutdown(&mut self) {
		let Some(runtime_functions) = self.runtime_functions else {
			return;
		};
		for operation in std::mem::take(&mut self.pending_operation_list) {
			let status_code = unsafe {
				(runtime_functions.async_cancel)(operation.async_block);
				(runtime_functions.async_get_status)(operation.async_block, true)
			};
			self.finish_operation(&runtime_functions, operation, status_code);
		}
		self.release_user();
		self.cleanup_service(&runtime_functions);
		if !self.task_queue.is_null() {
			unsafe { (runtime_functions.task_queue_close_handle)(self.task_queue) };
			self.task_queue = null_mut();
		}
		if self.is_runtime_initialized {
			self.is_runtime_initialized = false;
			unsafe { (runtime_functions.runtime_uninitialize)() };
		}
	}

	//==============================================================================
	/// 로그인. (이미 로그인했으면 그 사용자로 바로 끝난다)
	//==============================================================================
	fn sign_in(&mut self, sign_in_mode: PlatformSignInMode) -> Promise<Result<PlatformUser, PlatformServiceError>> {
		let (promise, resolver) = Promise::create();
		self.start_sign_in(sign_in_mode, resolver);
		promise
	}

	//==============================================================================
	/// 로그인한 사용자.
	//==============================================================================
	fn get_signed_in_user(&self) -> Option<PlatformUser> {
		self.signed_in_user.as_ref().map(|signed_in_user| signed_in_user.platform_user.clone())
	}

	//==============================================================================
	/// 로그인한 사용자가 게임 밖에서 바뀌었는지 꺼내기. (기기에서 로그아웃해 사용자를 놓았으면 한 번 참)
	//==============================================================================
	fn take_user_changed(&mut self) -> bool {
		std::mem::take(&mut self.is_user_changed)
	}

	//==============================================================================
	/// 도전 과제의 진행도 정하기.
	//==============================================================================
	fn set_achievement_progress(&mut self, achievement_id: &str, progress_percent: u32) -> Promise<Result<(), PlatformServiceError>> {
		self.start_achievement(achievement_id, progress_percent).unwrap_or_else(|error| Promise::resolved(Err(error)))
	}

	//==============================================================================
	/// 로그인한 사용자의 세이브 저장소.
	//==============================================================================
	fn request_save_storage(&mut self) -> Promise<Result<Box<dyn SaveStorage>, PlatformServiceError>> {
		self.start_save_storage().unwrap_or_else(|error| Promise::resolved(Err(error)))
	}
}

impl Drop for GdkPlatformService {
	//==============================================================================
	/// 버려질 때. (끝내지 않았으면 끝낸다)
	//==============================================================================
	fn drop(&mut self) {
		self.shutdown();
	}
}

//==============================================================================
/// 비동기 칸 돌려주기. (GDK 가 다 쓴 뒤에만 부른다)
//==============================================================================
fn release_async_block(async_block: *mut AsyncBlock) {
	drop(unsafe { Box::from_raw(async_block) });
}

//==============================================================================
/// 시작하지 못한 일 풀기.
//==============================================================================
fn reject_operation(kind: PendingOperationKind, result_code: i32) {
	match kind {
		PendingOperationKind::SignIn(resolver) => {
			resolver.reject(create_error(result_code, "sign_in"));
		}
		PendingOperationKind::SaveStorage(resolver) => {
			resolver.reject(create_error(result_code, "request_save_storage"));
		}
		PendingOperationKind::Achievement(resolver) => {
			resolver.reject(create_error(result_code, "set_achievement_progress"));
		}
	}
}

//==============================================================================
/// 세이브 폴더 결과 읽기.
//==============================================================================
fn read_save_directory(runtime_functions: &RuntimeFunctions, async_block: *mut AsyncBlock, status_code: i32) -> Result<PathBuf, PlatformServiceError> {
	let operation = "request_save_storage";
	if status_code < 0 {
		return Err(create_error(status_code, operation));
	}
	let mut path_bytes = [0_u8; SAVE_DIRECTORY_MAXIMUM_BYTES];
	let result_code = unsafe { (runtime_functions.save_directory_result)(async_block, path_bytes.len(), path_bytes.as_mut_ptr() as *mut c_char) };
	if result_code < 0 {
		return Err(create_error(result_code, operation));
	}
	let path_text = CStr::from_bytes_until_nul(&path_bytes).ok().and_then(|path_text| path_text.to_str().ok());
	match path_text {
		Some(path_text) if !path_text.is_empty() => {
			Ok(PathBuf::from(path_text))
		}
		_ => {
			Err(PlatformServiceError::new(PlatformServiceErrorKind::Failed, 0, operation))
		}
	}
}

//==============================================================================
/// 게이머태그 읽기. (못 읽으면 빈 글, 로그인 자체는 된 것이다)
//==============================================================================
fn read_gamertag(runtime_functions: &RuntimeFunctions, user_handle: UserHandle) -> String {
	let mut name_bytes = [0_u8; GAMERTAG_UNIQUE_MODERN_MAXIMUM_BYTES];
	let result_code = unsafe { (runtime_functions.user_get_gamertag)(user_handle, GAMERTAG_COMPONENT_UNIQUE_MODERN, name_bytes.len(), name_bytes.as_mut_ptr() as *mut c_char, null_mut()) };
	if result_code < 0 {
		return String::new();
	}
	CStr::from_bytes_until_nul(&name_bytes).map(|name_text| name_text.to_string_lossy().into_owned()).unwrap_or_default()
}

//==============================================================================
/// 오류 번호를 갈래로 나눈 오류.
//==============================================================================
fn create_error(result_code: i32, operation: &str) -> PlatformServiceError {
	let kind = match result_code {
		RESULT_ABORT => {
			PlatformServiceErrorKind::Cancelled
		}
		RESULT_USER_NO_DEFAULT_USER | RESULT_USER_SIGNED_OUT => {
			PlatformServiceErrorKind::NotSignedIn
		}
		RESULT_RUNTIME_LIBRARY_NOT_FOUND | RESULT_RUNTIME_VERSION_MISMATCH | RESULT_RUNTIME_MISSING_DEPENDENCY => {
			PlatformServiceErrorKind::NotAvailable
		}
		RESULT_RUNTIME_CONFIGURATION_BAD_FORMAT | RESULT_USER_CONFIGURATION_FIRST..=RESULT_USER_CONFIGURATION_LAST => {
			PlatformServiceErrorKind::NotConfigured
		}
		_ => {
			PlatformServiceErrorKind::Failed
		}
	};
	PlatformServiceError::new(kind, result_code, operation)
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::cell::RefCell;
	use std::collections::HashMap;
	use std::ffi::c_void;
	use std::future::Future;
	use std::pin::Pin;
	use std::task::{Context, Poll, Waker};

	//==============================================================================
	/// 가짜 GDK 의 상태. (시험 스레드마다 하나)
	//==============================================================================
	#[derive(Default)]
	struct FakeGdk {
		/// 부른 차례. (끝내는 차례를 본다)
		call_list: Vec<String>,
		/// 비동기 칸마다의 상태 번호.
		status_map: HashMap<usize, i32>,
		/// 시작할 때 돌려줄 번호.
		runtime_initialize_code: i32,
		service_initialize_code: i32,
		/// 새 비동기 일의 처음 상태.
		next_status: i32,
		/// 열린 손잡이의 수. (사용자, 컨텍스트, 작업 줄)
		open_handle_count: i32,
		user_state: u32,
		/// 세이브 폴더로 돌려줄 경로.
		save_directory: String,
	}

	thread_local! {
		static FAKE_GDK: RefCell<FakeGdk> = RefCell::new(FakeGdk::default());
	}

	//==============================================================================
	/// 가짜 상태를 고치거나 읽는다.
	//==============================================================================
	fn with_fake<R>(function: impl FnOnce(&mut FakeGdk) -> R) -> R {
		FAKE_GDK.with(|fake_gdk| function(&mut fake_gdk.borrow_mut()))
	}

	//==============================================================================
	/// 부른 이름 적기.
	//==============================================================================
	fn record(name: &str) {
		with_fake(|fake| fake.call_list.push(name.to_string()));
	}

	//==============================================================================
	/// 가짜 비동기 일 시작. (정해 둔 처음 상태를 건다)
	//==============================================================================
	fn start_async(async_block: *mut AsyncBlock, name: String) -> i32 {
		with_fake(|fake| {
			let next_status = fake.next_status;
			fake.status_map.insert(async_block as usize, next_status);
			fake.call_list.push(name);
		});
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XGameRuntimeInitialize.
	//==============================================================================
	unsafe extern "system" fn runtime_initialize() -> i32 {
		record("runtime_initialize");
		with_fake(|fake| fake.runtime_initialize_code)
	}

	//==============================================================================
	/// 가짜 XGameRuntimeUninitialize.
	//==============================================================================
	unsafe extern "system" fn runtime_uninitialize() {
		record("runtime_uninitialize");
	}

	//==============================================================================
	/// 가짜 XTaskQueueCreate. (일은 스레드 풀, 끝남은 직접인지 본다)
	//==============================================================================
	unsafe extern "system" fn task_queue_create(work_mode: u32, completion_mode: u32, task_queue: *mut TaskQueueHandle) -> i32 {
		assert_eq!((work_mode, completion_mode), (DISPATCH_MODE_THREAD_POOL, DISPATCH_MODE_MANUAL));
		*task_queue = 0x10 as *mut c_void;
		with_fake(|fake| fake.open_handle_count += 1);
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XTaskQueueDispatch. (밀린 알림이 없다)
	//==============================================================================
	unsafe extern "system" fn task_queue_dispatch(_task_queue: TaskQueueHandle, port: u32, _timeout: u32) -> bool {
		assert_eq!(port, TASK_QUEUE_PORT_COMPLETION);
		false
	}

	//==============================================================================
	/// 가짜 XTaskQueueCloseHandle.
	//==============================================================================
	unsafe extern "system" fn task_queue_close_handle(_task_queue: TaskQueueHandle) {
		record("task_queue_close_handle");
		with_fake(|fake| fake.open_handle_count -= 1);
	}

	//==============================================================================
	/// 가짜 XAsyncGetStatus.
	//==============================================================================
	unsafe extern "system" fn async_get_status(async_block: *mut AsyncBlock, _is_waiting: bool) -> i32 {
		with_fake(|fake| fake.status_map[&(async_block as usize)])
	}

	//==============================================================================
	/// 가짜 XAsyncCancel. (끝나지 않은 일만 그만둔 것이 된다)
	//==============================================================================
	unsafe extern "system" fn async_cancel(async_block: *mut AsyncBlock) {
		with_fake(|fake| {
			let status = fake.status_map.get_mut(&(async_block as usize)).unwrap();
			if *status == RESULT_PENDING {
				*status = RESULT_ABORT;
			}
		});
	}

	//==============================================================================
	/// 가짜 XUserAddAsync.
	//==============================================================================
	unsafe extern "system" fn user_add_async(add_options: u32, async_block: *mut AsyncBlock) -> i32 {
		assert_eq!((*async_block).queue, 0x10 as *mut c_void);
		start_async(async_block, format!("user_add {}", add_options))
	}

	//==============================================================================
	/// 가짜 XUserAddResult.
	//==============================================================================
	unsafe extern "system" fn user_add_result(_async_block: *mut AsyncBlock, user_handle: *mut UserHandle) -> i32 {
		*user_handle = 0x20 as *mut c_void;
		with_fake(|fake| fake.open_handle_count += 1);
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XUserCloseHandle.
	//==============================================================================
	unsafe extern "system" fn user_close_handle(_user_handle: UserHandle) {
		record("user_close_handle");
		with_fake(|fake| fake.open_handle_count -= 1);
	}

	//==============================================================================
	/// 가짜 XUserGetId.
	//==============================================================================
	unsafe extern "system" fn user_get_id(_user_handle: UserHandle, user_number: *mut u64) -> i32 {
		*user_number = 2814639011617876;
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XUserGetGamertag. (이름의 갈래와 칸 크기를 본다)
	//==============================================================================
	unsafe extern "system" fn user_get_gamertag(_user_handle: UserHandle, component: u32, size: usize, name: *mut c_char, _used: *mut usize) -> i32 {
		assert_eq!((component, size), (GAMERTAG_COMPONENT_UNIQUE_MODERN, GAMERTAG_UNIQUE_MODERN_MAXIMUM_BYTES));
		let name_text = "바닐라#1234\0";
		std::ptr::copy_nonoverlapping(name_text.as_ptr() as *const c_char, name, name_text.len());
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XUserGetState.
	//==============================================================================
	unsafe extern "system" fn user_get_state(_user_handle: UserHandle, user_state: *mut u32) -> i32 {
		*user_state = with_fake(|fake| fake.user_state);
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XUserGetIsGuest.
	//==============================================================================
	unsafe extern "system" fn user_get_is_guest(_user_handle: UserHandle, is_guest: *mut bool) -> i32 {
		*is_guest = false;
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XGameSaveFilesGetFolderWithUiAsync.
	//==============================================================================
	unsafe extern "system" fn save_directory_async(_user_handle: UserHandle, configuration_id: *const c_char, async_block: *mut AsyncBlock) -> i32 {
		start_async(async_block, format!("save_directory {}", CStr::from_ptr(configuration_id).to_str().unwrap()))
	}

	//==============================================================================
	/// 가짜 XGameSaveFilesGetFolderWithUiResult.
	//==============================================================================
	unsafe extern "system" fn save_directory_result(_async_block: *mut AsyncBlock, size: usize, path: *mut c_char) -> i32 {
		assert_eq!(size, SAVE_DIRECTORY_MAXIMUM_BYTES);
		let path_text = with_fake(|fake| fake.save_directory.clone()) + "\0";
		std::ptr::copy_nonoverlapping(path_text.as_ptr() as *const c_char, path, path_text.len());
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XblInitialize.
	//==============================================================================
	unsafe extern "system" fn service_initialize(arguments: *const ServiceInitializeArguments) -> i32 {
		record(&format!("service_initialize {}", CStr::from_ptr((*arguments).service_configuration_id).to_str().unwrap()));
		with_fake(|fake| fake.service_initialize_code)
	}

	//==============================================================================
	/// 가짜 XblCleanupAsync. (바로 끝난다)
	//==============================================================================
	unsafe extern "system" fn service_cleanup_async(async_block: *mut AsyncBlock) -> i32 {
		with_fake(|fake| fake.next_status = RESULT_OK);
		start_async(async_block, String::from("service_cleanup"))
	}

	//==============================================================================
	/// 가짜 XblContextCreateHandle.
	//==============================================================================
	unsafe extern "system" fn context_create_handle(_user_handle: UserHandle, context_handle: *mut ServiceContextHandle) -> i32 {
		*context_handle = 0x30 as *mut c_void;
		with_fake(|fake| fake.open_handle_count += 1);
		RESULT_OK
	}

	//==============================================================================
	/// 가짜 XblContextCloseHandle.
	//==============================================================================
	unsafe extern "system" fn context_close_handle(_context_handle: ServiceContextHandle) {
		record("context_close_handle");
		with_fake(|fake| fake.open_handle_count -= 1);
	}

	//==============================================================================
	/// 가짜 XblAchievementsUpdateAchievementAsync.
	//==============================================================================
	unsafe extern "system" fn achievement_update_async(_context_handle: ServiceContextHandle, user_number: u64, achievement_id: *const c_char, progress_percent: u32, async_block: *mut AsyncBlock) -> i32 {
		start_async(async_block, format!("achievement {} {} {}", user_number, CStr::from_ptr(achievement_id).to_str().unwrap(), progress_percent))
	}

	//==============================================================================
	/// 가짜 함수 표를 단 서비스. (시작은 하지 않는다)
	//==============================================================================
	fn create_service(next_status: i32) -> GdkPlatformService {
		with_fake(|fake| {
			*fake = FakeGdk {
				next_status,
				..FakeGdk::default()
			};
		});
		let mut service = GdkPlatformService::new(GdkPlatformServiceOptions {
			service_configuration_id: String::from("scid-test"),
			is_xbox_service_enabled: true,
		});
		service.runtime_functions = Some(RuntimeFunctions {
			runtime_initialize,
			runtime_uninitialize,
			task_queue_create,
			task_queue_dispatch,
			task_queue_close_handle,
			async_get_status,
			async_cancel,
			user_add_async,
			user_add_result,
			user_close_handle,
			user_get_id,
			user_get_gamertag,
			user_get_state,
			user_get_is_guest,
			save_directory_async,
			save_directory_result,
		});
		service.service_functions = Some(ServiceFunctions {
			service_initialize,
			service_cleanup_async,
			context_create_handle,
			context_close_handle,
			achievement_update_async,
		});
		service
	}

	//==============================================================================
	/// 한 번 폴링한 값. (안 풀렸으면 None)
	//==============================================================================
	fn poll_once<T>(promise: &mut Promise<T>) -> Option<T> {
		match Pin::new(promise).poll(&mut Context::from_waker(Waker::noop())) {
			Poll::Ready(value) => {
				Some(value)
			}
			Poll::Pending => {
				None
			}
		}
	}

	//==============================================================================
	/// 로그인한 서비스.
	//==============================================================================
	fn create_signed_in_service() -> GdkPlatformService {
		let mut service = create_service(RESULT_OK);
		service.initialize().unwrap();
		let mut sign_in = service.sign_in(PlatformSignInMode::Silent);
		service.update();
		poll_once(&mut sign_in).unwrap().unwrap();
		service
	}

	//==============================================================================
	/// 로그인은 일이 끝난 뒤의 update 에서 풀린다.
	//==============================================================================
	#[test]
	fn sign_in_resolves_when_operation_finishes() {
		let mut service = create_service(RESULT_PENDING);
		service.initialize().unwrap();
		let mut sign_in = service.sign_in(PlatformSignInMode::AllowUi);
		service.update();
		assert_eq!(poll_once(&mut sign_in), None);
		assert_eq!(service.get_signed_in_user(), None);
		with_fake(|fake| fake.status_map.values_mut().for_each(|status| *status = RESULT_OK));
		service.update();
		let user = poll_once(&mut sign_in).unwrap().unwrap();
		assert_eq!(user.id, "2814639011617876");
		assert_eq!(user.display_name, "바닐라#1234");
		assert_eq!(service.get_signed_in_user(), Some(user));
		assert!(with_fake(|fake| fake.call_list.contains(&String::from("user_add 4"))));
	}

	//==============================================================================
	/// 화면 없는 로그인은 기본 사용자가 없으면 NotSignedIn, 사용자가 화면을 닫으면 Cancelled.
	//==============================================================================
	#[test]
	fn sign_in_failure_kinds() {
		for (status_code, kind) in [(RESULT_USER_NO_DEFAULT_USER, PlatformServiceErrorKind::NotSignedIn), (RESULT_ABORT, PlatformServiceErrorKind::Cancelled), (0x8924_5108_u32 as i32, PlatformServiceErrorKind::NotConfigured), (0x8007_0005_u32 as i32, PlatformServiceErrorKind::Failed)] {
			let mut service = create_service(status_code);
			service.initialize().unwrap();
			let mut sign_in = service.sign_in(PlatformSignInMode::Silent);
			service.update();
			let error = poll_once(&mut sign_in).unwrap().unwrap_err();
			assert_eq!((error.kind, error.code), (kind, status_code));
			assert!(with_fake(|fake| fake.call_list.contains(&String::from("user_add 1"))));
		}
	}

	//==============================================================================
	/// 두 번 로그인해도 손잡이는 하나만 든다.
	//==============================================================================
	#[test]
	fn overlapping_sign_in_keeps_one_user() {
		let mut service = create_service(RESULT_OK);
		service.initialize().unwrap();
		let mut first_sign_in = service.sign_in(PlatformSignInMode::Silent);
		let mut second_sign_in = service.sign_in(PlatformSignInMode::Silent);
		service.update();
		assert_eq!(poll_once(&mut first_sign_in).unwrap(), poll_once(&mut second_sign_in).unwrap());
		// 작업 줄, 사용자, 컨텍스트 하나씩.
		assert_eq!(with_fake(|fake| fake.open_handle_count), 3);
	}

	//==============================================================================
	/// 세이브 저장소는 로그인한 뒤에만 받고, SCID 를 넘기며, GDK 가 준 폴더에 쓴다.
	//==============================================================================
	#[test]
	fn save_storage_needs_user_and_writes_into_folder() {
		let mut service = create_service(RESULT_OK);
		service.initialize().unwrap();
		assert_eq!(poll_once(&mut service.request_save_storage()).unwrap().err().unwrap().kind, PlatformServiceErrorKind::NotSignedIn);
		let mut service = create_signed_in_service();
		let directory = std::env::temp_dir().join(format!("vanilla-gdk-사용자-{}", std::process::id()));
		with_fake(|fake| fake.save_directory = directory.to_str().unwrap().to_string());
		let mut save_storage = service.request_save_storage();
		service.update();
		let mut save_storage = poll_once(&mut save_storage).unwrap().ok().unwrap();
		assert!(save_storage.write_text("slot", "text"));
		assert_eq!(std::fs::read_to_string(directory.join("slot")).unwrap(), "text");
		std::fs::remove_dir_all(directory).unwrap();
		assert!(with_fake(|fake| fake.call_list.contains(&String::from("save_directory scid-test"))));
	}

	//==============================================================================
	/// 도전 과제: 진행도는 100 까지, 이미 채운 것은 성공.
	//==============================================================================
	#[test]
	fn achievement_not_modified_is_success() {
		let mut service = create_signed_in_service();
		with_fake(|fake| fake.next_status = RESULT_NOT_MODIFIED);
		let mut progress = service.set_achievement_progress("7", 150);
		service.update();
		assert_eq!(poll_once(&mut progress), Some(Ok(())));
		assert!(with_fake(|fake| fake.call_list.contains(&String::from("achievement 2814639011617876 7 100"))));
	}

	//==============================================================================
	/// 로그아웃하면 사용자를 놓고 바뀌었다고 한 번 알린다. (게임이 부른 로그인은 바뀐 것으로 치지 않는다)
	//==============================================================================
	#[test]
	fn signed_out_user_is_released() {
		let mut service = create_signed_in_service();
		service.update();
		assert!(!service.take_user_changed());
		with_fake(|fake| fake.user_state = USER_STATE_SIGNED_OUT);
		service.update();
		assert_eq!(service.get_signed_in_user(), None);
		assert!(service.take_user_changed());
		service.update();
		assert!(!service.take_user_changed());
		assert_eq!(with_fake(|fake| fake.open_handle_count), 1);
	}

	//==============================================================================
	/// 끝내면 남은 일은 Cancelled 로 풀리고, 켠 차례의 거꾸로 놓으며, 두 번 끝내도 한 번만 놓는다.
	//==============================================================================
	#[test]
	fn shutdown_cancels_and_releases_in_order() {
		let mut service = create_signed_in_service();
		with_fake(|fake| fake.next_status = RESULT_PENDING);
		let mut save_storage = service.request_save_storage();
		with_fake(|fake| fake.call_list.clear());
		service.shutdown();
		drop(service);
		assert_eq!(poll_once(&mut save_storage).unwrap().err().unwrap().kind, PlatformServiceErrorKind::Cancelled);
		assert_eq!(with_fake(|fake| fake.open_handle_count), 0);
		assert_eq!(with_fake(|fake| fake.call_list.clone()), ["context_close_handle", "user_close_handle", "service_cleanup", "task_queue_close_handle", "runtime_uninitialize"]);
	}

	//==============================================================================
	/// 시작이 실패하면 켠 것만 되돌린다.
	//==============================================================================
	#[test]
	fn initialize_failure_rolls_back() {
		let mut service = create_service(RESULT_OK);
		with_fake(|fake| fake.runtime_initialize_code = RESULT_RUNTIME_LIBRARY_NOT_FOUND);
		assert_eq!(service.initialize().unwrap_err().kind, PlatformServiceErrorKind::NotAvailable);
		drop(service);
		assert_eq!(with_fake(|fake| fake.call_list.clone()), ["runtime_initialize"]);

		let mut service = create_service(RESULT_OK);
		with_fake(|fake| fake.service_initialize_code = 0x8007_0057_u32 as i32);
		assert_eq!(service.initialize().unwrap_err().kind, PlatformServiceErrorKind::Failed);
		assert_eq!(poll_once(&mut service.sign_in(PlatformSignInMode::Silent)).unwrap().unwrap_err().kind, PlatformServiceErrorKind::NotInitialized);
		drop(service);
		assert_eq!(with_fake(|fake| fake.open_handle_count), 0);
		assert_eq!(with_fake(|fake| fake.call_list.clone()), ["runtime_initialize", "service_initialize scid-test", "task_queue_close_handle", "runtime_uninitialize"]);
	}

	//==============================================================================
	/// 진짜 GDK 의 DLL 로 시작해 본다. (시험 실행 파일 옆에 DLL 을 둔 윈도우에서만, .github/workflows/gdk.yml)
	/// - 게이밍 서비스가 깔려 있으면 화면 없는 로그인이 끝날 때까지, 없으면 GDK 가 준 오류 번호까지 본다. 어느 쪽이든 함수를 다 찾고 무너지지 않아야 한다.
	//==============================================================================
	#[cfg(target_os = "windows")]
	#[test]
	#[ignore = "GDK 의 DLL 을 시험 실행 파일 옆에 두고 돌린다"]
	fn real_library_initializes_or_reports() {
		let mut service = GdkPlatformService::new(GdkPlatformServiceOptions {
			service_configuration_id: String::from("00000000-0000-0000-0000-000000000000"),
			is_xbox_service_enabled: true,
		});
		let initialize_result = service.initialize();
		println!("GDK initialize: {:?}", initialize_result);
		assert!(service.runtime_functions.is_some());
		assert!(service.service_functions.is_some());
		match initialize_result {
			Ok(()) => {
				let mut sign_in = service.sign_in(PlatformSignInMode::Silent);
				let mut sign_in_result = None;
				for _ in 0..600 {
					service.update();
					sign_in_result = poll_once(&mut sign_in);
					if sign_in_result.is_some() {
						break;
					}
					std::thread::sleep(std::time::Duration::from_millis(50));
				}
				println!("GDK sign_in: {:?}", sign_in_result);
				assert!(sign_in_result.is_some());
			}
			Err(error) => {
				assert_ne!(error.code, 0);
			}
		}
		service.shutdown();
	}
}
