//==============================================================================
//! 시험들이 같이 쓰는 것. (창 없는 GL, 셰이더를 굽는 도구, 두 장치에 같은 부름을 넣고 그림 견주기)
//! - 셰이더는 그 자리에서 굽는다. 굽는 도구는 `VANILLA_SHADER_BAKER` 가 가리키는 것이고, 없으면 여기서 cargo 로 짓는다. 도구가 부르는 glslang 과 spirv-cross 가 없으면 그 시험을 건너뛰고 까닭을 적는다. `VANILLA_REQUIRE_SHADER_TOOLS=1` 이면 건너뛰지 않고 실패한다. (tools/shaderbaker 의 시험과 같다)
//! - 색은 채널마다 1 까지 봐준다. (반올림이 갈린다) 그보다 다른 화소는 장면마다 적은 수까지만 받는다.
//==============================================================================
#![allow(dead_code)]
pub mod painter;

use glow::HasContext;
use std::cell::RefCell;
use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;
use vanilla::core::graphicsdevice::gldevice::GlDevice;
use vanilla::core::graphicsdevice::shaderpack::library::ShaderPackLibrary;
use vanilla::core::graphicsdevice::shaderpack::ShaderTarget;
use vanilla::core::graphicsdevice::*;
use vanilla_metal::MetalDevice;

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
/// 창 없는 GL 컨텍스트. (이 스레드의 것으로 건다, 4.1 코어)
//==============================================================================
pub fn create_opengl() -> glow::Context {
	// kCGLPFAOpenGLProfile, kCGLOGLPVersion_3_2_Core, kCGLPFAAccelerated.
	let attribute_list: [i32; 4] = [99, 0x3200, 73, 0];
	let (mut pixel_format, mut pixel_format_count, mut context) = (std::ptr::null_mut(), 0, std::ptr::null_mut());
	unsafe {
		assert_eq!(CGLChoosePixelFormat(attribute_list.as_ptr(), &mut pixel_format, &mut pixel_format_count), 0, "픽셀 형식");
		assert_eq!(CGLCreateContext(pixel_format, std::ptr::null_mut(), &mut context), 0, "컨텍스트");
		assert_eq!(CGLSetCurrentContext(context), 0, "컨텍스트 걸기");
		// RTLD_DEFAULT 는 맥에서 -2.
		let opengl = glow::Context::from_loader_function_cstr(|symbol_name| dlsym(-2isize as *mut c_void, symbol_name.as_ptr()) as *const _);
		// sRGB 판에 쓸 때 굽는 것을 켠다. (웹과 Metal 은 늘 굽고 데스크탑 GL 은 꺼진 채 시작한다)
		opengl.enable(glow::FRAMEBUFFER_SRGB);
		opengl
	}
}

//==============================================================================
/// 셰이더를 구울 수 있는 기계인지. (아니면 건너뛴다고 적는다)
//==============================================================================
pub fn has_shader_tools() -> bool {
	let missing_name = ["glslang", "spirv-cross"].into_iter().find(|name| std::process::Command::new(name).arg("--help").output().is_err());
	if let Some(name) = missing_name {
		assert!(std::env::var("VANILLA_REQUIRE_SHADER_TOOLS").map_or(true, |value| value != "1"), "건너뛸 수 없다: {} 이 없다", name);
		eprintln!("건너뜀: 셰이더를 굽는 {} 이 없다", name);
	}
	missing_name.is_none()
}

//==============================================================================
/// 셰이더를 굽는 도구. (한 번만 찾는다)
//==============================================================================
pub fn find_shader_baker() -> PathBuf {
	static BAKER_PATH: OnceLock<PathBuf> = OnceLock::new();
	BAKER_PATH.get_or_init(|| {
		if let Some(path) = std::env::var_os("VANILLA_SHADER_BAKER").filter(|path| !path.is_empty()) {
			return PathBuf::from(path);
		}
		let manifest_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
		let output = std::process::Command::new(env!("CARGO")).args(["build", "--manifest-path", manifest_path, "-p", "vanilla-engine-shaderbaker", "--message-format", "json"]).output().expect("cargo 부르기");
		assert!(output.status.success(), "셰이더를 굽는 도구를 짓지 못했다.\n{}", String::from_utf8_lossy(&output.stderr));
		let text = String::from_utf8_lossy(&output.stdout).into_owned();
		let path = text.lines().filter_map(|line| line.split("\"executable\":\"").nth(1)).filter_map(|rest| rest.split('"').next()).find(|path| path.ends_with("/shaderbaker"));
		PathBuf::from(path.expect("도구의 경로"))
	}).clone()
}

//==============================================================================
/// Metal 장치. (없는 셰이더는 그 자리에서 굽는다, 구운 것은 시험의 폴더에 남아 다음에 다시 쓴다)
//==============================================================================
pub fn create_metal() -> MetalDevice {
	let cache_folder = std::env::var_os("VANILLA_SHADER_CACHE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shadercache"));
	MetalDevice::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(find_shader_baker()), cache_folder)).expect("Metal 장치")
}

//==============================================================================
/// 도구 없이 짓는 Metal 장치. (꾸러미도 없다)
//==============================================================================
pub fn create_bare_metal() -> MetalDevice {
	MetalDevice::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, std::env::temp_dir())).expect("Metal 장치")
}

/// 견줄 그림 하나.
pub struct Picture {
	pub name: String,
	/// 채널의 값. (0 ~ 255 로 센 것, 실수 판은 값에 255 를 곱한 것)
	pub value_list: Vec<f32>,
	/// 다른 화소를 봐줄 수. (가장자리의 래스터가 갈리는 장면만)
	pub allowed_count: usize,
}

/// 장면의 그림을 모으는 것.
#[derive(Default)]
pub struct Album {
	pub picture_list: RefCell<Vec<Picture>>,
}

impl Album {
	//==============================================================================
	/// 판의 색 판 하나 담기.
	///
	/// # 인자
	/// - `device`: 장치. (패스 밖, 프레임 안에서 부른다)
	/// - `name`: 이름.
	/// - `target`: 판.
	/// - `attachment_index`: 색 판 번호.
	/// - `rect`: 네모. (왼쪽, 아래, 가로, 세로)
	/// - `format`: 읽을 형식. (Rgba8Unorm, Rgba32Float, Rgba16Uint)
	//==============================================================================
	pub fn take(&self, device: &dyn GraphicsDevice, name: impl Into<String>, target: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat) {
		self.take_loose(device, name, target, attachment_index, rect, format, 0);
	}

	//==============================================================================
	/// 다른 화소를 몇 개까지 봐주며 담기.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn take_loose(&self, device: &dyn GraphicsDevice, name: impl Into<String>, target: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, allowed_count: usize) {
		let mut bytes = vec![0u8; format.compute_row_byte_count(rect[2] as u32) * rect[3] as usize];
		device.read_target(target, attachment_index, rect, format, &mut bytes).expect("읽기");
		let value_list = match format {
			TextureFormat::Rgba32Float => bytes.chunks_exact(4).map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) * 255.0).collect(),
			TextureFormat::Rgba16Uint => bytes.chunks_exact(2).map(|chunk| f32::from(u16::from_le_bytes([chunk[0], chunk[1]]))).collect(),
			_ => bytes.iter().map(|byte| f32::from(*byte)).collect(),
		};
		self.picture_list.borrow_mut().push(Picture { name: name.into(), value_list, allowed_count });
	}

	//==============================================================================
	/// 값의 목록 담기.
	//==============================================================================
	pub fn note(&self, name: impl Into<String>, value_list: Vec<f32>) {
		self.picture_list.borrow_mut().push(Picture { name: name.into(), value_list, allowed_count: 0 });
	}
}

//==============================================================================
/// 같은 부름을 두 장치에 넣고 그림을 견주기. (다른 것은 모두 모아 한 번에 알린다)
///
/// # 인자
/// - `scene`: 장면. (장치와 그림을 담을 곳을 받는다)
//==============================================================================
pub fn compare_devices(scene: impl Fn(&dyn GraphicsDevice, &Album)) {
	if !has_shader_tools() {
		return;
	}
	let opengl_album = Album::default();
	scene(&GlDevice::new(create_opengl()), &opengl_album);
	let metal_album = Album::default();
	let metal = create_metal();
	scene(&metal, &metal_album);
	metal.wait_idle();
	assert_eq!(metal.read_error_count(), 0, "GPU 의 오류");
	compare_albums(&opengl_album, &metal_album, 1.0);
}

//==============================================================================
/// 그림 모음 견주기. (화소는 값 넷이다)
///
/// # 인자
/// - `left`, `right`: 견줄 두 모음.
/// - `tolerance`: 채널마다 봐줄 차이.
//==============================================================================
pub fn compare_albums(left: &Album, right: &Album, tolerance: f32) {
	let (left_list, right_list) = (left.picture_list.borrow(), right.picture_list.borrow());
	assert_eq!(left_list.len(), right_list.len(), "그림의 수");
	let mut failure_list = Vec::new();
	for (left_picture, right_picture) in left_list.iter().zip(right_list.iter()) {
		assert_eq!(left_picture.name, right_picture.name, "그림의 차례");
		assert_eq!(left_picture.value_list.len(), right_picture.value_list.len(), "{} 의 크기", left_picture.name);
		let mut different_list = Vec::new();
		let mut maximum_difference = 0.0f32;
		for (pixel_index, (left_pixel, right_pixel)) in left_picture.value_list.chunks(4).zip(right_picture.value_list.chunks(4)).enumerate() {
			let difference = left_pixel.iter().zip(right_pixel).map(|(left_value, right_value)| if left_value == right_value || left_value.is_nan() && right_value.is_nan() { 0.0 } else { (left_value - right_value).abs() }).fold(0.0f32, |maximum, value| if value.is_nan() || value > maximum { value } else { maximum });
			maximum_difference = maximum_difference.max(difference);
			if difference.is_nan() || difference > tolerance {
				different_list.push((pixel_index, left_pixel.to_vec(), right_pixel.to_vec()));
			}
		}
		let pixel_count = left_picture.value_list.len().div_ceil(4);
		let color_count = left_picture.value_list.chunks(4).map(|pixel| pixel.iter().map(|value| value.to_bits()).collect::<Vec<u32>>()).collect::<std::collections::HashSet<_>>().len();
		println!("그림 | {} | 화소 {} | 색 {} | 다른 화소 {} | 가장 큰 차이 {}", left_picture.name, pixel_count, color_count, different_list.len(), maximum_difference);
		// VANILLA_PICTURE_MAP 이 이름에 들어 있는 그림은 두 장치가 칠한 자리를 글자로 적는다. (폭 32, 위가 마지막 행)
		if std::env::var("VANILLA_PICTURE_MAP").is_ok_and(|name| left_picture.name.contains(&name)) {
			for row in (0..pixel_count / 32).rev() {
				let write_row = |picture: &Picture| -> String { (0..32).map(|column| picture.value_list[(row * 32 + column) * 4..][..4].iter().map(|value| value.abs() as u32).sum::<u32>()).map(|sum| if sum == 0 { '.' } else { char::from(b'a' + (sum % 26) as u8) }).collect() };
				println!("{}   {}", write_row(left_picture), write_row(right_picture));
			}
		}
		if different_list.len() > left_picture.allowed_count {
			failure_list.push(format!("{}: 화소 {} 가운데 {} 이 다르다. (봐주는 수 {}) 처음 것 {:?}", left_picture.name, pixel_count, different_list.len(), left_picture.allowed_count, &different_list[..different_list.len().min(4)]));
		}
	}
	assert!(failure_list.is_empty(), "\n{}", failure_list.join("\n"));
}

//==============================================================================
/// 실수 목록의 바이트.
//==============================================================================
pub fn to_bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

//==============================================================================
/// 고정 상태의 처음 값. (삼각형, 섞지 않음, 모두 씀)
//==============================================================================
pub const fn create_state() -> RenderState {
	RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: u8::MAX, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false }
}

//==============================================================================
/// 되풀이되는 난수. (씨앗이 같으면 같은 줄이다)
//==============================================================================
pub struct NumberSequence(pub u64);

impl NumberSequence {
	//==============================================================================
	/// 0 부터 count 앞까지의 수 하나.
	//==============================================================================
	pub fn read(&mut self, count: usize) -> usize {
		self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		((self.0 >> 33) as usize) % count
	}

	//==============================================================================
	/// 0 ~ 1 의 수 하나. (256 단계)
	//==============================================================================
	pub fn read_ratio(&mut self) -> f32 {
		self.read(256) as f32 / 255.0
	}

	//==============================================================================
	/// 목록에서 하나 고르기.
	//==============================================================================
	pub fn pick<T: Copy>(&mut self, list: &[T]) -> T {
		list[self.read(list.len())]
	}
}
