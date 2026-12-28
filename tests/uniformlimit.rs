//==============================================================================
//! 정점 유니폼 칸 한도 시험. (원본 vanilla.js tests/graphics3d/uniformlimitchrome.test.mjs 와 같은 검사)
//! - WebGL2 가 보장하는 최솟값은 MAX_VERTEX_UNIFORM_VECTORS 256, MAX_FRAGMENT_UNIFORM_VECTORS 224 칸이다.
//!   데스크탑은 4096 이라 넘어도 돌지만 안드로이드(갤럭시 Z 폴드3)는 256 에서 링크에 실패한다.
//! - 엔진이 짓는 프로그램마다 기본 블록 유니폼을 vec4 칸으로 센다. (mat4 4 칸, 배열은 원소마다 한 칸 이상, 유니폼 블록은 따로 센다)
//!   조각 셰이더가 쓰는 샘플러 수도 WebGL2 최솟값 MAX_TEXTURE_IMAGE_UNITS 16 안인지 본다. (텍스처 유닛 번호가 아니라 한 프로그램이 쓰는 수)
//!   툰 몸 기능 비트(그리기 낱말과 빛 낱말)를 전부 켠 것과 하나씩 뺀 것, 하나씩만 켠 것, 인스턴스 꼴, 모서리 어둠, 모프 타깃(morph 비트, 세 정점 셰이더와 모프 선의 판), 바깥선, 그림자 깊이, 선의 판, 툰 효과,
//!   바깥선 갈래(굵기 텍스처, 색 텍스처, 바탕색 섞기, 디졸브, 꼭짓점 깊이 밀기)는 하나씩 켠 것과 모두 켠 것을 인스턴스 꼴, 모프 타깃과 짓는다.
//!   디졸브 그림자 깊이와 알파 시험 디졸브 그림자 깊이는 인스턴스 꼴, 모프 타깃과, 디졸브 선의 판은 모프 타깃과 짓는다.
//!   가짜 그림자와 화면 공간 앞머리 그림자는 알파 시험과 디졸브의 조합을 인스턴스 꼴, 모프 타깃과 LOD 교차 페이드와 짓는다. (LitMaterial 의 알파 시험은 원본 시험이 짓는다, 글은 programsourcehashtests 가 같은지 본다)
//!   그림자 맵과 아틀라스, 스키닝 렌더러, 피부 렌더러, 효과를 원본과 같은 차례로 모두 짓는다.
//!   툰 후처리는 곡선마다 색 표를 건 것과 뺀 합성, 글레어, 모서리 어둠 셋, 캡슐 가림 둘(GTAO 와 곱한 키우기, 캡슐만)을 짓는다.
//!   정점 셰이더가 쓰는 샘플러 수도 WebGL2 최솟값 MAX_VERTEX_TEXTURE_IMAGE_UNITS 16 안인지 본다.
//!   몸 조각 셰이더는 머티리얼 텍스처(유니폼 조각의 sampler, 8 개까지)까지 세어, 렌더러의 셈(read_toon_solid_sampler_count)이 링크한 프로그램의 활성 샘플러 수와 같은지 보고(맥 밖에서는 드라이버가 안 쓰는 샘플러를 빼기도 해 셈이 모자라지 않는지 보고)
//!   한도(TOON_MAXIMUM_SOLID_SAMPLERS 16)를 넘는 조합은 짓지 않는다. (렌더러도 짓지 않고 그 그리기를 건너뛴다)
//!   셰이더를 든 재질의 메시 꼴("vanilla/litMesh", "vanilla/unlit", 꼴 없는 그리기인 것과 아닌 "vanilla/legacyLit")은 재질과 장면 키워드를 모두 켠 몸을 그림자 거르기 셋, 모프, 인스턴스 꼴, 모서리 어둠마다 짓고, 스킨 모형 렌더러는 채움 빛, 점광, 점광 그림자를 더한 변형도 짓는다. 스킨 모형과 사람 피부의 캐릭터 그림자 칸과 그림자 꿰뚫음을 같이 켠 변형도 거르기 셋으로 짓는다.
//!   사람 피부의 메시 꼴("vanilla/skinMesh")은 부위마다 읽는 텍스처를 다 준 몸을 그림자 거르기 셋, 모프, 인스턴스 꼴, 모서리 어둠, 프로브마다, 피부는 표면 아래 흐림 패스까지, 스킨 모형 꼴은 부위마다 짓는다. 표면 아래 흐림의 패스(set_subsurface_scattering)도 짓는다.
//!   뼈 행렬 배열은 유니폼 블록(JointBlock)으로 넘겨 기본 블록에 들지 않는다.
//! - 원본처럼 GL 의 glCreateShader, glShaderSource, glAttachShader, glLinkProgram 을 가로채 링크마다 센다.
//!   (원본은 컨텍스트 함수를 바꿔 끼우고, 여기는 같은 GL 컨텍스트에 가로채는 함수를 끼운 glow 컨텍스트로 Graphic 을 하나 더 지어 그 GlContext 를 엔진 객체에 넘긴다)
//!   유니폼 이름이 그 단계 셰이더 소스에 낱말로 나오면 그 단계의 것으로 본다. (원본과 같다)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 돌린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test uniformlimit
//==============================================================================
mod plateglb;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicUsize, Ordering};
use vanilla::{IndirectMode, read_toon_solid_sampler_count_with_enabled_features, TOON_MAXIMUM_MATERIAL_TEXTURES, TOON_MAXIMUM_SOLID_SAMPLERS, create_sphere_geometry, AmbientOcclusionEffect, ToonGlare, ToonPostProcess, ToonToneMapping, BloomEffect, ColorSpace, Engine, EngineConfiguration, GlContext, Graphic, HumanSkinRenderer, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MorphTarget, MultiLevelBloomEffect, ShaderProgram, ShadowAtlas, ShadowMap, SkinnedModel, SkinnedModelRenderer, SubsurfaceScatteringEffect, ToonInstanceLayout, ToonLineDrawOptions, ToonMaterial, ToonMaterialChunks, ToonRenderer, ToonScreenOutline, ToonVfx, ShaderLibrary, ShaderPass, ShaderProgramRequest, ShadowFilter, ToonPointLight, compose_toon_program_sources_with_enabled_features, compose_toon_program_sources_with_depth_features, compose_toon_program_sources_with_outline_features, TOON_VFX_DEFAULT_PARTICLE_CAPACITY};

/// 센 결과 하나. (이름, 링크됨, 정점, 조각 칸, 조각 샘플러 수, 정점 샘플러 수)
struct Count {
	name: String,
	is_linked: bool,
	vertex_rows: f64,
	fragment_rows: f64,
	fragment_samplers: i32,
	vertex_samplers: i32,
	has_joint_block: bool,
	/// 지금 짓는 몸 프로그램에 렌더러가 센 샘플러 수. (-1 이면 몸이 아님, 원본 expectedSolidSamplers)
	expected_solid_samplers: i32,
	/// 툰 후처리 합성 프로그램인지. (조각 소스에 vignetteStrength 가 있음)
	is_toon_composite: bool,
	/// 툰 후처리 글레어 패스인지. (뽑기, 줄, 얹기)
	is_toon_glare: bool,
}

// 가로챈 함수의 진짜 주소. (glCreateShader, glShaderSource, glAttachShader, glLinkProgram)
static REAL_CREATE_SHADER: AtomicUsize = AtomicUsize::new(0);
static REAL_SHADER_SOURCE: AtomicUsize = AtomicUsize::new(0);
static REAL_ATTACH_SHADER: AtomicUsize = AtomicUsize::new(0);
static REAL_LINK_PROGRAM: AtomicUsize = AtomicUsize::new(0);

thread_local! {
	// 셰이더마다 (종류, 소스).
	static SHADER_TABLE: RefCell<HashMap<u32, (u32, String)>> = RefCell::new(HashMap::new());
	// 프로그램마다 붙인 셰이더.
	static ATTACH_TABLE: RefCell<HashMap<u32, Vec<u32>>> = RefCell::new(HashMap::new());
	// 링크마다 센 결과.
	static COUNT_LIST: RefCell<Vec<Count>> = const { RefCell::new(Vec::new()) };
	// 지금 짓는 것의 이름. (실패 글에 넣는다)
	static PROGRAM_LABEL: RefCell<String> = const { RefCell::new(String::new()) };
	// 지금 짓는 몸 프로그램에 렌더러가 센 샘플러 수. (-1 이면 몸이 아님)
	static EXPECTED_SOLID_SAMPLERS: Cell<i32> = const { Cell::new(-1) };
	// 세는 데 쓰는 엔진의 GL 컨텍스트. (가로채지 않은 쪽)
	static COUNT_GL: Cell<*const GlContext> = const { Cell::new(std::ptr::null()) };
}

//==============================================================================
/// 한 유니폼이 쓰는 vec4 칸. (원본 시험의 readRows 와 같다, 샘플러는 0)
//==============================================================================
fn read_rows(uniform_type: u32, size: i32) -> f64 {
	let matrix_rows = match uniform_type {
		glow::FLOAT_MAT2 => Some(2.0),
		glow::FLOAT_MAT3 => Some(3.0),
		glow::FLOAT_MAT4 => Some(4.0),
		_ => None,
	};
	if let Some(matrix_rows) = matrix_rows {
		return matrix_rows * size as f64;
	}
	let scalar_size = match uniform_type {
		glow::FLOAT | glow::INT | glow::UNSIGNED_INT | glow::BOOL => 0.25,
		glow::FLOAT_VEC2 | glow::INT_VEC2 => 0.5,
		glow::FLOAT_VEC3 | glow::FLOAT_VEC4 | glow::INT_VEC3 | glow::INT_VEC4 => 1.0,
		_ => return 0.0,
	};
	if size > 1 { size as f64 } else { scalar_size }
}

//==============================================================================
/// 식별자가 소스에 낱말로 나오는지. (원본의 정규식 \b이름\b 와 같다)
//==============================================================================
fn contains_word(source: &str, word: &str) -> bool {
	let bytes = source.as_bytes();
	let is_identifier = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
	let mut start = 0;
	while let Some(found) = source[start..].find(word) {
		let begin = start + found;
		let end = begin + word.len();
		if (begin == 0 || !is_identifier(bytes[begin - 1])) && (end >= bytes.len() || !is_identifier(bytes[end])) {
			return true;
		}
		start = begin + 1;
	}
	false
}

//==============================================================================
/// 링크한 프로그램의 기본 블록 유니폼을 센다. (원본 linkProgram 가로채기와 같은 셈)
//==============================================================================
fn count_program(gl: &GlContext, program: u32, vertex_source: &str, fragment_source: &str) -> Count {
	let native = glow::NativeProgram(NonZeroU32::new(program).expect("프로그램 번호"));
	let mut vertex_rows = 0.0;
	let mut fragment_rows = 0.0;
	let mut fragment_samplers = 0;
	let mut vertex_samplers = 0;
	unsafe {
		let is_linked = gl.get_program_link_status(native);
		let count = gl.get_active_uniforms(native);
		let indices: Vec<u32> = (0..count).collect();
		let blocks = if count > 0 { gl.get_active_uniforms_parameter(native, &indices, glow::UNIFORM_BLOCK_INDEX) } else { Vec::new() };
		for index in 0..count {
			if blocks[index as usize] != -1 {
				continue;
			}
			let info = gl.get_active_uniform(native, index).unwrap();
			let base_name = info.name.trim_end_matches("[0]");
			let rows = read_rows(info.utype, info.size);
			if contains_word(vertex_source, base_name) {
				vertex_rows += rows;
				if rows == 0.0 {
					vertex_samplers += info.size;
				}
			}
			if contains_word(fragment_source, base_name) {
				fragment_rows += rows;
				if rows == 0.0 {
					fragment_samplers += info.size;
				}
			}
		}
		let has_joint_block = gl.get_uniform_block_index(native, "JointBlock").is_some();
		let name = PROGRAM_LABEL.with(|label| label.borrow().clone());
		Count { name, is_linked, vertex_rows: vertex_rows.ceil(), fragment_rows: fragment_rows.ceil(), fragment_samplers, vertex_samplers, has_joint_block, expected_solid_samplers: EXPECTED_SOLID_SAMPLERS.with(|expected| expected.get()), is_toon_composite: fragment_source.contains("uniform float vignetteStrength;"), is_toon_glare: fragment_source.contains("uniform vec3 thresholdSettings;") || fragment_source.contains("uniform vec4 sampleWeights;") || fragment_source.contains("uniform float glareStrength;") }
	}
}

//==============================================================================
/// glCreateShader 가로채기. (셰이더 종류를 적는다)
//==============================================================================
unsafe extern "system" fn record_create_shader(shader_type: u32) -> u32 {
	unsafe {
		let real: unsafe extern "system" fn(u32) -> u32 = std::mem::transmute(REAL_CREATE_SHADER.load(Ordering::Relaxed));
		let shader = real(shader_type);
		SHADER_TABLE.with(|table| table.borrow_mut().insert(shader, (shader_type, String::new())));
		shader
	}
}

//==============================================================================
/// glShaderSource 가로채기. (소스를 적는다)
//==============================================================================
unsafe extern "system" fn record_shader_source(shader: u32, count: i32, string_list: *const *const c_char, length_list: *const i32) {
	unsafe {
		let mut text = String::new();
		for index in 0..count.max(0) as usize {
			let pointer = *string_list.add(index);
			let bytes = if length_list.is_null() || *length_list.add(index) < 0 { CStr::from_ptr(pointer).to_bytes() } else { std::slice::from_raw_parts(pointer as *const u8, *length_list.add(index) as usize) };
			text.push_str(&String::from_utf8_lossy(bytes));
		}
		SHADER_TABLE.with(|table| table.borrow_mut().entry(shader).or_insert((0, String::new())).1 = text);
		let real: unsafe extern "system" fn(u32, i32, *const *const c_char, *const i32) = std::mem::transmute(REAL_SHADER_SOURCE.load(Ordering::Relaxed));
		real(shader, count, string_list, length_list);
	}
}

//==============================================================================
/// glAttachShader 가로채기. (프로그램에 붙인 셰이더를 적는다)
//==============================================================================
unsafe extern "system" fn record_attach_shader(program: u32, shader: u32) {
	unsafe {
		ATTACH_TABLE.with(|table| table.borrow_mut().entry(program).or_default().push(shader));
		let real: unsafe extern "system" fn(u32, u32) = std::mem::transmute(REAL_ATTACH_SHADER.load(Ordering::Relaxed));
		real(program, shader);
	}
}

//==============================================================================
/// glLinkProgram 가로채기. (링크한 뒤 바로 센다)
//==============================================================================
unsafe extern "system" fn record_link_program(program: u32) {
	unsafe {
		let real: unsafe extern "system" fn(u32) = std::mem::transmute(REAL_LINK_PROGRAM.load(Ordering::Relaxed));
		real(program);
		let shader_list = ATTACH_TABLE.with(|table| table.borrow_mut().remove(&program).unwrap_or_default());
		let mut vertex_source = String::new();
		let mut fragment_source = String::new();
		for shader in shader_list {
			if let Some((shader_type, source)) = SHADER_TABLE.with(|table| table.borrow().get(&shader).cloned()) {
				if shader_type == glow::VERTEX_SHADER {
					vertex_source = source;
				}
				else {
					fragment_source = source;
				}
			}
		}
		let gl = &*COUNT_GL.with(|gl| gl.get());
		let count = count_program(gl, program, &vertex_source, &fragment_source);
		COUNT_LIST.with(|count_list| count_list.borrow_mut().push(count));
	}
}

//==============================================================================
/// 진짜 GL 함수 주소. (엔진이 지어 현재로 둔 컨텍스트의 것, 맥은 dlsym)
//==============================================================================
#[cfg(target_os = "macos")]
fn find_real_function(symbol_name: &CStr) -> *const c_void {
	extern "C" {
		fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
	}
	// RTLD_DEFAULT 는 맥에서 -2.
	unsafe { dlsym(-2isize as *mut c_void, symbol_name.as_ptr()) as *const c_void }
}

//==============================================================================
/// 진짜 GL 함수 주소. (리눅스는 현재 컨텍스트가 EGL 이면 eglGetProcAddress, 아니면 glXGetProcAddressARB, 둘 다 glutin 이 이미 불러 둔 것)
//==============================================================================
#[cfg(all(unix, not(target_os = "macos")))]
fn find_real_function(symbol_name: &CStr) -> *const c_void {
	extern "C" {
		fn dlopen(file: *const c_char, mode: i32) -> *mut c_void;
		fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
	}
	// RTLD_NOW 2 | RTLD_NOLOAD 4. (이미 불러 둔 것만 연다)
	const OPEN_MODE: i32 = 2 | 4;
	unsafe {
		let egl_library = dlopen(b"libEGL.so.1\0".as_ptr() as *const c_char, OPEN_MODE);
		if !egl_library.is_null() {
			let get_current_context = dlsym(egl_library, b"eglGetCurrentContext\0".as_ptr() as *const c_char);
			let get_proc_address = dlsym(egl_library, b"eglGetProcAddress\0".as_ptr() as *const c_char);
			if !get_current_context.is_null() && !get_proc_address.is_null() {
				let get_current_context: unsafe extern "C" fn() -> *mut c_void = std::mem::transmute(get_current_context);
				if !get_current_context().is_null() {
					let get_proc_address: unsafe extern "C" fn(*const c_char) -> *const c_void = std::mem::transmute(get_proc_address);
					return get_proc_address(symbol_name.as_ptr());
				}
			}
		}
		for library_name in [b"libGL.so.1\0".as_slice(), b"libGL.so\0".as_slice()] {
			let glx_library = dlopen(library_name.as_ptr() as *const c_char, OPEN_MODE);
			if glx_library.is_null() {
				continue;
			}
			let get_proc_address = dlsym(glx_library, b"glXGetProcAddressARB\0".as_ptr() as *const c_char);
			if !get_proc_address.is_null() {
				let get_proc_address: unsafe extern "C" fn(*const c_char) -> *const c_void = std::mem::transmute(get_proc_address);
				return get_proc_address(symbol_name.as_ptr());
			}
		}
		dlsym(std::ptr::null_mut(), symbol_name.as_ptr()) as *const c_void
	}
}

//==============================================================================
/// 진짜 GL 함수 주소. (윈도우는 wglGetProcAddress, 1.1 함수는 opengl32.dll 에서)
//==============================================================================
#[cfg(target_os = "windows")]
fn find_real_function(symbol_name: &CStr) -> *const c_void {
	#[link(name = "kernel32")]
	extern "system" {
		fn LoadLibraryA(file_name: *const c_char) -> *mut c_void;
		fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *const c_void;
	}
	unsafe {
		let module = LoadLibraryA(b"opengl32.dll\0".as_ptr() as *const c_char);
		let get_proc_address = GetProcAddress(module, b"wglGetProcAddress\0".as_ptr() as *const c_char);
		if !get_proc_address.is_null() {
			let get_proc_address: unsafe extern "system" fn(*const c_char) -> *const c_void = std::mem::transmute(get_proc_address);
			let address = get_proc_address(symbol_name.as_ptr());
			// wglGetProcAddress 는 못 찾으면 0, 1, 2, 3, -1 을 준다.
			if !matches!(address as isize, -1 | 0 | 1 | 2 | 3) {
				return address;
			}
		}
		GetProcAddress(module, symbol_name.as_ptr())
	}
}

//==============================================================================
/// 가로채는 glow 컨텍스트의 함수 찾기. (넷은 가로채는 함수, 나머지는 진짜)
//==============================================================================
fn load_recording_function(symbol_name: &CStr) -> *const c_void {
	let real = find_real_function(symbol_name);
	let (slot, record): (&AtomicUsize, *const c_void) = match symbol_name.to_bytes() {
		b"glCreateShader" => (&REAL_CREATE_SHADER, record_create_shader as *const c_void),
		b"glShaderSource" => (&REAL_SHADER_SOURCE, record_shader_source as *const c_void),
		b"glAttachShader" => (&REAL_ATTACH_SHADER, record_attach_shader as *const c_void),
		b"glLinkProgram" => (&REAL_LINK_PROGRAM, record_link_program as *const c_void),
		_ => {
			return real;
		}
	};
	assert!(!real.is_null(), "시험 실패: GL 함수 {:?} 를 찾지 못함", symbol_name);
	slot.store(real as usize, Ordering::Relaxed);
	record
}

//==============================================================================
/// 이름을 붙이고 짓기.
//==============================================================================
fn with_label<T>(label: &str, build: impl FnOnce() -> T) -> T {
	PROGRAM_LABEL.with(|program_label| *program_label.borrow_mut() = label.to_string());
	build()
}

//==============================================================================
/// 검사 하나. (원본 check 와 같다, 센 수를 올리고 틀리면 실패)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: String) {
	*check_count += 1;
	assert!(condition, "시험 실패: {}", message);
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	// 원본의 '크롬을 찾음' 검사 자리.
	check(&mut check_count, graphic.is_some(), String::from("GL 컨텍스트를 짓지 못함 (화면 서버)"));
	let graphic = graphic.unwrap();
	let count_gl = graphic.get_gl();
	COUNT_GL.with(|gl| gl.set(count_gl as *const GlContext));
	// 같은 GL 컨텍스트(현재)에 가로채는 함수를 끼운 glow 컨텍스트로 Graphic 을 하나 더 짓고 그 GlContext 를 쓴다. (Graphic 의 2D 프로그램은 세지 않는다)
	let recording_context = unsafe { glow::Context::from_loader_function_cstr(load_recording_function) };
	let recording_graphic = Graphic::new(recording_context, false, ColorSpace::Gamma).expect("가로채는 Graphic");
	COUNT_LIST.with(|count_list| count_list.borrow_mut().clear());
	let gl: &GlContext = recording_graphic.get_gl();

	// 툰 몸 기능 비트: 전부 켠 것(두 낱말 모두), 하나씩 뺀 것, 전부 뺀 것. 재질과 인스턴스 꼴, 모서리 어둠, 모프 타깃(morph 비트, 켜면 세 정점 셰이더에 TOON_MORPH_GLSL)의 조합.
	// 몸 기능 갈래 이름. (그리기 낱말 다음 빛 낱말, 엔진의 TOON_DRAW_FEATURE_LIST 와 TOON_LIGHT_FEATURE_LIST 차례, 원본과 같다)
	let draw_feature_name_list = ["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "shadow", "normalMap", "boxProjection", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture", "alphaTest", "shadeGrade", "maximumBrightness", "vertexShade", "sunOverride", "rampRowControl", "matcapTransform", "matcapNormalTexture", "hatching", "parallax", "emissionAnimation", "dissolve", "characterShadow", "shadowExtinction", "surfaceCoverage"];
	let light_feature_name_list = ["rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit", "pointSpot", "pointDecay", "pointRange", "pointLights", "specular", "softShadow", "shadowCompare", "rampRows", "specularRamp", "rimShade", "backlight", "environmentDiffuse", "lightProbeDiffuse", "rimLift"];
	let feature_name_list: Vec<&str> = draw_feature_name_list.iter().chain(light_feature_name_list.iter()).copied().collect();
	let mut feature_set_list: Vec<Vec<&str>> = vec![Vec::new(), feature_name_list.to_vec()];
	for name in feature_name_list.iter() {
		feature_set_list.push(vec![*name]);
	}
	let layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1)]).unwrap();
	let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("probe"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.8; }"), ..ToonMaterialChunks::default() });
	// 머티리얼 텍스처를 한도(TOON_MAXIMUM_MATERIAL_TEXTURES)까지 쓰는 머티리얼. (표면 조각이 모두 읽는다, 원본과 같은 글)
	let texture_name_list: Vec<String> = (0..TOON_MAXIMUM_MATERIAL_TEXTURES).map(|index| format!("layerTexture{}", index)).collect();
	let textured_material = ToonMaterial::new(ToonMaterialChunks {
		name: String::from("texturedProbe"),
		uniform_chunk: texture_name_list.iter().map(|name| format!("uniform sampler2D {};\n", name)).collect::<String>(),
		surface_chunk: format!("void applySurface(inout ToonSurface surface) {{ vec3 sum = vec3(0.0); {} surface.baseColor *= sum * 0.125; }}", texture_name_list.iter().map(|name| format!("sum += texture({}, surface.uv).rgb;", name)).collect::<Vec<String>>().join(" ")),
		..ToonMaterialChunks::default()
	});
	// 지은 몸, 한도를 넘어 짓지 않은 몸, 머티리얼 텍스처 없이 넘은 조합. (원본 samplerCheck)
	let mut sampler_built_count = 0;
	let mut sampler_skipped_count = 0;
	let mut sampler_mismatch_list: Vec<String> = Vec::new();
	// 더하는 갈래(켤 때만 몸 글에 들어가는 것)는 지울 갈래에 없으면 켠다. (다른 갈래와 같은 뜻: 목록에 없는 갈래는 켠 것, rampRows 와 rampRowControl, 두 매트캡 갈래, 캐릭터 그림자 칸과 그림자 꿰뚫음은 기대는 갈래가 지워지면 엔진이 넣지 않는다, 원본 addedFeatureNameList)
	let added_feature_name_list = ["shadeGrade", "maximumBrightness", "vertexShade", "sunOverride", "rampRowControl", "matcapTransform", "matcapNormalTexture", "hatching", "parallax", "emissionAnimation", "dissolve", "characterShadow", "shadowExtinction", "surfaceCoverage", "rampRows", "specularRamp", "rimShade", "backlight", "environmentDiffuse", "lightProbeDiffuse", "ambientOcclusionColor", "rimLift"];
	let mut build_sources = |source_material: Option<&ToonMaterial>, source_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, disabled_features: &[&str], is_morphed: bool| {
		let enabled_features: Vec<&str> = added_feature_name_list.iter().copied().filter(|name| !disabled_features.contains(name)).collect();
		let sources = compose_toon_program_sources_with_enabled_features(source_material, source_layout, is_ambient_occlusion, ColorSpace::Gamma, disabled_features, is_morphed, false, &enabled_features);
		let attributes: Vec<(&str, u32)> = sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect();
		let label = |kind: &str| format!("툰 {} 재질 {} 꼴 {} 어둠 {} 모프 {} 끈 기능 {:?}", kind, source_material.map(|material| material.get_name()).unwrap_or("없음"), source_layout.is_some(), is_ambient_occlusion, is_morphed, disabled_features);
		// 렌더러의 셈이 한도를 넘는 조합은 렌더러가 짓지 않으니 시험도 짓지 않는다. (머티리얼이 없거나 텍스처가 없으면 모든 조합이 한도 안이어야 한다)
		let solid_samplers = read_toon_solid_sampler_count_with_enabled_features(source_material, is_ambient_occlusion, disabled_features, &enabled_features);
		if solid_samplers > TOON_MAXIMUM_SOLID_SAMPLERS {
			sampler_skipped_count += 1;
			if source_material.map(|material| material.get_id()) != Some(textured_material.get_id()) {
				sampler_mismatch_list.push(format!("over limit without material textures: {}", disabled_features.join(",")));
			}
		}
		else {
			EXPECTED_SOLID_SAMPLERS.with(|expected| expected.set(solid_samplers as i32));
			with_label(&label("solid"), || ShaderProgram::create_with_attribute_locations(gl, &sources.solid_vertex_shader, &sources.solid_fragment_shader, &attributes).expect("툰 프로그램 링크"));
			EXPECTED_SOLID_SAMPLERS.with(|expected| expected.set(-1));
			sampler_built_count += 1;
		}
		if disabled_features.is_empty() {
			with_label(&label("outline"), || ShaderProgram::create_with_attribute_locations(gl, &sources.outline_vertex_shader, &sources.outline_fragment_shader, &attributes).expect("툰 프로그램 링크"));
			with_label(&label("depth"), || ShaderProgram::create_with_attribute_locations(gl, &sources.depth_vertex_shader, &sources.depth_fragment_shader, &attributes).expect("툰 프로그램 링크"));
		}
	};
	for use_material in [false, true] {
		for use_layout in [false, true] {
			for is_ambient_occlusion in [false, true] {
				for disabled_features in &feature_set_list {
					for is_morphed in [false, true] {
						build_sources(if use_material { Some(&material) } else { None }, if use_layout { Some(&layout) } else { None }, is_ambient_occlusion, disabled_features, is_morphed);
					}
				}
			}
		}
	}
	// 샘플러 셈: 하나씩만 켠 것까지, 머티리얼 텍스처 8 개를 쓰는 머티리얼과 없는 것. (인스턴스 꼴과 모프는 조각 샘플러를 바꾸지 않아 뺀다)
	let mut sampler_feature_set_list = feature_set_list.clone();
	for name in feature_name_list.iter() {
		sampler_feature_set_list.push(feature_name_list.iter().filter(|other_name| *other_name != name).copied().collect());
	}
	for source_material in [None, Some(&textured_material)] {
		for is_ambient_occlusion in [false, true] {
			for disabled_features in &sampler_feature_set_list {
				build_sources(source_material, None, is_ambient_occlusion, disabled_features, false);
			}
		}
	}
	// 텍스처 좌표의 움직임: 마스크가 샘플러 하나라 다른 더하는 갈래를 모두 켠 몸(열여섯)에는 들지 않는다. 기본 갈래를 모두 켠 몸에 혼자 켠 것을 모서리 어둠, 인스턴스 꼴, 모프 타깃과 짓는다.
	for (source_layout, is_every) in [(None, false), (Some(&layout), true)] {
		let sources = compose_toon_program_sources_with_enabled_features(Some(&material), source_layout, is_every, ColorSpace::Gamma, &[], is_every, false, &["uvMotion"]);
		let attributes: Vec<(&str, u32)> = sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect();
		EXPECTED_SOLID_SAMPLERS.with(|expected| expected.set(read_toon_solid_sampler_count_with_enabled_features(Some(&material), is_every, &[], &["uvMotion"]) as i32));
		with_label(&format!("툰 움직임 몸 {}", is_every), || ShaderProgram::create_with_attribute_locations(gl, &sources.solid_vertex_shader, &sources.solid_fragment_shader, &attributes).expect("툰 움직임 몸 링크"));
		EXPECTED_SOLID_SAMPLERS.with(|expected| expected.set(-1));
		sampler_built_count += 1;
		let depth_sources = compose_toon_program_sources_with_depth_features(None, source_layout, false, ColorSpace::Gamma, &[], is_every, false, &[], &[], &["dissolve", "uvMotion"]);
		with_label(&format!("툰 움직임 그림자 깊이 {}", is_every), || ShaderProgram::create_with_attribute_locations(gl, &depth_sources.depth_alpha_test_vertex_shader, &depth_sources.depth_alpha_test_fragment_shader, &attributes).expect("툰 움직임 그림자 깊이 링크"));
		for outline_features in [&["outlineWidthTexture", "uvMotion"][..], &["outlineColorTexture", "uvMotion"], &["outlineBaseColor", "uvMotion"], &["outlineWidthTexture", "outlineColorTexture", "outlineBaseColor", "dissolve", "outlineVertexDepth", "uvMotion"]] {
			let outline_sources = compose_toon_program_sources_with_outline_features(None, source_layout, false, ColorSpace::Gamma, &[], is_every, false, &[], outline_features);
			with_label(&format!("툰 움직임 바깥선 {:?} {}", outline_features, is_every), || ShaderProgram::create_with_attribute_locations(gl, &outline_sources.outline_vertex_shader, &outline_sources.outline_fragment_shader, &attributes).expect("툰 움직임 바깥선 링크"));
		}
	}
	// 바깥선 갈래: 하나씩 켠 것과, 모두 켠 것의 인스턴스 꼴과 모프 타깃 조합. (굵기 텍스처는 바깥선 정점 셰이더의 샘플러, 색 텍스처와 바탕색은 조각 셰이더의 샘플러)
	let outline_feature_name_list = ["outlineWidthTexture", "outlineColorTexture", "outlineBaseColor", "dissolve", "outlineVertexDepth"];
	let build_outline_sources = |source_layout: Option<&ToonInstanceLayout>, is_morphed: bool, outline_features: &[&str]| {
		let sources = compose_toon_program_sources_with_outline_features(None, source_layout, false, ColorSpace::Gamma, &[], is_morphed, false, &[], outline_features);
		let attributes: Vec<(&str, u32)> = sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect();
		with_label(&format!("툰 바깥선 갈래 {:?} 꼴 {} 모프 {}", outline_features, source_layout.is_some(), is_morphed), || ShaderProgram::create_with_attribute_locations(gl, &sources.outline_vertex_shader, &sources.outline_fragment_shader, &attributes).expect("툰 바깥선 프로그램 링크"));
	};
	for name in outline_feature_name_list.iter() {
		build_outline_sources(None, false, &[name]);
	}
	for source_layout in [None, Some(&layout)] {
		for is_morphed in [false, true] {
			build_outline_sources(source_layout, is_morphed, &outline_feature_name_list);
		}
	}
	// 디졸브 그림자 깊이: 알파 시험이 아닌 것과 알파 시험의 인스턴스 꼴과 모프 타깃 조합. (컨트롤 텍스처가 조각 셰이더의 샘플러)
	for source_layout in [None, Some(&layout)] {
		for is_morphed in [false, true] {
			let sources = compose_toon_program_sources_with_depth_features(None, source_layout, false, ColorSpace::Gamma, &[], is_morphed, false, &[], &[], &["dissolve"]);
			let attributes: Vec<(&str, u32)> = sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect();
			with_label(&format!("툰 디졸브 그림자 깊이 꼴 {} 모프 {}", source_layout.is_some(), is_morphed), || {
				ShaderProgram::create_with_attribute_locations(gl, &sources.depth_vertex_shader, &sources.depth_fragment_shader, &attributes).expect("툰 디졸브 그림자 깊이 프로그램 링크");
				ShaderProgram::create_with_attribute_locations(gl, &sources.depth_alpha_test_vertex_shader, &sources.depth_alpha_test_fragment_shader, &attributes).expect("툰 알파 시험 디졸브 그림자 깊이 프로그램 링크")
			});
		}
	}
	// 가짜 그림자와 화면 공간 앞머리 그림자: 알파 시험과 디졸브의 조합에 인스턴스 꼴과 모프 타깃. (알파 시험은 바탕 텍스처, 디졸브는 컨트롤 텍스처, 앞머리 그림자는 머리카락 깊이 판이 조각 셰이더의 샘플러)
	for source_layout in [None, Some(&layout)] {
		for is_morphed in [false, true] {
			for (is_alpha_tested, is_dissolved) in [(false, false), (true, false), (false, true), (true, true)] {
				let attributes: Vec<(&str, u32)> = vanilla::TOON_ATTRIBUTE_LOCATIONS.iter().copied().chain(source_layout.iter().flat_map(|source_layout| source_layout.get_attributes()).filter_map(|attribute| attribute.location.map(|location| (attribute.name.as_str(), location)))).collect();
				for (name, (vertex_source, fragment_source)) in [
					("가짜", ToonRenderer::read_fake_shadow_program_sources(Some(&material), source_layout, ColorSpace::Gamma, is_morphed, is_morphed, is_alpha_tested, is_dissolved)),
					("앞머리", ToonRenderer::read_hair_shadow_program_sources(Some(&material), source_layout, ColorSpace::Gamma, is_morphed, is_morphed, is_alpha_tested, is_dissolved)),
				] {
					with_label(&format!("툰 {} 그림자 꼴 {} 모프 {} 알파 시험 {} 디졸브 {}", name, source_layout.is_some(), is_morphed, is_alpha_tested, is_dissolved), || ShaderProgram::create_with_attribute_locations(gl, &vertex_source, &fragment_source, &attributes).expect("툰 가짜 그림자나 앞머리 그림자 프로그램 링크"));
				}
			}
		}
	}
	// 디졸브 선의 판: 기본과 모프 타깃.
	for is_morphed in [false, true] {
		let (vertex_source, fragment_source) = ToonScreenOutline::read_dissolve_program_sources(is_morphed);
		with_label(&format!("디졸브 선의 판 모프 {}", is_morphed), || ShaderProgram::create_with_attribute_locations(gl, &vertex_source, &fragment_source, &vanilla::TOON_ATTRIBUTE_LOCATIONS).expect("디졸브 선의 판 프로그램 링크"));
	}
	// 양면과 알파 시험 선의 판: 모프 타깃과 디졸브의 조합까지.
	for variant_index in 4..16u32 {
		let (vertex_source, fragment_source) = ToonScreenOutline::read_surface_program_sources(variant_index & 4 != 0, variant_index & 8 != 0, variant_index & 1 != 0, variant_index & 2 != 0);
		with_label(&format!("양면과 알파 시험 선의 판 {}", variant_index), || ShaderProgram::create_with_attribute_locations(gl, &vertex_source, &fragment_source, &vanilla::TOON_ATTRIBUTE_LOCATIONS).expect("양면과 알파 시험 선의 판 프로그램 링크"));
	}
	// 재질 판도 적는 선의 판: 텍스처를 읽는 것과 읽지 않는 것, 다른 갈래를 모두 켠 것까지.
	for (is_textured, is_all) in [(false, false), (true, false), (false, true), (true, true)] {
		let (vertex_source, fragment_source) = ToonScreenOutline::read_material_program_sources(is_textured, is_all, is_all, is_all, is_all);
		with_label(&format!("재질 판도 적는 선의 판 텍스처 {} 모두 {}", is_textured, is_all), || ShaderProgram::create_with_attribute_locations(gl, &vertex_source, &fragment_source, &vanilla::TOON_ATTRIBUTE_LOCATIONS).expect("재질 판도 적는 선의 판 프로그램 링크"));
	}
	// 렌더러의 기본 프로그램 칸. (몸, 바깥선, 깊이)
	let toon_renderer = with_label("툰 렌더러", || ToonRenderer::new(gl).expect("툰 렌더러"));
	let toon_count = COUNT_LIST.with(|count_list| count_list.borrow().len());
	// 모프 선의 판. (처음 모프 그리기 때 짓는 프로그램, 화면 바깥선의 draw_mesh 에 모프 가중치를 주어 짓게 한다)
	let mut morph_builder = MeshBuilder::new();
	let morph_sphere = create_sphere_geometry(0.5, 8, 6, std::f64::consts::PI);
	morph_builder.add_triangles(&morph_sphere.positions, &morph_sphere.normals, &morph_sphere.indices, &Matrix4::create_identity(), [1.0, 1.0, 1.0], 0.0, false, None, None);
	morph_builder.add_morph_targets(0, &[MorphTarget { name: String::from("probe"), position_deltas: vec![(0.1f32) as f64; morph_sphere.positions.len()], normal_deltas: None }], &Matrix4::create_identity(), Some(&[1.0])).expect("모프 타깃");
	let morph_mesh = toon_renderer.create_mesh(gl, &morph_builder.read_arrays()).expect("모프 모형");
	let mut morph_screen_outline = with_label("모프 선의 판", || ToonScreenOutline::new(gl).expect("모프 선의 판"));
	if morph_screen_outline.begin_line_ids(gl, &Matrix4::create_identity(), &Matrix4::create_identity()) {
		with_label("모프 선의 판", || morph_screen_outline.draw_mesh(gl, &morph_mesh, &Matrix4::create_identity(), 1, ToonLineDrawOptions::default()));
		morph_screen_outline.end_line_ids(gl);
	}
	// 원본 objectList 와 같은 차례.
	let _screen_outline = with_label("선의 판", || ToonScreenOutline::new(gl).expect("선의 판"));
	let _toon_vfx = with_label("툰 효과", || ToonVfx::new(gl, TOON_VFX_DEFAULT_PARTICLE_CAPACITY).expect("툰 효과"));
	let _shadow_map = with_label("그림자 맵", || ShadowMap::new(gl, 256).expect("그림자 맵"));
	let _shadow_atlas = with_label("그림자 아틀라스", || ShadowAtlas::new(gl, 256, 128).expect("그림자 아틀라스"));
	let _skinned_renderer = with_label("스키닝 렌더러", || SkinnedModelRenderer::new(gl, None, None).expect("스키닝 렌더러"));
	let _human_renderer = with_label("피부 렌더러", || HumanSkinRenderer::new(gl).expect("피부 렌더러"));
	let _ambient_occlusion = with_label("모서리 어둠 효과", || AmbientOcclusionEffect::new(gl).expect("모서리 어둠 효과"));
	let _subsurface_scattering = with_label("피부 밑 산란 효과", || SubsurfaceScatteringEffect::new(gl).expect("피부 밑 산란 효과"));
	let _bloom = with_label("블룸 효과", || BloomEffect::new(gl).expect("블룸 효과"));
	let _multi_level_bloom = with_label("여러 단 블룸 효과", || MultiLevelBloomEffect::new(gl, 5, true).expect("여러 단 블룸 효과"));
	// 셰이더를 든 재질의 메시 꼴과 빛을 더한 스킨 모형.
	let mesh_program_start = COUNT_LIST.with(|count_list| count_list.borrow().len());
	let mesh_instance_layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1)]).expect("인스턴스 꼴");
	let mut mesh_program_list = Vec::new();
	for (shader_name, excluded_keyword) in [("vanilla/litMesh", ""), ("vanilla/unlit", ""), ("vanilla/legacyLit", "plainDraw"), ("vanilla/legacyLit", "")] {
		let shader = ShaderLibrary::find(shader_name).expect("메시 꼴 셰이더");
		for disabled_keyword in ["", "softShadow", "shadowCompare"] {
			let scene_keyword_list: Vec<&str> = shader.get_scene_keyword_list().iter().map(|keyword| keyword.as_str()).filter(|keyword| *keyword != disabled_keyword && *keyword != excluded_keyword).collect();
			let scene_keyword_mask = Some(shader.read_scene_keyword_mask(&scene_keyword_list).expect("장면 키워드"));
			let base_request = ShaderProgramRequest { pass: Some(ShaderPass::Forward), scene_keyword_mask, ..ShaderProgramRequest::default() };
			let material_keyword_mask = Some(shader.read_material_keyword_mask(&shader.get_material_keyword_list().iter().map(|keyword| keyword.as_str()).collect::<Vec<&str>>()).expect("재질 키워드")); // 낱말에 적어야 켜지는 것까지 모두. (꼭짓점 색, 알파 무시, 선형으로 옮길 텍스처, 디졸브)
			for (request_name, request) in [
				("기본", base_request),
				("모프", ShaderProgramRequest { is_morphed: true, ..base_request }),
				("인스턴스 꼴", ShaderProgramRequest { instance_layout: Some(&mesh_instance_layout), ..base_request }),
				("모서리 어둠", ShaderProgramRequest { is_morphed: true, is_lod_faded: true, is_ambient_occlusion: true, ..base_request }),
				("라이트 프로브", ShaderProgramRequest { indirect_mode: IndirectMode::LightProbe, ..base_request }),
				("재질 낱말 모두", ShaderProgramRequest { material_keyword_mask, is_morphed: true, is_lod_faded: true, is_ambient_occlusion: true, color_space: Some(ColorSpace::Linear), ..base_request }),
			] {
				let sources = shader.read_program_sources(&request).expect("메시 꼴 소스");
				mesh_program_list.push(with_label(&format!("{} {} 끔 '{}'", shader_name, request_name, disabled_keyword), || ShaderProgram::create_with_attribute_locations(gl, &sources.vertex_shader, &sources.fragment_shader, &sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect::<Vec<(&str, u32)>>()).expect("메시 꼴 프로그램 링크")));
			}
		}
	}
	let (mesh_program_count, worst_mesh_samplers) = COUNT_LIST.with(|count_list| (count_list.borrow().len() - mesh_program_start, count_list.borrow()[mesh_program_start..].iter().map(|count| count.fragment_samplers).max().unwrap_or(0)));
	let mut lit_skinned_renderer = with_label("빛을 더한 스키닝 렌더러", || SkinnedModelRenderer::new_with_shader(gl, ShaderLibrary::find("vanilla/lit").expect("vanilla/lit")).expect("스키닝 렌더러"));
	let lit_shadow_atlas = ShadowAtlas::new(gl, 256, 64).expect("그림자 아틀라스");
	lit_skinned_renderer.get_light_environment_mut().set_fill_light([0.4, -0.2, 0.7], [0.1, 0.12, 0.18]);
	lit_skinned_renderer.get_light_environment_mut().set_point_lights(&[ToonPointLight { position: [0.0, 1.0, 0.0], range: 4.0, casts_shadow: true, ..ToonPointLight::default() }]);
	lit_skinned_renderer.get_light_environment_mut().set_shadow_atlas(Some(&lit_shadow_atlas), 1.0);
	let lit_skinned_start = COUNT_LIST.with(|count_list| count_list.borrow().len());
	with_label("빛을 더한 스키닝 렌더러 변형", || lit_skinned_renderer.prewarm(&[ShadowFilter::Hard, ShadowFilter::Pcss16]).wait(gl, &mut lit_skinned_renderer));
	let lit_skinned_program_count = COUNT_LIST.with(|count_list| count_list.borrow().len()) - lit_skinned_start;
	// 캐릭터 칸이 있는 해 그림자 판과 그림자 꿰뚫음을 같이 받는 변형. (꿰뚫음을 켠 재질의 판 하나를 거르기 셋으로 그린다, 스킨 모형은 채움 빛과 점광과 점광 그림자까지, 사람 피부는 그대로)
	let mut region_shadow_map = with_label("캐릭터 칸이 있는 그림자 맵", || ShadowMap::new(gl, 64).expect("그림자 맵"));
	region_shadow_map.set_character_shadow_enabled(gl, true);
	region_shadow_map.set_character_resolution(gl, 64);
	let mut region_skin_renderer = with_label("캐릭터 칸을 받는 피부 렌더러", || HumanSkinRenderer::new(gl).expect("피부 렌더러"));
	let mut region_model = SkinnedModel::load_from_bytes(gl, &plateglb::build_plate_glb(&[[-1.0, -1.0, 1.0, 1.0, 0.0]]), &lit_skinned_renderer).expect("네모 모형");
	region_model.set_material(0, std::rc::Rc::new(LitMaterial::new_with_options(LitMaterialOptions { shadow_extinction: 1.0, ..LitMaterialOptions::default() }))).expect("재질 걸기");
	region_model.update(0.0);
	let identity_elements = Matrix4::create_identity().elements;
	let region_skinned_start = COUNT_LIST.with(|count_list| count_list.borrow().len());
	with_label("캐릭터 칸과 그림자 꿰뚫음을 받는 스키닝 렌더러 변형", || {
		for shadow_filter in [ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16] {
			lit_skinned_renderer.set_shadow(Some(&region_shadow_map), 0.6);
			lit_skinned_renderer.set_shadow_filter(shadow_filter);
			lit_skinned_renderer.draw(gl, &mut region_model, &identity_elements, &identity_elements, 0.0, 0.0, 1.0);
			region_skin_renderer.set_shadow(Some(&region_shadow_map), 0.6);
			region_skin_renderer.set_shadow_filter(shadow_filter);
			region_skin_renderer.draw(gl, &mut region_model, &identity_elements, &identity_elements, 0.0, 0.0, 1.0);
		}
	});
	let region_skinned_program_count = COUNT_LIST.with(|count_list| count_list.borrow().len()) - region_skinned_start;
	// 사람 피부의 메시 꼴과 스킨 모형 꼴. (부위마다, 메시 꼴의 장면 키워드는 렌더러가 한도 안으로 덜어 내는 만큼만)
	let skin_program_start = COUNT_LIST.with(|count_list| count_list.borrow().len());
	let skin_mesh_shader = ShaderLibrary::find("vanilla/skinMesh").expect("메시 꼴 피부 셰이더");
	let skin_part_list: [&[&str]; 8] = [
		&["baseTexture", "metallicRoughnessTexture", "normalMap", "occlusionTexture", "specularTexture", "skinDetail", "skinMicro", "skinWrinkle", "skinLayerNormal", "skinLayerColor"],
		&["baseTexture", "normalMap", "opacityTexture", "alphaTest", "dissolve", "vertexColor", "encodedColorTexture"],
		&["skinEye", "baseTexture", "normalMap", "skinLayerNormal", "skinLayerColor"],
		&["skinHair", "baseTexture", "alphaTest", "skinLayerNormal"],
		&["skinHair", "skinFringe", "baseTexture", "skinLayerNormal"],
		&["skinFacialHair", "baseTexture", "alphaTest", "skinLayerNormal"],
		&["skinOcclusion", "baseTexture"],
		&["skinFluid", "baseTexture"],
	];
	for (part_index, material_name_list) in skin_part_list.into_iter().enumerate() {
		for filter_name_list in [&["softShadow", "shadowCompare"][..], &["shadowCompare"], &["softShadow"]] {
			let mut scene_name_list = vec!["shadow", "pointLights", "localShadow", "fillLight", "fog", "characterShadow", "shadowExtinction", "environmentReflection", "reflectionProbe", "reflectionProbeBlending", "reflectionProbeBoxProjection", "ambientOcclusionColor"];
			scene_name_list.extend(filter_name_list);
			let base_request = ShaderProgramRequest { pass: Some(ShaderPass::Forward), material_keyword_mask: Some(skin_mesh_shader.read_material_keyword_mask(material_name_list).expect("재질 키워드")), scene_keyword_mask: Some(skin_mesh_shader.read_scene_keyword_mask(&scene_name_list).expect("장면 키워드")), ..ShaderProgramRequest::default() };
			for (request_name, request) in [
				("환경과 모서리 어둠", ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, is_ambient_occlusion: true, ..base_request }),
				("라이트 프로브와 모프", ShaderProgramRequest { indirect_mode: IndirectMode::LightProbe, is_morphed: true, is_lod_faded: true, ..base_request }),
				("인스턴스 꼴", ShaderProgramRequest { instance_layout: Some(&mesh_instance_layout), color_space: Some(ColorSpace::Linear), ..base_request }),
				("표면 아래 흐림", ShaderProgramRequest { pass: Some(ShaderPass::Subsurface), indirect_mode: IndirectMode::LightProbe, is_ambient_occlusion: true, is_morphed: true, ..base_request }),
				("알파 시험 그림자", ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, is_morphed: true, ..base_request }),
			] {
				let sources = skin_mesh_shader.read_program_sources(&request).expect("피부 소스");
				mesh_program_list.push(with_label(&format!("vanilla/skinMesh {} {} {:?}", part_index, request_name, filter_name_list), || ShaderProgram::create_with_attribute_locations(gl, &sources.vertex_shader, &sources.fragment_shader, &sources.attribute_locations.iter().map(|(name, location)| (name.as_str(), *location)).collect::<Vec<(&str, u32)>>()).expect("피부 프로그램 링크")));
			}
		}
	}
	with_label("부위마다의 피부 렌더러", || {
		let mut part_skin_renderer = HumanSkinRenderer::new(gl).expect("피부 렌더러");
		for shading_mode in [vanilla::SKIN_SHADING_EYE, vanilla::SKIN_SHADING_HAIR, vanilla::SKIN_SHADING_FACIALHAIR, vanilla::SKIN_SHADING_OCCLUSION, vanilla::SKIN_SHADING_FLUID] {
			part_skin_renderer.set_material_shading(&std::rc::Rc::new(LitMaterial::new_with_options(LitMaterialOptions::default())), shading_mode);
		}
		part_skin_renderer.prewarm(&[ShadowFilter::Hard, ShadowFilter::Pcss16]).wait(gl, &mut part_skin_renderer);
	});
	let (skin_program_count, worst_skin_samplers) = COUNT_LIST.with(|count_list| (count_list.borrow().len() - skin_program_start, count_list.borrow()[skin_program_start..].iter().map(|count| count.fragment_samplers).max().unwrap_or(0)));
	// 툰 후처리 합성 갈래. (곡선마다 색 표를 건 것과 뺀 것, 합성은 처음 쓸 때 지어 한 프레임씩 그린다)
	let mut post_process = with_label("툰 후처리", || ToonPostProcess::new(gl, 16, 16).expect("툰 후처리"));
	let color_lookup = vanilla::ToonColorLookup { size: 2, data: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0], domain_minimum: [0.0; 3], domain_maximum: [1.0; 3], title: None };
	let color_lookup_texture = post_process.create_color_lookup_texture(gl, &color_lookup).expect("색 표 텍스처");
	for tone_mapping in [ToonToneMapping::Aces, ToonToneMapping::Neutral, ToonToneMapping::Hable, ToonToneMapping::Reinhard, ToonToneMapping::Linear] {
		for texture in [None, Some(color_lookup_texture)] {
			post_process.set_tone_mapping(tone_mapping, None);
			post_process.set_color_lookup(texture, 1.0, None).expect("색 표 걸기");
			with_label(&format!("툰 후처리 합성 {:?} 색 표 {}", tone_mapping, texture.is_some()), || {
				post_process.begin(gl, [0.0, 0.0, 0.0]);
				post_process.end(gl, None, [0, 0, 16, 16]);
			});
		}
	}
	// 글레어 패스. (켠 프레임에 처음 짓는다)
	post_process.set_tone_mapping(ToonToneMapping::Aces, None);
	post_process.set_color_lookup(None, 1.0, None).expect("색 표 떼기");
	post_process.set_glare(ToonGlare { is_enabled: true, streak_count: 8, pass_count: 4, ..ToonGlare::default() });
	with_label("툰 후처리 글레어", || {
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		post_process.end(gl, None, [0, 0, 16, 16]);
	});
	// 모서리 어둠 셋과 캡슐 가림 둘. (GTAO 와 캡슐을 곱한 키우기, 캡슐만, 미리 짓기로 짓는다)
	post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
	post_process.set_capsule_occlusion(Some(&vanilla::ToonCapsuleOcclusion { capsules: vec![vanilla::ToonCapsule { start: [0.0, 0.0, 0.0], end: [0.0, 1.0, 0.0], radius: 0.3 }], ..vanilla::ToonCapsuleOcclusion::default() }));
	for method in [vanilla::AmbientOcclusionMethod::Standard, vanilla::AmbientOcclusionMethod::Light] {
		post_process.set_ambient_occlusion_method(method);
		with_label("툰 후처리 모서리 어둠과 캡슐 가림", || {
			let mut prewarm = post_process.prewarm(gl, vanilla::ToonPostProcessPrewarmOptions::default());
			prewarm.wait(gl, &mut post_process);
		});
	}
	post_process.set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
	with_label("툰 후처리 캡슐 가림만", || {
		let mut prewarm = post_process.prewarm(gl, vanilla::ToonPostProcessPrewarmOptions::default());
		prewarm.wait(gl, &mut post_process);
	});
	// 깊이 림. (판의 노멀과 깊이, 선 번호마다의 세기 표)
	post_process.set_depth_rim(&vanilla::DepthRimSettings { is_enabled: true, ..vanilla::DepthRimSettings::default() });
	with_label("툰 후처리 깊이 림", || {
		let mut prewarm = post_process.prewarm(gl, vanilla::ToonPostProcessPrewarmOptions::default());
		prewarm.wait(gl, &mut post_process);
	});
	// 화면 공간 반사. (줄인 판의 광선 걷기와 되찾기, 온 해상도의 광선 걷기, 섞기, 판의 노멀과 깊이, 반사 표, 씬과 흐린 씬, 품질 단계와 상관없이)
	post_process.set_quality_following(vanilla::QualityItem::ScreenSpaceReflection, false);
	for resolution_scale in [0.5, 1.0] {
		post_process.set_screen_reflection(&vanilla::ScreenReflectionSettings { is_enabled: true, resolution_scale, ..vanilla::ScreenReflectionSettings::default() });
		with_label("툰 후처리 화면 공간 반사", || {
			let mut prewarm = post_process.prewarm(gl, vanilla::ToonPostProcessPrewarmOptions { is_screen_reflection_textured: true, ..vanilla::ToonPostProcessPrewarmOptions::default() });
			prewarm.wait(gl, &mut post_process);
		});
	}
	// 표면 아래 흐림. (흐리기와 더하기)
	post_process.set_subsurface_scattering(&vanilla::SubsurfaceScatteringSettings { is_enabled: true, ..vanilla::SubsurfaceScatteringSettings::default() });
	with_label("툰 후처리 표면 아래 흐림", || {
		let mut prewarm = post_process.prewarm(gl, vanilla::ToonPostProcessPrewarmOptions::default());
		prewarm.wait(gl, &mut post_process);
	});
	let error = unsafe { count_gl.get_error() };

	let count_list = COUNT_LIST.with(|count_list| std::mem::take(&mut *count_list.borrow_mut()));
	check(&mut check_count, error == glow::NO_ERROR, format!("GL 오류 없음 ({})", error));
	check(&mut check_count, count_list.len() > 150, format!("센 프로그램 수 ({})", count_list.len()));
	check(&mut check_count, toon_count > 100, format!("툰 몸 기능 변형을 센 수 ({})", toon_count));
	let mut joint_program_count = 0;
	let mut worst_vertex = 0.0f64;
	let mut worst_fragment = 0.0f64;
	let mut worst_samplers = 0;
	for count in &count_list {
		check(&mut check_count, count.is_linked, format!("{} 링크됨", count.name));
		worst_vertex = worst_vertex.max(count.vertex_rows);
		worst_fragment = worst_fragment.max(count.fragment_rows);
		joint_program_count += if count.has_joint_block { 1 } else { 0 };
		check(&mut check_count, count.vertex_rows <= 256.0, format!("{} 정점 유니폼 {} 칸이 WebGL2 최솟값 256 칸 안", count.name, count.vertex_rows));
		check(&mut check_count, count.fragment_rows <= 224.0, format!("{} 조각 유니폼 {} 칸이 WebGL2 최솟값 224 칸 안", count.name, count.fragment_rows));
		worst_samplers = worst_samplers.max(count.fragment_samplers);
		check(&mut check_count, count.fragment_samplers <= 16, format!("{} 조각 셰이더가 쓰는 샘플러 {} 개가 WebGL2 최솟값 MAX_TEXTURE_IMAGE_UNITS 16 안", count.name, count.fragment_samplers));
	}
	let mut solid_sampler_check_count = 0;
	let mut worst_solid_samplers = 0;
	for count in &count_list {
		if count.expected_solid_samplers >= 0 {
			solid_sampler_check_count += 1;
			worst_solid_samplers = worst_solid_samplers.max(count.fragment_samplers);
			// 드라이버는 읽은 값이 결과에 닿지 않는 샘플러를 활성 목록에서 뺄 수 있다. (메사는 하이라이트, 림, 매트캡을 다 끈 마스크 텍스처를 뺀다, 맥 드라이버와 크롬은 빼지 않는다)
			// 렌더러의 셈이 활성 샘플러보다 적으면 한도를 넘긴 프로그램을 짓게 되니 어느 드라이버에서나 안 되고, 더 많이 세지 않는지는 빼지 않는 맥에서 본다.
			let is_same_count = if cfg!(target_os = "macos") { count.fragment_samplers == count.expected_solid_samplers } else { count.fragment_samplers <= count.expected_solid_samplers };
			check(&mut check_count, is_same_count, format!("{} 몸 조각 샘플러 셈(read_toon_solid_sampler_count {})이 링크한 프로그램의 활성 샘플러 {} 개와 맞음", count.name, count.expected_solid_samplers, count.fragment_samplers));
		}
	}
	check(&mut check_count, sampler_mismatch_list.is_empty(), format!("머티리얼 텍스처가 없으면 모든 조합이 한도 안 ({})", sampler_mismatch_list.join("; ")));
	check(&mut check_count, sampler_skipped_count > 0 && solid_sampler_check_count == sampler_built_count, format!("머티리얼 텍스처 8 개를 쓰면 한도를 넘는 조합이 있고 짓지 않음 (지음 {}, 넘어 안 지음 {})", sampler_built_count, sampler_skipped_count));
	check(&mut check_count, joint_program_count >= 40, format!("뼈 행렬 블록(JointBlock)을 쓰는 프로그램 수 ({})", joint_program_count));
	check(&mut check_count, mesh_program_count == 72, format!("셰이더를 든 재질의 메시 꼴 프로그램 72 개 ({})", mesh_program_count));
	check(&mut check_count, worst_mesh_samplers == 16, format!("모두 켠 메시 꼴 Lit 의 조각 샘플러 16 개 (텍스처 8, 디졸브 마스크, 해 그림자, 점광 그림자, 모서리 어둠, 환경 반사, 반사 프로브, 라이트맵 둘, {})", worst_mesh_samplers));
	check(&mut check_count, skin_program_count == 147, format!("사람 피부의 메시 꼴 120 개와 스킨 모형 꼴 27 개 (생성 때 넷, 그림자 거르기 셋 x 부위와 옅은 가장자리 여덟에서 생성 때 지은 기본 하나를 뺀 스물셋, {})", skin_program_count));
	check(&mut check_count, (15..=16).contains(&worst_skin_samplers), format!("텍스처를 다 준 피부의 조각 샘플러가 한도 안 ({})", worst_skin_samplers));
	check(&mut check_count, lit_skinned_program_count == 3, format!("빛을 더한 스킨 모형 변형 3 개 (그림자 거르기 셋, {})", lit_skinned_program_count));
	check(&mut check_count, region_skinned_program_count == 6, format!("캐릭터 칸과 그림자 꿰뚫음을 받는 스킨 모형과 사람 피부 변형 6 개 ({})", region_skinned_program_count));
	let mut worst_vertex_samplers = 0;
	let mut morph_program_count = 0;
	for count in &count_list {
		worst_vertex_samplers = worst_vertex_samplers.max(count.vertex_samplers);
		morph_program_count += if count.vertex_samplers > 0 { 1 } else { 0 };
		check(&mut check_count, count.vertex_samplers <= 16, format!("{} 정점 셰이더가 쓰는 샘플러 {} 개가 WebGL2 최솟값 MAX_VERTEX_TEXTURE_IMAGE_UNITS 16 안", count.name, count.vertex_samplers));
	}
	check(&mut check_count, morph_program_count >= 160, format!("모프 타깃 텍스처를 읽는 프로그램 수 ({})", morph_program_count));
	if std::env::var("VANILLA_UNIFORM_LIMIT_DETAIL").is_ok_and(|value| value == "1") {
		for count in &count_list {
			println!("{} 정점 {} 조각 {} 샘플러 {} 정점 샘플러 {}", count.name, count.vertex_rows, count.fragment_rows, count.fragment_samplers, count.vertex_samplers);
		}
	}
	let composite_count_list: Vec<&Count> = count_list.iter().filter(|count| count.is_toon_composite).collect();
	let worst_composite_samplers = composite_count_list.iter().map(|count| count.fragment_samplers).max().unwrap_or(0);
	check(&mut check_count, composite_count_list.len() == 10, format!("툰 후처리 합성 갈래 10 개 (곡선 5 x 색 표 둘, {})", composite_count_list.len()));
	check(&mut check_count, worst_composite_samplers == 4, format!("색 표를 건 합성의 조각 샘플러 4 개 (씬, 블룸, 깊이, 색 표, {})", worst_composite_samplers));
	let glare_count_list: Vec<&Count> = count_list.iter().filter(|count| count.is_toon_glare).collect();
	check(&mut check_count, glare_count_list.len() == 3, format!("툰 후처리 글레어 패스 3 개 (뽑기, 줄, 얹기, {})", glare_count_list.len()));
	check(&mut check_count, glare_count_list.iter().all(|count| count.fragment_samplers == 1), String::from("글레어 패스마다 조각 샘플러 1 개"));
	println!("유니폼 칸 한도 시험 통과 (프로그램 {} 개, 정점 최대 {} 칸, 조각 최대 {} 칸, 조각 샘플러 최대 {} 개, 몸 샘플러 셈 {} 개 맞음(최대 {} 개, 한도 넘어 안 지음 {} 개), 정점 샘플러 최대 {} 개, 모프 프로그램 {} 개, 합성 갈래 {} 개, 글레어 패스 {} 개, {} 개 확인)", count_list.len(), worst_vertex, worst_fragment, worst_samplers, solid_sampler_check_count, worst_solid_samplers, sampler_skipped_count, worst_vertex_samplers, morph_program_count, composite_count_list.len(), glare_count_list.len(), check_count);
}
