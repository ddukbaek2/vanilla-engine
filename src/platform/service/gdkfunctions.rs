//==============================================================================
//! Microsoft GDK 의 함수 표. (gdk.rs 가 쓴다)
//! - 마이크로소프트가 공개 문서(learn.microsoft.com/gaming/gdk/docs/reference)에 적은 C 함수와 꼴을 러스트로 직접 적은 것이다. GDK 의 헤더와 라이브러리는 이 저장소에 없다.
//! - 빌드할 때 GDK 를 잇지 않는다. 실행할 때 게임 실행 파일 옆의 DLL 을 열어 이름으로 함수를 찾는다. DLL 이 없으면 그 기기에서는 서비스를 못 쓸 뿐 게임은 돈다.
//!   - 게이밍 런타임: xgameruntime.thunks.dll (초기화, 작업 줄, 사용자, 세이브 폴더)
//!   - 엑스박스 서비스: Microsoft.Xbox.Services.C.Thunks.dll (도전 과제, 앞 판 GDK 의 이름은 Microsoft.Xbox.Services.GDK.C.Thunks.dll)
//! - DLL 은 게임을 만드는 쪽이 자기 GDK 에서 게임 폴더로 옮긴다.
//==============================================================================
use std::ffi::{c_char, c_void};

/// 성공. (S_OK, 시험의 가짜 함수가 쓴다. 엔진은 0 이상이면 성공으로 본다)
#[cfg(test)]
pub const RESULT_OK: i32 = 0;
/// 아직 끝나지 않음. (E_PENDING)
pub const RESULT_PENDING: i32 = 0x8000_000A_u32 as i32;
/// 그만둠. (E_ABORT, 사용자가 로그인 화면을 닫은 것도 이 값이다)
pub const RESULT_ABORT: i32 = 0x8000_4004_u32 as i32;
/// 게이밍 런타임의 DLL 이 없음. (E_GAMERUNTIME_DLL_NOT_FOUND)
pub const RESULT_RUNTIME_LIBRARY_NOT_FOUND: i32 = 0x8924_0101_u32 as i32;
/// 게이밍 런타임이 오래됨. (E_GAMERUNTIME_VERSION_MISMATCH)
pub const RESULT_RUNTIME_VERSION_MISMATCH: i32 = 0x8924_0102_u32 as i32;
/// 게이밍 런타임이 기대는 것이 없음. (E_GAMERUNTIME_MISSING_DEPENDENCY)
pub const RESULT_RUNTIME_MISSING_DEPENDENCY: i32 = 0x8924_0107_u32 as i32;
/// MicrosoftGame.config 가 틀림. (E_GAMERUNTIME_GAMECONFIG_BAD_FORMAT)
pub const RESULT_RUNTIME_CONFIGURATION_BAD_FORMAT: i32 = 0x8924_010B_u32 as i32;
/// 기본 사용자가 없음. (E_GAMEUSER_NO_DEFAULT_USER)
pub const RESULT_USER_NO_DEFAULT_USER: i32 = 0x8924_5106_u32 as i32;
/// 사용자가 로그아웃함. (E_GAMEUSER_SIGNED_OUT)
pub const RESULT_USER_SIGNED_OUT: i32 = 0x8924_5101_u32 as i32;
/// 게임 등록 정보가 없거나 틀린 것의 첫 값과 끝 값. (E_GAMEUSER_NO_TITLE_ID ~ E_GAMEUSER_NO_MSAAPPID)
pub const RESULT_USER_CONFIGURATION_FIRST: i32 = 0x8924_5108_u32 as i32;
pub const RESULT_USER_CONFIGURATION_LAST: i32 = 0x8924_5115_u32 as i32;
/// 바뀐 것이 없음. (HTTP_E_STATUS_NOT_MODIFIED, 도전 과제가 이미 그만큼 차 있다)
pub const RESULT_NOT_MODIFIED: i32 = 0x8019_0130_u32 as i32;

/// 작업 줄의 손잡이. (XTaskQueueHandle)
pub type TaskQueueHandle = *mut c_void;
/// 사용자의 손잡이. (XUserHandle)
pub type UserHandle = *mut c_void;
/// 엑스박스 서비스 컨텍스트의 손잡이. (XblContextHandle)
pub type ServiceContextHandle = *mut c_void;

/// 작업 줄의 처리 방식: 부르는 쪽이 직접. (XTaskQueueDispatchMode::Manual)
pub const DISPATCH_MODE_MANUAL: u32 = 0;
/// 작업 줄의 처리 방식: 운영체제 스레드 풀. (XTaskQueueDispatchMode::ThreadPool)
pub const DISPATCH_MODE_THREAD_POOL: u32 = 1;
/// 작업 줄의 갈래: 끝남 알림. (XTaskQueuePort::Completion)
pub const TASK_QUEUE_PORT_COMPLETION: u32 = 1;
/// 사용자 더하기: 화면 없이 기본 사용자. (XUserAddOptions::AddDefaultUserSilently)
pub const USER_ADD_DEFAULT_SILENTLY: u32 = 0x01;
/// 사용자 더하기: 기본 사용자, 없으면 화면. (XUserAddOptions::AddDefaultUserAllowingUI)
pub const USER_ADD_DEFAULT_ALLOWING_UI: u32 = 0x04;
/// 사용자의 상태: 로그아웃함. (XUserState::SignedOut)
pub const USER_STATE_SIGNED_OUT: u32 = 2;
/// 이름의 갈래: 뒤 번호까지 붙인 새 게이머태그. (XUserGamertagComponent::UniqueModern)
pub const GAMERTAG_COMPONENT_UNIQUE_MODERN: u32 = 3;
/// 그 이름의 가장 긴 바이트 수. (XUserGamertagComponentUniqueModernMaxBytes)
pub const GAMERTAG_UNIQUE_MODERN_MAXIMUM_BYTES: usize = 101;
/// 세이브 폴더 경로를 받는 칸의 바이트 수. (경로는 MAX_PATH 260 글자 안이고 UTF-8 은 글자마다 셋까지)
pub const SAVE_DIRECTORY_MAXIMUM_BYTES: usize = 1024;

//==============================================================================
/// 비동기 일 하나. (XAsyncBlock, 끝날 때까지 자리를 옮기거나 지우면 안 된다)
//==============================================================================
#[repr(C)]
pub struct AsyncBlock {
	/// 일을 돌릴 작업 줄.
	pub queue: TaskQueueHandle,
	/// 콜백에 넘길 값. (엔진은 쓰지 않는다)
	pub context: *mut c_void,
	/// 끝나면 불릴 콜백. (엔진은 프레임마다 물어봐서 비워 둔다)
	pub callback: Option<unsafe extern "system" fn(*mut AsyncBlock)>,
	/// GDK 가 쓰는 칸.
	pub internal: [*mut c_void; 4],
}

//==============================================================================
/// 엑스박스 서비스의 시작 인자. (XblInitArgs)
//==============================================================================
#[repr(C)]
pub struct ServiceInitializeArguments {
	/// 서비스가 스스로 도는 일의 작업 줄.
	pub queue: TaskQueueHandle,
	/// 서비스 구성 번호(SCID).
	pub service_configuration_id: *const c_char,
}

//==============================================================================
/// 함수 표를 짓는 매크로. (필드 이름, GDK 함수 이름, 꼴을 한 줄에 적는다)
//==============================================================================
macro_rules! define_function_table {
	($(#[$table_attribute:meta])* $table_name:ident { $($(#[$field_attribute:meta])* $field_name:ident = $symbol_name:literal : fn($($argument_type:ty),*) $(-> $return_type:ty)?;)* }) => {
		$(#[$table_attribute])*
		#[derive(Clone, Copy)]
		pub struct $table_name {
			$($(#[$field_attribute])* pub $field_name: unsafe extern "system" fn($($argument_type),*) $(-> $return_type)?,)*
		}

		impl $table_name {
			//==============================================================================
			/// 이름으로 함수를 찾아 표를 채운다. (하나라도 없으면 그 이름을 돌려준다)
			///
			/// # 안전
			/// `find_symbol` 이 돌려주는 주소는 그 이름의 GDK 함수여야 한다.
			//==============================================================================
			#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
			unsafe fn load(find_symbol: &dyn Fn(&std::ffi::CStr) -> Option<*const c_void>) -> Result<$table_name, &'static str> {
				Ok($table_name {
					$($field_name: {
						let symbol_name = concat!($symbol_name, "\0");
						let symbol_text = std::ffi::CStr::from_bytes_with_nul(symbol_name.as_bytes()).map_err(|_| $symbol_name)?;
						match find_symbol(symbol_text) {
							Some(address) => {
								std::mem::transmute::<*const c_void, unsafe extern "system" fn($($argument_type),*) $(-> $return_type)?>(address)
							}
							None => {
								return Err($symbol_name);
							}
						}
					},)*
				})
			}
		}
	};
}

define_function_table! {
	//==============================================================================
	/// 게이밍 런타임의 함수. (xgameruntime.thunks.dll)
	//==============================================================================
	RuntimeFunctions {
		runtime_initialize = "XGameRuntimeInitialize": fn() -> i32;
		runtime_uninitialize = "XGameRuntimeUninitialize": fn();
		task_queue_create = "XTaskQueueCreate": fn(u32, u32, *mut TaskQueueHandle) -> i32;
		task_queue_dispatch = "XTaskQueueDispatch": fn(TaskQueueHandle, u32, u32) -> bool;
		task_queue_close_handle = "XTaskQueueCloseHandle": fn(TaskQueueHandle);
		async_get_status = "XAsyncGetStatus": fn(*mut AsyncBlock, bool) -> i32;
		async_cancel = "XAsyncCancel": fn(*mut AsyncBlock);
		user_add_async = "XUserAddAsync": fn(u32, *mut AsyncBlock) -> i32;
		user_add_result = "XUserAddResult": fn(*mut AsyncBlock, *mut UserHandle) -> i32;
		user_close_handle = "XUserCloseHandle": fn(UserHandle);
		user_get_id = "XUserGetId": fn(UserHandle, *mut u64) -> i32;
		user_get_gamertag = "XUserGetGamertag": fn(UserHandle, u32, usize, *mut c_char, *mut usize) -> i32;
		user_get_state = "XUserGetState": fn(UserHandle, *mut u32) -> i32;
		user_get_is_guest = "XUserGetIsGuest": fn(UserHandle, *mut bool) -> i32;
		save_directory_async = "XGameSaveFilesGetFolderWithUiAsync": fn(UserHandle, *const c_char, *mut AsyncBlock) -> i32;
		save_directory_result = "XGameSaveFilesGetFolderWithUiResult": fn(*mut AsyncBlock, usize, *mut c_char) -> i32;
	}
}

define_function_table! {
	//==============================================================================
	/// 엑스박스 서비스의 함수. (Microsoft.Xbox.Services.C.Thunks.dll)
	//==============================================================================
	ServiceFunctions {
		service_initialize = "XblInitialize": fn(*const ServiceInitializeArguments) -> i32;
		service_cleanup_async = "XblCleanupAsync": fn(*mut AsyncBlock) -> i32;
		context_create_handle = "XblContextCreateHandle": fn(UserHandle, *mut ServiceContextHandle) -> i32;
		context_close_handle = "XblContextCloseHandle": fn(ServiceContextHandle);
		achievement_update_async = "XblAchievementsUpdateAchievementAsync": fn(ServiceContextHandle, u64, *const c_char, u32, *mut AsyncBlock) -> i32;
	}
}

/// 게이밍 런타임 DLL 의 이름.
#[cfg(target_os = "windows")]
const RUNTIME_LIBRARY_NAMES: [&str; 1] = ["xgameruntime.thunks.dll"];
/// 엑스박스 서비스 DLL 의 이름. (앞의 것부터 연다)
#[cfg(target_os = "windows")]
const SERVICE_LIBRARY_NAMES: [&str; 2] = ["Microsoft.Xbox.Services.C.Thunks.dll", "Microsoft.Xbox.Services.GDK.C.Thunks.dll"];

//==============================================================================
/// DLL 을 열어 함수 표를 채운다. (실행 파일 폴더와 시스템 폴더에서만 찾는다. 한 번 연 것은 프로그램이 끝날 때까지 둔다)
//==============================================================================
#[cfg(target_os = "windows")]
fn open_library(library_names: &[&'static str]) -> Result<windows_sys::Win32::Foundation::HMODULE, String> {
	use windows_sys::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};
	for library_name in library_names {
		let wide_name: Vec<u16> = library_name.encode_utf16().chain(std::iter::once(0)).collect();
		let library_handle = unsafe { LoadLibraryExW(wide_name.as_ptr(), 0, LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
		if library_handle != 0 {
			return Ok(library_handle);
		}
	}
	Err(library_names[0].to_string())
}

//==============================================================================
/// 연 DLL 에서 이름으로 주소를 찾는다.
//==============================================================================
#[cfg(target_os = "windows")]
fn find_library_symbol(library_handle: windows_sys::Win32::Foundation::HMODULE, symbol_name: &std::ffi::CStr) -> Option<*const c_void> {
	let address = unsafe { windows_sys::Win32::System::LibraryLoader::GetProcAddress(library_handle, symbol_name.as_ptr() as *const u8) };
	address.map(|function| function as *const c_void)
}

#[cfg(target_os = "windows")]
impl RuntimeFunctions {
	//==============================================================================
	/// 게이밍 런타임 DLL 을 열어 함수 표를 채운다.
	///
	/// # 돌려줌
	/// 함수 표. 못 열었으면 Err(DLL 이름), 함수가 없으면 Err(함수 이름).
	//==============================================================================
	pub fn load_library() -> Result<RuntimeFunctions, String> {
		let library_handle = open_library(&RUNTIME_LIBRARY_NAMES)?;
		unsafe { RuntimeFunctions::load(&|symbol_name| find_library_symbol(library_handle, symbol_name)) }.map_err(|symbol_name| symbol_name.to_string())
	}
}

#[cfg(target_os = "windows")]
impl ServiceFunctions {
	//==============================================================================
	/// 엑스박스 서비스 DLL 을 열어 함수 표를 채운다.
	///
	/// # 돌려줌
	/// 함수 표. 못 열었으면 Err(DLL 이름), 함수가 없으면 Err(함수 이름).
	//==============================================================================
	pub fn load_library() -> Result<ServiceFunctions, String> {
		let library_handle = open_library(&SERVICE_LIBRARY_NAMES)?;
		unsafe { ServiceFunctions::load(&|symbol_name| find_library_symbol(library_handle, symbol_name)) }.map_err(|symbol_name| symbol_name.to_string())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// GDK 에 넘기는 꼴의 크기와 자리. (64 비트에서 XAsyncBlock 은 포인터 셋과 포인터 넷 크기의 칸, XblInitArgs 는 포인터 둘)
	//==============================================================================
	#[test]
	fn structure_layout_matches_gdk() {
		let pointer_size = std::mem::size_of::<usize>();
		assert_eq!(std::mem::size_of::<AsyncBlock>(), pointer_size * 7);
		assert_eq!(std::mem::offset_of!(AsyncBlock, callback), pointer_size * 2);
		assert_eq!(std::mem::offset_of!(AsyncBlock, internal), pointer_size * 3);
		assert_eq!(std::mem::size_of::<ServiceInitializeArguments>(), pointer_size * 2);
	}

	//==============================================================================
	/// 없는 함수가 있으면 그 이름을 알린다.
	//==============================================================================
	#[test]
	fn missing_symbol_name_is_reported() {
		let result = unsafe {
			ServiceFunctions::load(&|symbol_name| {
				if symbol_name.to_bytes() == b"XblContextCreateHandle" {
					None
				}
				else {
					Some(structure_layout_matches_gdk as *const c_void)
				}
			})
		};
		assert_eq!(result.err(), Some("XblContextCreateHandle"));
	}
}
