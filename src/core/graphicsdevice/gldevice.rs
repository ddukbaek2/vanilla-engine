//==============================================================================
//! OpenGL 장치. (데스크탑 GL 3.3, 웹 WebGL2, glow::Context 를 든다)
//! - 기기의 한도, 확장, 판, 형식을 묻는 GL 은 이 파일에만 있다. 엔진은 GlContext::get_limits, GlContext::read_format_support 로 묻는다.
//!   GL 에만 있는 물음(판 버리기, 저장소 잡기, 엔진 표에 없는 형식의 표본 수)은 이 장치의 함수로 두고 GlContext::read_opengl_device 로 부른다.
//! - 상태 캐시 아래에 있어 상태 캐시를 모른다. 묻느라 묶은 것은 GL 에서 읽어 둔 앞의 것으로 되돌려, 상태 캐시의 기억이 어긋나지 않게 한다.
//! - 자원, 프로그램, 패스, 그리기는 아직 GlContext 의 GL 함수로 한다. 그 자리의 트레이트 함수는 부르면 분명한 오류가 난다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::FormatFamily;
use crate::core::glcontext::read_context_loss;
use crate::core::graphic::{is_gl_binding_present, GlUniformLocation};
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use glow::HasContext;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// 바뀌지 않는 한도 값 가운데 i32 하나로 읽는 것. (처음 읽을 때 한 번 묻고 기억한다)
const CONSTANT_PARAMETER_LIST: [u32; 17] = [glow::MAX_TEXTURE_SIZE, glow::MAX_CUBE_MAP_TEXTURE_SIZE, glow::MAX_3D_TEXTURE_SIZE, glow::MAX_ARRAY_TEXTURE_LAYERS, glow::MAX_RENDERBUFFER_SIZE, glow::MAX_SAMPLES, glow::MAX_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS, glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_ATTRIBS, glow::MAX_VERTEX_UNIFORM_VECTORS, glow::MAX_FRAGMENT_UNIFORM_VECTORS, glow::MAX_VARYING_VECTORS, glow::MAX_DRAW_BUFFERS, glow::MAX_COLOR_ATTACHMENTS, glow::MAX_UNIFORM_BUFFER_BINDINGS, glow::MAX_UNIFORM_BLOCK_SIZE];

/// 누르지 않은 형식과 GL 내부 형식의 짝.
const INTERNAL_FORMAT_TABLE: [(TextureFormat, u32); 13] = [
	(TextureFormat::R8Unorm, glow::R8),
	(TextureFormat::R8Uint, glow::R8UI),
	(TextureFormat::Rg16Uint, glow::RG16UI),
	(TextureFormat::Rgba16Uint, glow::RGBA16UI),
	(TextureFormat::Rgba8Unorm, glow::RGBA8),
	(TextureFormat::Rgba8UnormSrgb, glow::SRGB8_ALPHA8),
	(TextureFormat::Rgba16Float, glow::RGBA16F),
	(TextureFormat::Rgba32Float, glow::RGBA32F),
	(TextureFormat::Rgb8Unorm, glow::RGB8),
	(TextureFormat::Rgb16Float, glow::RGB16F),
	(TextureFormat::Depth16, glow::DEPTH_COMPONENT16),
	(TextureFormat::Depth24, glow::DEPTH_COMPONENT24),
	(TextureFormat::Depth24Stencil8, glow::DEPTH24_STENCIL8),
];

/// 컨텍스트를 잃어 물을 수 없는 동안의 한도.
static UNKNOWN_LIMITS: DeviceLimits = DeviceLimits::new_unknown();

//==============================================================================
/// GL 내부 형식의 엔진 형식 찾기. (엔진이 쓰지 않는 형식이면 None)
//==============================================================================
pub(crate) fn find_texture_format(internal_format: u32) -> Option<TextureFormat> {
	INTERNAL_FORMAT_TABLE.iter().find(|(_, table_internal_format)| *table_internal_format == internal_format).map(|(format, _)| *format)
}

//==============================================================================
/// 엔진 형식의 GL 내부 형식. (누르지 않은 형식만, 압축 형식이면 None)
//==============================================================================
fn find_internal_format(format: TextureFormat) -> Option<u32> {
	INTERNAL_FORMAT_TABLE.iter().find(|(table_format, _)| *table_format == format).map(|(_, internal_format)| *internal_format)
}

//==============================================================================
/// 기억한 형식의 답.
//==============================================================================
struct FormatSupportCache {
	/// 답을 읽은 때의 잃은 수. (되살아난 컨텍스트는 다른 GPU 일 수 있어 다시 묻는다)
	loss_count: u32,
	support_table: HashMap<TextureFormat, FormatSupport>,
}

//==============================================================================
/// OpenGL 장치.
//==============================================================================
pub(crate) struct GlDevice {
	context: glow::Context,
	limits: OnceLock<DeviceLimits>,
	format_support_cache: Mutex<FormatSupportCache>,
	constant_parameter_list: [OnceLock<i32>; CONSTANT_PARAMETER_LIST.len()], // CONSTANT_PARAMETER_LIST 와 같은 차례.
}

impl GlDevice {
	//==============================================================================
	/// 생성. (GL 을 부르지 않는다)
	//==============================================================================
	pub(crate) fn new(context: glow::Context) -> GlDevice {
		GlDevice {
			context,
			limits: OnceLock::new(),
			format_support_cache: Mutex::new(FormatSupportCache { loss_count: 0, support_table: HashMap::new() }),
			constant_parameter_list: std::array::from_fn(|_| OnceLock::new()),
		}
	}

	//==============================================================================
	/// 안의 glow 컨텍스트.
	//==============================================================================
	#[inline]
	pub(crate) fn get_context(&self) -> &glow::Context {
		&self.context
	}

	//==============================================================================
	/// 안의 glow 컨텍스트를 고쳐 쓰려고 읽기.
	//==============================================================================
	#[inline]
	pub(crate) fn get_context_mut(&mut self) -> &mut glow::Context {
		&mut self.context
	}

	//==============================================================================
	/// 바뀌지 않는 한도 값 읽기. (GL 이름으로, 처음에 한 번 묻는다)
	/// - 0 은 컨텍스트를 잃어 답하지 못한 값이라 기억하지 않는다. (살아 있는 GL 의 한도에는 0 이 없다)
	///
	/// # 인자
	/// - `parameter`: GL 이름. (MAX_TEXTURE_SIZE 같은 것)
	///
	/// # 돌려줌
	/// 한도 값. 바뀌지 않는 한도가 아니면 None. (GL 에 묻지 않는다)
	//==============================================================================
	pub(crate) fn find_constant_parameter(&self, parameter: u32) -> Option<i32> {
		let parameter_index = CONSTANT_PARAMETER_LIST.iter().position(|constant_parameter| *constant_parameter == parameter)?;
		let constant_parameter = &self.constant_parameter_list[parameter_index];
		if let Some(value) = constant_parameter.get() {
			return Some(*value);
		}
		let value = unsafe { self.context.get_parameter_i32(parameter) };
		if value != 0 {
			let _ = constant_parameter.set(value);
		}
		Some(value)
	}

	//==============================================================================
	/// 바뀌지 않는 한도 값 읽기. (0 이상, 목록에 없는 이름은 GL 에 묻는다)
	//==============================================================================
	fn read_limit(&self, parameter: u32) -> u32 {
		self.find_constant_parameter(parameter).unwrap_or_else(|| unsafe { self.context.get_parameter_i32(parameter) }).max(0) as u32
	}

	//==============================================================================
	/// 이름에 그 글이 든 확장이 있는지. (앞머리 GL_KHR_, GL_ARB_, KHR_ 가 기기마다 다른 확장)
	//==============================================================================
	fn has_extension_containing(&self, name_part: &str) -> bool {
		self.context.supported_extensions().iter().any(|extension_name| extension_name.contains(name_part))
	}

	//==============================================================================
	/// 확장이 있는지.
	//==============================================================================
	fn has_extension(&self, extension_name: &str) -> bool {
		self.context.supported_extensions().contains(extension_name)
	}

	//==============================================================================
	/// 한도와 기능을 GL 에서 읽기.
	//==============================================================================
	fn read_limits(&self) -> DeviceLimits {
		let mut maximum_viewport_size = [0i32; 2];
		unsafe {
			self.context.get_parameter_i32_slice(glow::MAX_VIEWPORT_DIMS, &mut maximum_viewport_size);
		}
		let maximum_anisotropy = if self.has_extension_containing("texture_filter_anisotropic") {
			Some(unsafe { self.context.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT) })
		}
		else {
			None
		};
		DeviceLimits {
			maximum_texture_size: self.read_limit(glow::MAX_TEXTURE_SIZE),
			maximum_cube_size: self.read_limit(glow::MAX_CUBE_MAP_TEXTURE_SIZE),
			maximum_array_layers: self.read_limit(glow::MAX_ARRAY_TEXTURE_LAYERS),
			maximum_volume_size: self.read_limit(glow::MAX_3D_TEXTURE_SIZE),
			maximum_viewport_size: maximum_viewport_size.map(|size| size.max(0) as u32),
			maximum_fragment_samplers: self.read_limit(glow::MAX_TEXTURE_IMAGE_UNITS),
			maximum_vertex_samplers: self.read_limit(glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS),
			maximum_texture_units: self.read_limit(glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS),
			maximum_color_attachments: self.read_limit(glow::MAX_COLOR_ATTACHMENTS),
			maximum_vertex_attributes: self.read_limit(glow::MAX_VERTEX_ATTRIBS),
			maximum_uniform_block_bytes: self.read_limit(glow::MAX_UNIFORM_BLOCK_SIZE),
			uniform_offset_alignment: self.read_limit(glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT),
			maximum_sample_count: self.read_limit(glow::MAX_SAMPLES),
			maximum_anisotropy,
			// 데스크탑은 GL 3.3 코어라 늘 잰다. 웹은 확장이 있어야 한다.
			has_timer: cfg!(not(target_arch = "wasm32")) || self.has_extension("EXT_disjoint_timer_query_webgl2"),
			has_parallel_program_build: self.has_extension_containing("parallel_shader_compile"),
		}
	}

	//==============================================================================
	/// 데스크탑 GL 이 그 판 이상인지. (GL ES 와 웹은 거짓)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn is_desktop_version(&self, major: u32, minor: u32) -> bool {
		let version = self.context.version();
		!version.is_embedded && (version.major, version.minor) >= (major, minor)
	}

	//==============================================================================
	/// GL ES 3.0 이상인지. (네이티브의 GL ES)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	fn is_embedded_version(&self) -> bool {
		let version = self.context.version();
		version.is_embedded && version.major >= 3
	}

	//==============================================================================
	/// 판 버리기(glInvalidateFramebuffer)를 부를 수 있는지. (웹과 GL ES 3.0 은 늘, 데스크탑 GL 은 4.3 이나 GL_ARB_invalidate_subdata 가 있을 때)
	/// - glow 는 싣지 못한 GL 함수를 부르면 멈추므로 데스크탑 GL 3.3, 4.1 에서는 부르지 않는다.
	//==============================================================================
	pub(crate) fn is_invalidate_framebuffer_supported(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			true
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.is_embedded_version() || self.is_desktop_version(4, 3) || (!self.context.version().is_embedded && self.has_extension("GL_ARB_invalidate_subdata"))
		}
	}

	//==============================================================================
	/// 밉 단계의 저장소를 한 번에 잡을 수 있는지. (glTexStorage2D, WebGL2 와 GL ES 에 있고 데스크탑 GL 3.3 에는 없다)
	//==============================================================================
	pub(crate) fn is_texture_storage_supported(&self) -> bool {
		cfg!(target_arch = "wasm32") || self.context.version().is_embedded
	}

	//==============================================================================
	/// 포맷마다 받는 표본 수를 물을 수 있는지. (glow 는 싣지 못한 GL 함수를 부르면 멈추므로 먼저 본다)
	/// - glGetInternalformativ 는 GL 4.2, GL ES 3.0, GL_ARB_internalformat_query 에 있다.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn is_internal_format_query_supported(&self) -> bool {
		self.is_embedded_version() || self.is_desktop_version(4, 2) || (!self.context.version().is_embedded && self.has_extension("GL_ARB_internalformat_query"))
	}

	//==============================================================================
	/// 렌더버퍼 포맷 하나가 받는 표본 수. (GL 내부 형식으로, GL 이 준 차례)
	/// - 포맷마다 물을 수 없으면(GL 3.3) MAX_SAMPLES 까지의 2 의 거듭제곱을 받는 것으로 본다.
	///   그때는 GL 이 더 큰 수로 지을 수 있어, 지은 쪽이 RENDERBUFFER_SAMPLES 로 실제 수를 읽는다.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn read_sample_count_list(&self, internal_format: u32) -> Vec<u32> {
		if self.is_internal_format_query_supported() {
			let mut sample_count_count = [0i32];
			unsafe {
				self.context.get_internal_format_i32_slice(glow::RENDERBUFFER, internal_format, glow::NUM_SAMPLE_COUNTS, &mut sample_count_count);
			}
			if sample_count_count[0] > 0 {
				let mut sample_count_list = vec![0i32; sample_count_count[0] as usize];
				unsafe {
					self.context.get_internal_format_i32_slice(glow::RENDERBUFFER, internal_format, glow::SAMPLES, &mut sample_count_list);
				}
				return sample_count_list.into_iter().map(|sample_count| sample_count.max(0) as u32).collect();
			}
		}
		let maximum_sample_count = self.read_limit(glow::MAX_SAMPLES);
		let mut sample_count_list = Vec::new();
		let mut sample_count = 2;
		while sample_count < maximum_sample_count {
			sample_count_list.push(sample_count);
			sample_count *= 2;
		}
		if maximum_sample_count >= 2 {
			sample_count_list.push(maximum_sample_count);
		}
		sample_count_list
	}

	//==============================================================================
	/// 렌더버퍼 포맷 하나가 받는 표본 수. (원본 getInternalformatParameter(RENDERBUFFER, 포맷, SAMPLES), 큰 것부터, 못 읽으면 빈 목록)
	/// - WebGL2 는 NUM_SAMPLE_COUNTS 를 받지 않고 SAMPLES 로 Int32Array 를 돌려준다. glow 는 길이를 먼저 알아야 해서 플랫폼 층이 든 같은 컨텍스트로 바로 읽는다.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn read_sample_count_list(&self, internal_format: u32) -> Vec<u32> {
		use wasm_bindgen::JsCast;
		let Some(context) = crate::platform::read_engine_gl_context() else {
			return Vec::new();
		};
		let Ok(value) = context.get_internalformat_parameter(glow::RENDERBUFFER, internal_format, glow::SAMPLES) else {
			return Vec::new();
		};
		match value.dyn_ref::<js_sys::Int32Array>() {
			Some(sample_count_array) => {
				sample_count_array.to_vec().into_iter().map(|sample_count| sample_count.max(0) as u32).collect()
			}
			None => {
				Vec::new()
			}
		}
	}

	//==============================================================================
	/// 압축 꼴의 갈래를 올릴 수 있는지. (웹은 원본과 같은 WebGL 확장, 데스크탑은 GL 판과 확장)
	/// - BC1 과 BC3 은 sRGB 형식까지 있어야 받는 것으로 친다. (같은 꼴을 색과 자료 둘 다에 쓸 수 있게) ASTC 는 LDR 프로필이 있어야 한다.
	/// - 데스크탑 GL 의 ETC2 는 받지 않는 것으로 친다. 드라이버가 받기는 해도 RGBA8 로 풀어 두어 메모리가 줄지 않는다. (WebGL 확장 명세도 이때는 확장을 알리지 않게 한다)
	//==============================================================================
	fn is_format_family_supported(&self, family: FormatFamily) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			match family {
				FormatFamily::S3tc => self.has_extension("WEBGL_compressed_texture_s3tc") && self.has_extension("WEBGL_compressed_texture_s3tc_srgb"),
				FormatFamily::Rgtc => self.has_extension("EXT_texture_compression_rgtc"),
				FormatFamily::Bptc => self.has_extension("EXT_texture_compression_bptc"),
				FormatFamily::Etc => self.has_extension("WEBGL_compressed_texture_etc"),
				FormatFamily::Astc => self.context.compressed_texture_astc_supports_ldr_profile(),
				FormatFamily::Uncompressed => true,
			}
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			match family {
				// 맥의 GL 은 sRGB 확장을 목록에 올리지 않지만 sRGB S3TC 를 받는다. (GL 4.1 에 직접 올려 확인)
				FormatFamily::S3tc => self.has_extension("GL_EXT_texture_compression_s3tc") && (cfg!(target_os = "macos") || self.has_extension("GL_EXT_texture_sRGB") || self.has_extension("GL_EXT_texture_compression_s3tc_srgb")),
				FormatFamily::Rgtc => self.is_desktop_version(3, 0) || self.has_extension("GL_EXT_texture_compression_rgtc"),
				FormatFamily::Bptc => self.is_desktop_version(4, 2) || self.has_extension("GL_ARB_texture_compression_bptc") || self.has_extension("GL_EXT_texture_compression_bptc"),
				FormatFamily::Etc => self.is_embedded_version(),
				FormatFamily::Astc => self.has_extension("GL_KHR_texture_compression_astc_ldr"),
				FormatFamily::Uncompressed => true,
			}
		}
	}

	//==============================================================================
	/// 1 x 1 반 정밀도 실수 텍스처를 붙인 프레임버퍼가 완성되는지. (그릴 수 있는지 실제로 지어 본다)
	/// - 유닛의 텍스처와 그리기, 읽기 프레임버퍼 묶음을 GL 에서 읽어 두었다가 그대로 되돌린다.
	//==============================================================================
	fn probe_half_float_target(&self, internal_format: u32, pixel_format: u32) -> bool {
		let context = &self.context;
		unsafe {
			let previous_texture = if is_gl_binding_present(glow::TEXTURE_BINDING_2D) { context.get_parameter_texture(glow::TEXTURE_BINDING_2D) } else { None };
			let previous_draw_framebuffer = if is_gl_binding_present(glow::DRAW_FRAMEBUFFER_BINDING) { context.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) } else { None };
			let previous_read_framebuffer = if is_gl_binding_present(glow::READ_FRAMEBUFFER_BINDING) { context.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING) } else { None };
			let Ok(test_texture) = context.create_texture() else {
				return false;
			};
			let Ok(test_framebuffer) = context.create_framebuffer() else {
				context.delete_texture(test_texture);
				return false;
			};
			context.bind_texture(glow::TEXTURE_2D, Some(test_texture));
			context.tex_image_2d(glow::TEXTURE_2D, 0, internal_format as i32, 1, 1, 0, pixel_format, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
			context.bind_framebuffer(glow::FRAMEBUFFER, Some(test_framebuffer));
			context.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(test_texture), 0);
			let is_complete = context.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
			context.bind_framebuffer(glow::DRAW_FRAMEBUFFER, previous_draw_framebuffer);
			context.bind_framebuffer(glow::READ_FRAMEBUFFER, previous_read_framebuffer);
			context.bind_texture(glow::TEXTURE_2D, previous_texture);
			context.delete_framebuffer(test_framebuffer);
			context.delete_texture(test_texture);
			is_complete
		}
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처를 견주며 선형으로 거르는지. (데스크탑은 늘 거른다, 웹은 32 비트 실수를 거르는 GPU 면 깊이도 거르고, 아니면 그려 본다)
	//==============================================================================
	fn is_precise_depth_filterable(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			self.has_extension("OES_texture_float_linear") || web::is_depth_filter_probed()
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			true
		}
	}

	//==============================================================================
	/// 32 비트 실수 텍스처를 선형으로 거르는지. (데스크탑 GL 3.3 은 늘 거른다)
	//==============================================================================
	fn is_float_filterable(&self) -> bool {
		#[cfg(target_arch = "wasm32")]
		{
			self.has_extension("OES_texture_float_linear")
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			!self.context.version().is_embedded || self.has_extension("GL_OES_texture_float_linear")
		}
	}

	//==============================================================================
	/// 32 비트 실수 판에 그리고 섞을 수 있는지. (그리기, 섞기, 데스크탑 GL 3.3 은 늘 된다)
	//==============================================================================
	fn read_float_target_support(&self) -> (bool, bool) {
		#[cfg(target_arch = "wasm32")]
		let (target_extension_name, blend_extension_name, is_core) = ("EXT_color_buffer_float", "EXT_float_blend", false);
		#[cfg(not(target_arch = "wasm32"))]
		let (target_extension_name, blend_extension_name, is_core) = ("GL_EXT_color_buffer_float", "GL_EXT_float_blend", !self.context.version().is_embedded);
		let is_render_target = is_core || self.has_extension(target_extension_name);
		(is_render_target, is_render_target && (is_core || self.has_extension(blend_extension_name)))
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일을 GL 에서 읽기.
	/// - 정수와 8 비트 색, 깊이 형식은 GL 3.3 과 WebGL2 가 늘 받는 것이라 묻지 않는다. 실수 판과 압축 꼴, 깊이 거르기만 기기에 묻는다.
	//==============================================================================
	fn read_format_support_from_gl(&self, format: TextureFormat) -> FormatSupport {
		let mut format_support = match format {
			TextureFormat::R8Uint | TextureFormat::Rg16Uint | TextureFormat::Rgba16Uint => {
				// 정수는 거르지도 섞지도 못한다. 멀티샘플은 GL ES 3.0 이 받지 않아 데스크탑에서도 빈 목록으로 둔다.
				return FormatSupport { is_sampled: true, is_render_target: true, ..FormatSupport::default() };
			}
			TextureFormat::Compressed(compressed_format, color_space) => {
				let is_sampled = self.is_format_family_supported(compressed_format.read_family()) && (color_space == ColorSpace::Gamma || compressed_format.has_color_format());
				return FormatSupport { is_sampled, is_filtered: is_sampled, ..FormatSupport::default() };
			}
			TextureFormat::R8Unorm | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgb8Unorm => {
				FormatSupport { is_sampled: true, is_filtered: true, is_render_target: true, is_blended: true, ..FormatSupport::default() }
			}
			TextureFormat::Rgba16Float => {
				// 웹은 확장이 있어야 그릴 수 있다. 없으면 지어 보지 않는다.
				let is_probed = cfg!(not(target_arch = "wasm32")) || self.has_extension("EXT_color_buffer_float") || self.has_extension("EXT_color_buffer_half_float");
				let is_render_target = is_probed && self.probe_half_float_target(glow::RGBA16F, glow::RGBA);
				FormatSupport { is_sampled: true, is_filtered: true, is_render_target, is_blended: is_render_target, ..FormatSupport::default() }
			}
			TextureFormat::Rgb16Float => {
				// 웹에서 세 채널 실수 판을 받게 하는 것은 EXT_color_buffer_half_float 뿐이다.
				let is_probed = cfg!(not(target_arch = "wasm32")) || self.has_extension("EXT_color_buffer_half_float");
				let is_render_target = is_probed && self.probe_half_float_target(glow::RGB16F, glow::RGB);
				FormatSupport { is_sampled: true, is_filtered: true, is_render_target, is_blended: is_render_target, ..FormatSupport::default() }
			}
			TextureFormat::Rgba32Float => {
				let (is_render_target, is_blended) = self.read_float_target_support();
				FormatSupport { is_sampled: true, is_filtered: self.is_float_filterable(), is_render_target, is_blended, ..FormatSupport::default() }
			}
			TextureFormat::Depth16 | TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 => {
				// GL ES 3.0 과 WebGL2 는 견주지 않는 깊이를 거르지 않는다. 스텐실이 붙은 24 비트는 따로 그려 보지 않고 24 비트와 같은 것으로 본다.
				let is_filtered = cfg!(not(target_arch = "wasm32")) && !self.context.version().is_embedded;
				let is_compare_filtered = format == TextureFormat::Depth16 || self.is_precise_depth_filterable();
				FormatSupport { is_sampled: true, is_filtered, is_compare_filtered, is_render_target: true, ..FormatSupport::default() }
			}
		};
		if format_support.is_render_target {
			if let Some(internal_format) = find_internal_format(format) {
				format_support.sample_counts = self.read_sample_count_list(internal_format);
			}
		}
		format_support
	}

	//==============================================================================
	/// 형식의 기억 빌리기. (앞서 컨텍스트를 잃었으면 비운다)
	//==============================================================================
	fn borrow_format_support_cache(&self, loss_count: u32) -> MutexGuard<'_, FormatSupportCache> {
		let mut format_support_cache = self.format_support_cache.lock().unwrap_or_else(PoisonError::into_inner);
		if format_support_cache.loss_count != loss_count {
			format_support_cache.loss_count = loss_count;
			format_support_cache.support_table.clear();
		}
		format_support_cache
	}
}

//==============================================================================
/// 아직 장치로 옮기지 않은 함수의 오류 글.
//==============================================================================
fn describe_missing_function(function_name: &str) -> String {
	format!("GraphicsDevice::{} 는 'opengl' 장치에 아직 없습니다. 지금은 GlContext 의 GL 함수로 합니다.", function_name)
}

impl GraphicsDevice for GlDevice {
	fn get_name(&self) -> &str {
		"opengl"
	}

	//==============================================================================
	/// 한도와 기능. (처음 물을 때 한 번 읽는다, 되살아난 컨텍스트에도 처음 값이다)
	/// - 컨텍스트를 잃은 동안 처음 물으면 기억하지 않고 모두 0 인 값을 준다. 잃었다는 사건이 오기 전이면 GL 이 0 으로 답하는 것으로 안다. (웹)
	//==============================================================================
	fn get_limits(&self) -> &DeviceLimits {
		if let Some(limits) = self.limits.get() {
			return limits;
		}
		if read_context_loss().0 {
			return &UNKNOWN_LIMITS;
		}
		let limits = self.read_limits();
		if cfg!(target_arch = "wasm32") && limits.maximum_texture_size == 0 {
			return &UNKNOWN_LIMITS;
		}
		self.limits.get_or_init(|| limits)
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일. (형식마다 한 번 읽는다, 컨텍스트를 잃은 동안의 답은 기억하지 않는다)
	//==============================================================================
	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		let (is_context_lost, loss_count) = read_context_loss();
		if let Some(format_support) = self.borrow_format_support_cache(loss_count).support_table.get(&format) {
			return format_support.clone();
		}
		let format_support = self.read_format_support_from_gl(format);
		if !is_context_lost {
			self.borrow_format_support_cache(loss_count).support_table.insert(format, format_support.clone());
		}
		format_support
	}

	fn create_texture(&self, _descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		Err(describe_missing_function("create_texture"))
	}

	fn write_texture(&self, _texture: TextureHandle, _region: &TextureRegion, _bytes: &[u8], _row_byte_count: usize) {
		panic!("{}", describe_missing_function("write_texture"));
	}

	fn set_texture_sampler(&self, _texture: TextureHandle, _sampler: &SamplerDescriptor) {
		panic!("{}", describe_missing_function("set_texture_sampler"));
	}

	fn generate_mipmap(&self, _texture: TextureHandle) {
		panic!("{}", describe_missing_function("generate_mipmap"));
	}

	fn delete_texture(&self, _texture: TextureHandle) {
		panic!("{}", describe_missing_function("delete_texture"));
	}

	fn create_sampler(&self, _sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		Err(describe_missing_function("create_sampler"))
	}

	fn delete_sampler(&self, _sampler: SamplerHandle) {
		panic!("{}", describe_missing_function("delete_sampler"));
	}

	fn create_buffer(&self, _descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		Err(describe_missing_function("create_buffer"))
	}

	fn write_buffer(&self, _buffer: BufferHandle, _byte_offset: usize, _bytes: &[u8], _is_rest_discarded: bool) {
		panic!("{}", describe_missing_function("write_buffer"));
	}

	fn delete_buffer(&self, _buffer: BufferHandle) {
		panic!("{}", describe_missing_function("delete_buffer"));
	}

	fn create_vertex_input(&self, _descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		Err(describe_missing_function("create_vertex_input"))
	}

	fn read_vertex_layout(&self, _vertex_input: VertexInputHandle) -> u32 {
		panic!("{}", describe_missing_function("read_vertex_layout"));
	}

	fn delete_vertex_input(&self, _vertex_input: VertexInputHandle) {
		panic!("{}", describe_missing_function("delete_vertex_input"));
	}

	fn create_render_target(&self, _descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		Err(describe_missing_function("create_render_target"))
	}

	fn set_render_target_view(&self, _render_target: RenderTargetHandle, _attachment_index: usize, _view: &TextureView) {
		panic!("{}", describe_missing_function("set_render_target_view"));
	}

	fn read_target_signature(&self, _render_target: Option<RenderTargetHandle>) -> TargetSignature {
		panic!("{}", describe_missing_function("read_target_signature"));
	}

	fn delete_render_target(&self, _render_target: RenderTargetHandle) {
		panic!("{}", describe_missing_function("delete_render_target"));
	}

	fn create_program(&self, _descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		Err(describe_missing_function("create_program"))
	}

	fn read_program_state(&self, _program: ProgramHandle) -> ProgramState {
		panic!("{}", describe_missing_function("read_program_state"));
	}

	fn find_uniform(&self, _program: ProgramHandle, _name: &str) -> Option<GlUniformLocation> {
		panic!("{}", describe_missing_function("find_uniform"));
	}

	fn write_uniform(&self, _program: ProgramHandle, _location: &GlUniformLocation, _value: UniformValue) {
		panic!("{}", describe_missing_function("write_uniform"));
	}

	fn delete_program(&self, _program: ProgramHandle) {
		panic!("{}", describe_missing_function("delete_program"));
	}

	// GL 은 그리는 순간의 상태로 그려 미리 지을 파이프라인이 없다.
	fn prepare_pipeline(&self, _descriptor: &PipelineDescriptor) {
	}

	fn begin_frame(&self, _screen_size: [u32; 2]) -> Result<(), DeviceError> {
		panic!("{}", describe_missing_function("begin_frame"));
	}

	fn end_frame(&self) -> Result<(), DeviceError> {
		panic!("{}", describe_missing_function("end_frame"));
	}

	fn begin_pass(&self, _descriptor: &PassDescriptor) {
		panic!("{}", describe_missing_function("begin_pass"));
	}

	fn end_pass(&self) {
		panic!("{}", describe_missing_function("end_pass"));
	}

	fn set_pipeline(&self, _descriptor: &PipelineDescriptor) -> Result<(), String> {
		Err(describe_missing_function("set_pipeline"))
	}

	fn set_vertex_input(&self, _vertex_input: VertexInputHandle) {
		panic!("{}", describe_missing_function("set_vertex_input"));
	}

	fn set_constant_attribute(&self, _location: u32, _value: [f32; 4]) {
		panic!("{}", describe_missing_function("set_constant_attribute"));
	}

	fn set_texture(&self, _texture_unit: u32, _texture: Option<TextureHandle>, _sampler: Option<SamplerHandle>) {
		panic!("{}", describe_missing_function("set_texture"));
	}

	fn set_uniform_buffer(&self, _block_binding: u32, _buffer: BufferHandle, _byte_offset: usize, _byte_count: usize) {
		panic!("{}", describe_missing_function("set_uniform_buffer"));
	}

	fn set_viewport(&self, _rect: [i32; 4]) {
		panic!("{}", describe_missing_function("set_viewport"));
	}

	fn set_scissor(&self, _rect: Option<[i32; 4]>) {
		panic!("{}", describe_missing_function("set_scissor"));
	}

	fn set_stencil_reference(&self, _reference: u8) {
		panic!("{}", describe_missing_function("set_stencil_reference"));
	}

	fn clear_rect(&self, _rect: [i32; 4], _color: Option<[f32; 4]>, _color_write: [bool; 4], _depth: Option<f32>, _stencil: Option<(u8, u8)>) {
		panic!("{}", describe_missing_function("clear_rect"));
	}

	fn draw(&self, _draw_call: &DrawCall) {
		panic!("{}", describe_missing_function("draw"));
	}

	fn blit(&self, _descriptor: &BlitDescriptor) {
		panic!("{}", describe_missing_function("blit"));
	}

	fn copy_target_to_texture(&self, _source: Option<RenderTargetHandle>, _source_origin: [i32; 2], _texture: TextureHandle, _region: &TextureRegion) {
		panic!("{}", describe_missing_function("copy_target_to_texture"));
	}

	fn read_target(&self, _source: Option<RenderTargetHandle>, _attachment_index: usize, _rect: [i32; 4], _format: TextureFormat, _bytes: &mut [u8]) -> Result<(), String> {
		Err(describe_missing_function("read_target"))
	}

	fn begin_timer(&self) -> Option<TimerHandle> {
		panic!("{}", describe_missing_function("begin_timer"));
	}

	fn end_timer(&self) {
		panic!("{}", describe_missing_function("end_timer"));
	}

	fn read_timer(&self, _timer: TimerHandle) -> Option<u64> {
		panic!("{}", describe_missing_function("read_timer"));
	}

	fn wait_idle(&self) {
		panic!("{}", describe_missing_function("wait_idle"));
	}
}

//==============================================================================
/// GL 3.3 코어인지 보기. (아니면 까닭을 담은 Err, 컨텍스트를 지은 네이티브 갈래가 그래픽을 짓기 전에 부른다)
/// - 3.3 을 청해도 드라이버가 없는 윈도우는 GDI 의 GL 1.1 을 돌려준다. (WGL_ARB_create_context 가 없으면 glutin 이 판을 묻지 않은 컨텍스트를 만든다) 셰이더 함수가 없어 그리기 전에 알린다.
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn check_version(context: &glow::Context) -> Result<(), String> {
	let gl_version = context.version();
	if gl_version.is_embedded || (gl_version.major, gl_version.minor) < (3, 3) {
		return Err(format!("OpenGL 3.3 코어가 없다: {}.{} {} (그래픽 드라이버를 깔거나, GPU 가 없는 기계는 메사 llvmpipe 같은 소프트웨어 GL 을 둔다)", gl_version.major, gl_version.minor, gl_version.vendor_info));
	}
	Ok(())
}

//==============================================================================
/// GL 렌더러와 판의 글. (기록에 남긴다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_renderer_text(context: &glow::Context) -> (String, String) {
	unsafe { (context.get_parameter_string(glow::RENDERER), context.get_parameter_string(glow::VERSION)) }
}

#[cfg(target_arch = "wasm32")]
mod web {
	use glow::HasContext;
	use wasm_bindgen::{JsCast, JsValue};

	/// 비교 깊이 거르기를 살피는 셰이더. (깊이 0 과 1 인 두 텍셀의 한가운데를 0.5 와 견준다. 거르면 0.5, 거르지 않으면 0 이나 1)
	const PROBE_VERTEX_SHADER: &str = "#version 300 es
void main() {
	gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
}
";
	const PROBE_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
uniform highp sampler2DShadow depthTexture;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(textureLod(depthTexture, vec3(0.5, 0.5, 0.5), 0.0));
}
";

	thread_local! {
		/// 24 비트 깊이의 비교 거르기를 그려 본 결과. (그려 보기 전이면 None, 페이지에 한 번만 그려 본다)
		static IS_DEPTH_FILTER_PROBED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처의 비교 읽기가 선형으로 걸러지는지. (처음에 한 번 그려 본다, 그려 보지 못하면 거르는 것으로 본다)
	//==============================================================================
	pub(super) fn is_depth_filter_probed() -> bool {
		IS_DEPTH_FILTER_PROBED.get().unwrap_or_else(|| {
			let is_filterable = probe_depth_filter().unwrap_or(true);
			IS_DEPTH_FILTER_PROBED.set(Some(is_filterable));
			is_filterable
		})
	}

	//==============================================================================
	/// 24 비트 깊이 텍스처의 비교 읽기가 선형으로 걸러지는지 그려 보기. (잠깐 짓는 1 화소 캔버스에서 한다, 부르는 쪽 컨텍스트의 상태는 건드리지 않는다, 짓지 못하면 None)
	//==============================================================================
	fn probe_depth_filter() -> Option<bool> {
		let canvas = web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into::<web_sys::HtmlCanvasElement>().ok()?;
		canvas.set_width(1);
		canvas.set_height(1);
		let context = canvas.get_context("webgl2").ok()??.dyn_into::<web_sys::WebGl2RenderingContext>().ok()?;
		let gl = glow::Context::from_webgl2_context(context.clone());
		let mut pixel = [0u8; 4];
		unsafe {
			let program = gl.create_program().ok()?;
			for (shader_type, source) in [(glow::VERTEX_SHADER, PROBE_VERTEX_SHADER), (glow::FRAGMENT_SHADER, PROBE_FRAGMENT_SHADER)] {
				let shader = gl.create_shader(shader_type).ok()?;
				gl.shader_source(shader, source);
				gl.compile_shader(shader);
				gl.attach_shader(program, shader);
			}
			gl.link_program(program);
			gl.use_program(Some(program));
			gl.bind_texture(glow::TEXTURE_2D, Some(gl.create_texture().ok()?));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, 2, 1, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(Some(&[0, 0, 0, 0, 255, 255, 255, 255])));
			for (parameter, value) in [
				(glow::TEXTURE_MIN_FILTER, glow::LINEAR),
				(glow::TEXTURE_MAG_FILTER, glow::LINEAR),
				(glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
				(glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
				(glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE),
				(glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL),
			] {
				gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
			}
			gl.draw_arrays(glow::TRIANGLES, 0, 3);
			gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixel)));
		}
		// 살피고 나면 컨텍스트를 바로 놓는다. (브라우저가 동시에 갖는 컨텍스트 수에 끝이 있다)
		if let Ok(Some(extension)) = context.get_extension("WEBGL_lose_context") {
			if let Some(lose_context) = js_sys::Reflect::get(&extension, &JsValue::from_str("loseContext")).ok().and_then(|value| value.dyn_into::<js_sys::Function>().ok()) {
				let _ = lose_context.call0(&extension);
			}
		}
		Some(pixel[0] > 32 && pixel[0] < 224)
	}
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
	use super::*;
	use crate::core::compressedtexture::CompressedTextureFormat;
	use crate::core::glcontext::GlContext;
	use crate::core::imagetexturecache::fake_gl;
	use std::num::NonZeroU32;

	//==============================================================================
	/// 손잡이가 번호로 오가고, 엔진 형식과 GL 내부 형식이 하나씩 짝이다.
	//==============================================================================
	#[test]
	fn handles_and_formats_round_trip() {
		let index = NonZeroU32::new(7).expect("번호");
		assert_eq!(TextureHandle::from_index(index).read_index(), index);
		assert_eq!(RenderTargetHandle::from_index(index), glow::NativeFramebuffer(index));
		for (format, internal_format) in INTERNAL_FORMAT_TABLE {
			assert_eq!(find_texture_format(internal_format), Some(format));
			assert_eq!(find_internal_format(format), Some(internal_format));
		}
		assert_eq!(find_texture_format(glow::R11F_G11F_B10F), None);
		assert_eq!(find_internal_format(TextureFormat::Compressed(CompressedTextureFormat::Bc7, ColorSpace::Gamma)), None);
	}

	//==============================================================================
	/// 아직 옮기지 않은 함수는 장치와 함수의 이름을 담은 오류로 끝난다. (트레이트 객체로도 같다)
	//==============================================================================
	#[test]
	fn missing_functions_end_with_clear_errors() {
		let gl = fake_gl::create_context();
		let device: &dyn GraphicsDevice = gl.read_opengl_device("시험");
		assert_eq!(device.get_name(), "opengl");
		let error = device.create_buffer(&BufferDescriptor { label: "시험", kind: BufferKind::Vertex, update: BufferUpdate::Never, byte_count: 4, initial_bytes: None }).expect_err("아직 없다");
		assert_eq!(error, "GraphicsDevice::create_buffer 는 'opengl' 장치에 아직 없습니다. 지금은 GlContext 의 GL 함수로 합니다.");
		let panic_payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| device.wait_idle())).expect_err("아직 없다");
		assert_eq!(panic_payload.downcast_ref::<String>().map(String::as_str), Some("GraphicsDevice::wait_idle 는 'opengl' 장치에 아직 없습니다. 지금은 GlContext 의 GL 함수로 합니다."));
	}

	//==============================================================================
	/// 컨텍스트를 잃은 동안 처음 물은 한도와 형식은 기억하지 않는다. (되살아난 뒤 다시 묻는다)
	//==============================================================================
	#[test]
	fn answers_while_lost_are_not_remembered() {
		let gl = fake_gl::create_context();
		GlContext::set_context_lost(true);
		assert_eq!(gl.get_limits(), &DeviceLimits::new_unknown());
		let _ = gl.read_format_support(TextureFormat::Rgba8Unorm);
		assert!(gl.read_opengl_device("시험").borrow_format_support_cache(read_context_loss().1).support_table.is_empty());
		GlContext::set_context_lost(false);
		// 가짜 GL 은 MAX_SAMPLES 에만 4 를 답한다.
		assert_eq!(gl.get_limits().maximum_sample_count, 4);
		assert_eq!(gl.read_format_support(TextureFormat::Rgba8Unorm).sample_counts, [2, 4]);
		assert_eq!(gl.read_opengl_device("시험").borrow_format_support_cache(read_context_loss().1).support_table.len(), 1);
		// 다시 잃으면 형식의 기억을 비운다. 한도는 처음 값 그대로다.
		GlContext::set_context_lost(true);
		assert!(gl.read_opengl_device("시험").borrow_format_support_cache(read_context_loss().1).support_table.is_empty());
		assert_eq!(gl.get_limits().maximum_sample_count, 4);
		GlContext::set_context_lost(false);
	}

	//==============================================================================
	/// 진짜 GL 에서 한도가 GL 의 값과 같고, 형식을 묻느라 묶은 것이 그대로 되돌아온다.
	//==============================================================================
	#[cfg(target_os = "macos")]
	#[test]
	fn answers_match_gl_and_keep_bindings() {
		let gl_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
		crate::core::glstatecache::attach(&gl_context);
		let gl: &GlContext = &gl_context;
		let raw = gl.read_opengl("raw");
		let limits = gl.get_limits().clone();
		println!("{:?}", limits);
		let read_raw = |parameter: u32| unsafe { raw.get_parameter_i32(parameter) } as u32;
		assert_eq!([limits.maximum_texture_size, limits.maximum_cube_size, limits.maximum_volume_size, limits.maximum_array_layers], [glow::MAX_TEXTURE_SIZE, glow::MAX_CUBE_MAP_TEXTURE_SIZE, glow::MAX_3D_TEXTURE_SIZE, glow::MAX_ARRAY_TEXTURE_LAYERS].map(read_raw));
		assert_eq!([limits.maximum_fragment_samplers, limits.maximum_vertex_samplers, limits.maximum_texture_units, limits.maximum_color_attachments], [glow::MAX_TEXTURE_IMAGE_UNITS, glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS, glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS, glow::MAX_COLOR_ATTACHMENTS].map(read_raw));
		assert_eq!([limits.maximum_vertex_attributes, limits.maximum_uniform_block_bytes, limits.uniform_offset_alignment, limits.maximum_sample_count], [glow::MAX_VERTEX_ATTRIBS, glow::MAX_UNIFORM_BLOCK_SIZE, glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT, glow::MAX_SAMPLES].map(read_raw));
		assert!(limits.maximum_texture_size >= 1024 && limits.has_timer);
		// 상태 캐시로 읽는 한도도 같은 값이다.
		assert_eq!(unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) } as u32, limits.maximum_texture_size);
		unsafe {
			let texture = gl.create_texture().expect("텍스처");
			let draw_framebuffer = gl.create_framebuffer().expect("그리기 판");
			let read_framebuffer = gl.create_framebuffer().expect("읽기 판");
			gl.active_texture(glow::TEXTURE3);
			gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(draw_framebuffer));
			gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(read_framebuffer));
			let format_list = INTERNAL_FORMAT_TABLE.iter().map(|(format, _)| *format).chain([CompressedTextureFormat::Bc1Rgb, CompressedTextureFormat::Bc5, CompressedTextureFormat::Astc4x4, CompressedTextureFormat::Rgba16Float].map(|format| TextureFormat::Compressed(format, ColorSpace::Gamma)));
			for format in format_list {
				let format_support = gl.read_format_support(format);
				println!("{:?} {:?}", format, format_support);
				assert_eq!(gl.read_format_support(format), format_support, "{:?} 두 번째 물음", format);
				assert_eq!(raw.get_parameter_texture(glow::TEXTURE_BINDING_2D), Some(texture), "{:?}", format);
				assert_eq!(raw.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), Some(draw_framebuffer), "{:?}", format);
				assert_eq!(raw.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), Some(read_framebuffer), "{:?}", format);
			}
			assert_eq!(raw.get_error(), glow::NO_ERROR);
			gl.bind_framebuffer(glow::FRAMEBUFFER, None);
			gl.delete_framebuffer(draw_framebuffer);
			gl.delete_framebuffer(read_framebuffer);
			gl.delete_texture(texture);
		}
		let half_float_support = gl.read_format_support(TextureFormat::Rgba16Float);
		assert!(half_float_support.is_render_target && half_float_support.is_filtered && half_float_support.sample_counts.iter().any(|sample_count| *sample_count >= 4));
		assert!(gl.read_format_support(TextureFormat::Depth24).is_compare_filtered);
		assert!(!gl.read_format_support(TextureFormat::R8Uint).is_filtered);
		// 색으로 푸는 형식이 없는 꼴은 색으로 읽지 못한다.
		assert!(!gl.read_format_support(TextureFormat::Compressed(CompressedTextureFormat::Bc5, ColorSpace::Linear)).is_sampled);
	}
}
