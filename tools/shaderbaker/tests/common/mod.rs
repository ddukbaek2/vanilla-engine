//==============================================================================
//! 도구 시험들이 같이 쓰는 것. (엔진 짝의 글, 바깥 프로그램 찾기, 맥의 창 없는 GL)
//! - 엔진 짝의 글은 엔진의 해시 시험이 떠낸다. (저장소에 두지 않는다) `VANILLA_PROGRAM_SOURCE_PATH=<폴더>` 를 주면 이미 떠낸 것을 읽고, 없으면 여기서 그 시험을 불러 떠낸다. 그 시험은 맥에서만 돈다.
//! - 갖추지 못한 것이 있으면 시험을 건너뛰고, 무엇이 없어 건너뛰었는지 적는다. `VANILLA_REQUIRE_SHADER_TOOLS=1` 이면 건너뛰지 않고 실패한다. (판을 내기 전 확인)
//==============================================================================
#![allow(dead_code)]
use shaderbaker::bake::{read_source_folder, remove_same_pairs, SourcePair};
use shaderbaker::toolchain::Toolchain;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 키워드 하나만 켜서 GL 도 짓지 못하는 짝. (주름은 층의 노멀과 색 텍스처를 같이 켤 때만 켜진다. 엔진이 짓지 않는 조합이고, 해시 표에 글만 있다)
pub const UNBUILDABLE_NAME_LIST: [&str; 1] = ["skinmesh_materialon_skinWrinkle"];

//==============================================================================
/// 건너뛴다고 적기. (꼭 돌려야 하는 자리면 실패)
///
/// # 인자
/// - `reason`: 없는 것.
//==============================================================================
pub fn skip(reason: &str) {
	assert!(std::env::var("VANILLA_REQUIRE_SHADER_TOOLS").map_or(true, |value| value != "1"), "건너뛸 수 없다: {}", reason);
	eprintln!("건너뜀: {}", reason);
}

//==============================================================================
/// 스레드 수. (기계의 코어 수)
///
/// # 돌려줌
/// 수.
//==============================================================================
pub fn get_thread_count() -> usize {
	std::thread::available_parallelism().map_or(1, |count| count.get())
}

//==============================================================================
/// 바깥 프로그램 찾기. (없으면 건너뛴다고 적고 None)
///
/// # 돌려줌
/// 프로그램들.
//==============================================================================
pub fn find_toolchain() -> Option<Toolchain> {
	Toolchain::find(None, None).map_err(|error_message| skip(&error_message)).ok()
}

//==============================================================================
/// DXIL 까지 굽는 바깥 프로그램 찾기. (dxc 까지, PATH 에서, 없으면 건너뛴다고 적고 None)
///
/// # 돌려줌
/// 프로그램들.
//==============================================================================
pub fn find_dxil_toolchain() -> Option<Toolchain> {
	let mut toolchain = find_toolchain()?;
	toolchain.find_dxc(None).map_err(|error_message| skip(&error_message)).ok()?;
	Some(toolchain)
}

//==============================================================================
/// metallib 까지 굽는 바깥 프로그램 찾기. (애플의 Metal 컴파일러까지, 없으면 건너뛴다고 적고 None. 맥이 아니면 갖출 수 없는 것이라 꼭 돌리라고 해도 건너뛴다)
///
/// # 돌려줌
/// 프로그램들.
//==============================================================================
pub fn find_metal_toolchain() -> Option<Toolchain> {
	if !cfg!(target_os = "macos") {
		eprintln!("건너뜀: 애플의 Metal 컴파일러는 맥에만 있다.");
		return None;
	}
	let mut toolchain = find_toolchain()?;
	toolchain.find_metal(None).map_err(|error_message| skip(&error_message)).ok()?;
	Some(toolchain)
}

//==============================================================================
/// 엔진 짝 모두의 글. (서로 다른 짝, 떠내지 못하는 기계면 건너뛴다고 적고 None)
///
/// # 돌려줌
/// 짝들. (이름의 차례)
//==============================================================================
pub fn read_engine_pairs() -> Option<Vec<SourcePair>> {
	static PAIR_LIST: OnceLock<Option<Vec<SourcePair>>> = OnceLock::new();
	PAIR_LIST.get_or_init(|| {
		let read_folder = |folder: &Path| Some(remove_same_pairs(read_source_folder(folder).expect("엔진 짝의 글")));
		if let Some(path) = std::env::var_os("VANILLA_PROGRAM_SOURCE_PATH").filter(|path| !path.is_empty()) {
			return read_folder(Path::new(&path));
		}
		if !cfg!(target_os = "macos") {
			skip("엔진 짝의 글은 맥에서만 떠낸다. (VANILLA_PROGRAM_SOURCE_PATH 로 떠낸 폴더를 준다)");
			return None;
		}
		let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("programsources-{}", std::process::id()));
		let manifest_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
		let output = std::process::Command::new(env!("CARGO")).args(["test", "--manifest-path", manifest_path, "--lib", "program_source_hash"]).env("VANILLA_DUMP_PROGRAM_SOURCE", &folder).output().expect("cargo 부르기");
		assert!(output.status.success(), "엔진 짝의 글을 떠내지 못했다.\n{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
		let pair_list = read_folder(&folder);
		std::fs::remove_dir_all(&folder).expect("치우기");
		pair_list
	}).clone()
}

//==============================================================================
/// 맥의 창 없는 GL 컨텍스트. (엔진 시험의 것과 같은 길, CGL 을 바로 부른다)
//==============================================================================
#[cfg(target_os = "macos")]
pub mod opengl {
	use glow::HasContext;
	use std::ffi::{c_char, c_void};

	#[link(name = "OpenGL", kind = "framework")]
	extern "C" {
		fn CGLChoosePixelFormat(attribute_list: *const i32, pixel_format: *mut *mut c_void, pixel_format_count: *mut i32) -> i32;
		fn CGLCreateContext(pixel_format: *mut c_void, shared_context: *mut c_void, context: *mut *mut c_void) -> i32;
		fn CGLSetCurrentContext(context: *mut c_void) -> i32;
	}

	extern "C" {
		fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
	}

	//==============================================================================
	/// 컨텍스트를 짓고 이 스레드의 것으로 걸기.
	///
	/// # 돌려줌
	/// GL 함수들. (4.1 코어)
	//==============================================================================
	pub fn create_context() -> glow::Context {
		// kCGLPFAOpenGLProfile, kCGLOGLPVersion_3_2_Core, kCGLPFAAccelerated.
		let attribute_list: [i32; 4] = [99, 0x3200, 73, 0];
		let (mut pixel_format, mut pixel_format_count, mut context) = (std::ptr::null_mut(), 0, std::ptr::null_mut());
		unsafe {
			assert_eq!(CGLChoosePixelFormat(attribute_list.as_ptr(), &mut pixel_format, &mut pixel_format_count), 0, "픽셀 형식");
			assert_eq!(CGLCreateContext(pixel_format, std::ptr::null_mut(), &mut context), 0, "컨텍스트");
			assert_eq!(CGLSetCurrentContext(context), 0, "컨텍스트 걸기");
			// RTLD_DEFAULT 는 맥에서 -2.
			glow::Context::from_loader_function_cstr(|symbol_name| dlsym(-2isize as *mut c_void, symbol_name.as_ptr()) as *const _)
		}
	}

	//==============================================================================
	/// 엔진의 두 글로 프로그램 짓기. (엔진의 OpenGL 장치처럼 머리만 바꾼다)
	///
	/// # 인자
	/// - `gl`: 컨텍스트.
	/// - `sources`: 정점과 조각의 글.
	///
	/// # 돌려줌
	/// 프로그램. 짓지 못했으면 드라이버의 말.
	//==============================================================================
	pub fn create_program(gl: &glow::Context, sources: &[String; 2]) -> Result<glow::Program, String> {
		unsafe {
			let program = gl.create_program()?;
			for (source, kind) in sources.iter().zip([glow::VERTEX_SHADER, glow::FRAGMENT_SHADER]) {
				let shader = gl.create_shader(kind)?;
				gl.shader_source(shader, &source.replacen("#version 300 es", "#version 330 core", 1));
				gl.compile_shader(shader);
				if !gl.get_shader_compile_status(shader) {
					return Err(gl.get_shader_info_log(shader));
				}
				gl.attach_shader(program, shader);
				gl.delete_shader(shader);
			}
			gl.link_program(program);
			if !gl.get_program_link_status(program) {
				return Err(gl.get_program_info_log(program));
			}
			Ok(program)
		}
	}
}
