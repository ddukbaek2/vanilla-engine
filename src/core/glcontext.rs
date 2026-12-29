//==============================================================================
//! 엔진 GL 컨텍스트. (원본 Graphic.getWebGL2RenderingContext 가 주는 컨텍스트, 상태 함수를 가로챈 것)
//! - 원본은 컨텍스트 객체의 상태 함수를 가로채 게임이 직접 부른 GL 까지 상태 캐시가 기억한다. glow 의 HasContext 는 봉인된 트레이트라
//!   밖에서 구현할 수 없어, 이 형이 HasContext 의 메서드 모두를 같은 이름, 같은 꼴의 고유 메서드로 둔다.
//! - 안에 그래픽 장치 자리(DeviceSlot)와 상태 캐시를 든다. 장치는 OpenGL(GlDevice)이거나 끼운 장치(InstalledDevice, 네이티브만)다. 엔진은 Rc<GlContext> 로 나눠 들고, 오래 드는 쪽은 Weak<GlContext> 로 든다.
//!   앞단 함수마다 get_route 로 한 번 갈라진다. OpenGL 이면 장치를 바로 부르고 바뀐 묶음을 상태 캐시에 적는다. 끼운 장치면 GL 을 하나도 부르지 않고, 앞단(graphicsdevice/drawcontext.rs)이 기억했다가 GraphicsDevice 트레이트의 말로 넘긴다.
//!   glow 를 부르는 길은 read_opengl(없으면 멈춤), request_opengl(없으면 Err), find_opengl(없으면 None) 셋이다. 앞의 둘은 부르는 GL 함수의 이름을 받아, 끼운 장치에서 어느 함수가 되지 않는지와 대신 쓸 것을 말한다.
//! - 엔진은 텍스처와 샘플러를 create_device_texture 같은 앞단 함수로 짓고 쓰고 지운다. (장치를 부르고, 장치가 바꾼 묶음을 상태 캐시에 알린다) tex_image_2d 같은 GL 함수는 게임이 쓴다.
//!   버퍼와 정점 묶음(버텍스 어레이)도 create_device_buffer, create_device_vertex_input 같은 앞단 함수로 한다. buffer_data_u8_slice, vertex_attrib_pointer_f32 같은 GL 함수는 게임이 쓴다. (끼운 장치에서는 앞단이 장치의 버퍼와 정점 묶음으로 옮긴다)
//!   셰이더 프로그램도 create_device_program 같은 앞단 함수로 짓고 묻고 지운다. (ShaderProgram 과 ShaderWarmer 가 부른다) create_shader, link_program 같은 GL 함수는 게임이 쓴다.
//!   표면(렌더버퍼)과 렌더 판(프레임버퍼)도 create_device_surface, create_device_render_target 같은 앞단 함수로 짓고 고치고 지운다. 그리려고 판을 묶는 것은 아직 bind_framebuffer 다. 판의 복사와 읽기는 blit_device_target, copy_device_target_to_texture, read_device_target 이고, 멀티샘플 판을 통째로 푸는 것은 resolve_device_target 이다. framebuffer_texture_2d 같은 GL 함수로 판에 붙인 것을 바꾸면 장치가 그 판의 꼴을 잊고 다음부터 GL 에 묻는다.
//! - 기기의 한도와 형식은 get_limits, read_format_support 로 장치에 묻는다. 엔진은 GL 의 확장 이름과 MAX_ 값을 직접 묻지 않는다. (게임이 부르는 supported_extensions, get_parameter_i32 는 그대로 있다)
//! - 상태 함수(묶기, 켜고 끄기, 뷰포트, 가위, 섞기, 깊이, 면, 프로그램, 버텍스 어레이, 버퍼 묶기, 텍스처, 비우기 색, 픽셀 저장)는 이 파일에서 손으로 두어
//!   상태 캐시를 거쳐 부른다. 게임이 부르는 이름까지 펼쳐지도록 상태 함수마다 #[inline] 을 단다. (빼면 한 번에 2 ~ 3 ns 늦어진다) 원본 WebGL2 에 없는 데스크탑 전용 상태 함수(glEnablei, glViewportArrayv 같은 것)는 부른 뒤 상태 캐시가 그 값을 잊는다.
//! - 유니폼(uniform_4_f32, uniform_matrix_4_f32_slice 같은 것)은 이 파일의 유니폼 절에 모아 둔다. 상태 캐시와 상관없지만 OpenGL 이 아닌 장치도 받을 자리다. (GraphicsDevice::write_uniform)
//! - 비우기, 그리기, flush, finish 와 묻기 몇(get_uniform_location, get_error 같은 것), 정점을 GL 식으로 짓는 것과 텍스처의 성질(vertex_attrib_pointer_f32, tex_parameter_i32 같은 것)도 이 파일에 손으로 둔다. OpenGL 에서는 glow 를 그대로 부르고, 끼운 장치에서는 앞단으로 간다.
//! - 그 밖의 것(셰이더 짓기, 질의 같은 것)은 glcontext/generated.rs 에 기계로 지어 안의 glow::Context 를 그대로 부른다. (원본도 가로채지 않은 함수는 그대로다) 끼운 장치에서는 멈추거나 Err 다.
//! - 안의 glow::Context 를 꺼내는 공개 길은 없다. (Deref, AsRef 를 두지 않는다) 게임 도움 함수는 `&GlContext` 를 받는다.
//!   `&glow::Context` 를 받는 함수에는 넘기지 못해(컴파일 오류) 상태 캐시를 건너뛰는 길이 생기지 않는다. 엔진 안의 GL 초기화와 상태 캐시만 crate 안 길로 꺼낸다.
//! - `use glow::HasContext;` 는 없어도 된다. (있어도 고유 메서드가 골리고, GlContext 는 HasContext 를 구현하지 않는다)
//! - 엔진은 GL 을 넘기는 자리에서 상태 캐시를 스스로 잊지 않는다. (원본과 같음) 상태 캐시를 거치지 않은 호출은 VANILLA_GL_STATE_CHECK=1 로 돌려 찾는다.
//==============================================================================
use crate::core::glstatecache::{self, installed, GlDrawBufferList, GlStateCacheSlot, GlStatePart};
use crate::core::gpumemorytracker::{self, GpuMemoryKey, GpuMemoryKind};
use crate::core::graphic::{GlBuffer, GlFramebuffer, GlProgram, GlTexture, GlUniformLocation, GlVertexArray};
use crate::core::graphicsdevice::drawcontext::vertexmemory::BufferContent;
use crate::core::graphicsdevice::drawcontext::{InstalledDevice, TimeQueryTable};
use crate::core::graphicsdevice::gldevice::{self, GlDevice};
use crate::core::graphicsdevice::{BlitDescriptor, BufferDescriptor, BufferKind, DeviceLimits, FormatSupport, GraphicsDevice, IndexFormat, ProgramDescriptor, RenderTargetAttachment, RenderTargetDescriptor, ResolveDescriptor, SamplerDescriptor, SamplerHandle, SurfaceDescriptor, SurfaceHandle, TargetSignature, TextureDescriptor, TextureFormat, TextureRegion, TextureView, TimerHandle, UniformValue, VertexInputDescriptor};
use glow::HasContext;

mod generated;

thread_local! {
	/// 컨텍스트를 잃은 동안 참. (웹은 webglcontextlost 에서 서고 자원을 다시 지은 뒤 내려간다. 네이티브는 끼운 그래픽 장치를 잃을 때 서고 새것을 끼우면 내려간다. OpenGL 을 바로 부르는 데스크탑은 늘 거짓)
	static IS_CONTEXT_LOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
	/// 컨텍스트를 잃은 수. (OpenGL 을 바로 부르는 데스크탑은 늘 0)
	static CONTEXT_LOSS_COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

//==============================================================================
/// GPU 자원을 나눠 쓸 수 있는 컨텍스트를 가르는 값. (같으면 같은 컨텍스트이고 그 사이에 잃지 않았다)
//==============================================================================
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct GlContextIdentity {
	state_cache_serial: u64,
	loss_count: u32,
}

//==============================================================================
/// 컨텍스트를 잃었는지와 지금까지 잃은 수. (GL 자원을 지은 때의 수와 견줘, 되살아난 뒤 다시 지을지 gl 없이도 안다)
//==============================================================================
pub(crate) fn read_context_loss() -> (bool, u32) {
	(IS_CONTEXT_LOST.with(|is_context_lost| is_context_lost.get()), CONTEXT_LOSS_COUNT.with(|context_loss_count| context_loss_count.get()))
}

//==============================================================================
/// OpenGL 에만 있는 함수 대신 쓸 것. (끼운 장치에서 멈출 때의 글, 이름에 든 낱말로 고른다)
///
/// # 인자
/// - `function_name`: GL 함수의 이름.
//==============================================================================
fn describe_replacement(function_name: &str) -> &'static str {
	const MESH_REPLACEMENT: &str = "정점과 색인은 buffer_data_u8_slice 와 vertex_attrib_pointer_f32, vertex_attrib_pointer_i32 로 올리거나 Renderer3D::create_mesh 로 짓습니다. 속성은 f32 의 1 ~ 4 성분, u16 의 4 성분, 0 ~ 1 로 읽는 u8 의 4 성분을 나눗수 0 과 1 로 받습니다.";
	const REPLACEMENT_TABLE: [(&[&str], &str); 9] = [
		(&["framebuffer", "renderbuffer"], "그리는 판은 RenderTarget 으로 짓습니다."),
		(&["query"], "GPU 시간은 Graphic::begin_gpu_scope 와 Engine::read_frame_profile 로 잽니다."),
		(&["read_pixels"], "판의 내용은 RGBA 의 바이트나 실수로 읽습니다."),
		(&["vertex_attrib_4_"], "배열을 끈 속성의 고정 값은 vertex_attrib_4_f32 같은 실수 함수로 고릅니다."),
		(&["vertex"], MESH_REPLACEMENT),
		(&["tex", "sampler", "mipmap"], "텍스처는 Renderer3D::create_texture 와 Image 로 짓습니다."),
		(&["buffer"], MESH_REPLACEMENT),
		(&["shader", "program", "attrib_location", "uniform"], "셰이더는 ShaderProgram 으로 짓고, 유니폼은 f32 와 i32 와 u32 의 1 ~ 4 성분과 3 x 3, 4 x 4 행렬로 씁니다."),
		(&[""], "어느 장치에서나 도는 코드는 GlContext::is_opengl 로 갈라 부르지 않습니다."),
	];
	REPLACEMENT_TABLE.iter().find(|(word_list, _)| word_list.iter().any(|word| function_name.contains(word))).map_or("", |(_, replacement)| replacement)
}

//==============================================================================
/// 텍스처로 옮기거나 읽을 원본 판.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadSource {
	/// 지금 읽기에 묶인 판. (어느 판인지 묻지도, 다시 묶지도 않는다)
	Current,
	/// 판. (None 이면 화면, 엔진 화면 판이 있으면 그것이다)
	Target(Option<GlFramebuffer>),
	/// 창(캔버스). (엔진 화면 판이 있어도 창이다)
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	Canvas,
}

//==============================================================================
/// 엔진 GL 컨텍스트. (원본 WebGL2RenderingContext, Graphic::get_gl 이 준다, 상태 함수가 상태 캐시를 거친다)
/// - glow 의 HasContext 메서드 모두를 같은 이름, 같은 꼴로 둔다. 상태 함수(묶기, 켜고 끄기, 뷰포트, 가위, 섞기, 깊이, 면, 프로그램, 버텍스 어레이, 버퍼 묶기, 텍스처, 비우기 색, 픽셀 저장)는
///   상태 캐시를 거쳐 GL 을 부르고, 읽기(get_parameter_*, is_enabled)는 기억한 값으로 답한다. 그 밖의 함수는 안의 glow::Context 를 그대로 부른다.
/// - 게임 코드가 이것으로 상태를 바꾼 직후 같은 콜백 안에서 엔진 그리기를 이어 불러도 엔진이 바뀐 상태를 안다.
/// - 안의 glow::Context 는 꺼낼 수 없다. 게임의 도움 함수는 `gl: &GlContext` 를 받는다. (`&glow::Context` 를 받는 함수에는 넘기지 못한다)
///
/// # 예제
/// 가위로 왼쪽 위 칸만 비운 뒤 엔진 그리기 잇기
/// ```rust,no_run
/// use vanilla::{Colors, Graphic, Rect};
///
/// fn draw(graphic: &mut Graphic) {
/// 	let gl = graphic.get_gl();
/// 	unsafe {
/// 		gl.enable(glow::SCISSOR_TEST);
/// 		gl.scissor(0, 0, 64, 64);
/// 		gl.clear_color(0.0, 0.0, 0.0, 1.0);
/// 		gl.clear(glow::COLOR_BUFFER_BIT);
/// 		gl.disable(glow::SCISSOR_TEST);
/// 		assert!(!gl.is_enabled(glow::SCISSOR_TEST));
/// 	}
/// 	graphic.set_fill_color(Colors::WHITE);
/// 	graphic.draw_rect(Rect::create(8.0, 8.0, 32.0, 32.0));
/// }
/// ```
//==============================================================================
pub struct GlContext {
	device: DeviceSlot,
	state_cache: GlStateCacheSlot, // Graphic::new 가 걸기 전에는 비어 있다. (비어 있으면 기억 없이 GL 을 그대로 부른다)
}

//==============================================================================
/// 그래픽 장치 자리. (GlContext 가 드는 백엔드, 웹에는 OpenGL 갈래뿐이라 가르는 값도 없다)
//==============================================================================
enum DeviceSlot {
	/// OpenGL. (데스크탑 GL 3.3, 웹 WebGL2, 가상 호출 없이 glow 를 바로 부른다)
	OpenGl(GlDevice),
	/// 끼운 장치. (GL 식의 함수를 앞단이 받아 GraphicsDevice 의 말로 넘긴다)
	#[cfg(not(target_arch = "wasm32"))]
	Installed(Box<InstalledDevice>),
}

//==============================================================================
/// 앞단 함수가 갈 길. (웹에서는 늘 OpenGl 이라 끼운 장치의 갈래가 컴파일에서 사라진다)
//==============================================================================
enum DeviceRoute<'a> {
	/// OpenGL 장치를 바로 부르고, 바뀐 묶음을 상태 캐시에 적는다.
	OpenGl(&'a GlDevice),
	/// 끼운 장치의 트레이트를 부르고, GL 이 바꿨을 묶음을 앞단에 적는다.
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	Installed(&'a InstalledDevice),
}

impl GlContext {
	//==============================================================================
	/// 컨텍스트를 잃은 상태인지. (원본 WebGL2RenderingContext.isContextLost, 웹은 webglcontextlost 에서 참이 되고 엔진이 자원을 다시 지은 뒤 거짓이 된다)
	/// - 끼운 그래픽 장치(DirectX 12, Metal)로 도는 데스크탑도 같다. 드라이버를 새로 깔거나 GPU 가 재설정되어 장치를 잃으면 참이고, 엔진이 새 장치를 끼우면 거짓이다. OpenGL 로 도는 데스크탑은 늘 거짓이다.
	/// - 잃은 동안 셰이더를 짓거나 그리는 호출은 무시되므로 실패해도 셰이더 탓이 아니다.
	///
	/// # 돌려줌
	/// 잃은 동안 true.
	///
	/// # 예제
	/// 잃은 동안 게임이 하던 그리기 건너뛰기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn draw(graphic: &mut Graphic) {
	/// 	if graphic.get_gl().is_context_lost() {
	/// 		return;
	/// 	}
	/// 	graphic.reset_gl_state_cache();
	/// }
	/// ```
	//==============================================================================
	pub fn is_context_lost(&self) -> bool {
		IS_CONTEXT_LOST.with(|is_context_lost| is_context_lost.get())
	}

	//==============================================================================
	/// 컨텍스트를 잃었다고 적기. (웹 플랫폼과, 끼운 장치를 잃은 앞단과, 시험이 부른다)
	//==============================================================================
	pub(crate) fn set_context_lost(is_context_lost: bool) {
		IS_CONTEXT_LOST.with(|cell| cell.set(is_context_lost));
		if is_context_lost {
			CONTEXT_LOSS_COUNT.with(|context_loss_count| context_loss_count.set(context_loss_count.get() + 1));
			gpumemorytracker::forget_all();
			crate::core::compressedtexture::forget_two_channel_textures();
		}
	}

	//==============================================================================
	/// 컨텍스트를 가르는 값 읽기. (상태 캐시를 건 컨텍스트마다 다르고, 컨텍스트를 잃으면 바뀐다, 상태 캐시를 걸지 않았으면 None)
	//==============================================================================
	pub(crate) fn read_identity(&self) -> Option<GlContextIdentity> {
		let state_cache_serial = glstatecache::read_serial(self)?;
		Some(GlContextIdentity { state_cache_serial, loss_count: CONTEXT_LOSS_COUNT.with(|context_loss_count| context_loss_count.get()) })
	}

	//==============================================================================
	/// OpenGL 컨텍스트로 짓기. (상태 캐시는 아직 없다, Graphic::new 가 glstatecache::attach 로 건다)
	//==============================================================================
	pub(crate) fn new(context: glow::Context) -> GlContext {
		GlContext { device: DeviceSlot::OpenGl(GlDevice::new(context)), state_cache: GlStateCacheSlot::new() }
	}

	//==============================================================================
	/// 상태 캐시 자리. (glstatecache 만 쓴다)
	//==============================================================================
	#[inline]
	pub(crate) fn get_state_cache_slot(&self) -> &GlStateCacheSlot {
		&self.state_cache
	}

	//==============================================================================
	/// 장치를 끼워 짓기. (상태 캐시도 GL 의 처음 값으로 함께 건다, 지은 스레드에서만 쓴다)
	/// - Rc 로 주는 까닭은 GlStateCacheSlot 의 Send 가 그것에 기대서다.
	///
	/// # 인자
	/// - `device`: 끼울 장치.
	/// - `screen_size`: 화면의 가로와 세로. (픽셀, 뷰포트와 가위의 처음 값)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn new_installed(device: Box<dyn GraphicsDevice>, screen_size: [u32; 2]) -> std::rc::Rc<GlContext> {
		std::rc::Rc::new(GlContext { device: DeviceSlot::Installed(Box::new(InstalledDevice::new(device, screen_size))), state_cache: GlStateCacheSlot::new_initial(screen_size) })
	}

	//==============================================================================
	/// 컨텍스트를 잃을 수 있는지. (참이면 GPU 에 올린 것을 다시 올릴 길을 남겨 둔다, OpenGL 을 바로 부르는 데스크탑은 잃음을 알 길이 없어 거짓)
	//==============================================================================
	pub(crate) fn can_lose_context(&self) -> bool {
		cfg!(target_arch = "wasm32") || self.find_installed().is_some()
	}

	//==============================================================================
	/// 잃은 그래픽 장치 버리기. (새것을 짓기 앞에, 끼운 장치가 아니거나 잃지 않았으면 하는 일이 없다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn discard_lost_device(&self) {
		if let Some(installed_device) = self.find_installed() {
			installed_device.discard_lost_device();
		}
	}

	//==============================================================================
	/// 잃은 장치 자리에 새 장치 끼우기. (앞 장치의 자원은 모두 죽고, 상태는 GL 의 처음 값이 되고, 잃은 깃발이 내려간다)
	///
	/// # 인자
	/// - `device`: 새 장치.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn replace_installed_device(&self, device: Box<dyn GraphicsDevice>) {
		let screen_size = self.expect_installed().replace_device(device);
		glstatecache::set_initial(self, screen_size);
		GlContext::set_context_lost(false);
	}

	//==============================================================================
	/// GL 함수를 모두 부를 수 있는지. (지금 그래픽 장치가 OpenGL 인지)
	/// - 거짓이면 GL 식으로 텍스처와 판과 셰이더를 짓는 함수(tex_image_2d, framebuffer_texture_2d, create_shader 같은 것)와 OpenGL 에만 있는 함수가 까닭을 담아 멈추거나 Err 를 준다.
	///   상태 함수, 그리기, 비우기, 유니폼, 정점과 색인을 GL 식으로 짓는 함수(create_buffer, buffer_data_u8_slice, vertex_attrib_pointer_f32 같은 것), 묶인 텍스처의 성질(tex_parameter_i32, 밉 단계를 두고 지은 텍스처의 generate_mipmap)은 어느 장치에서나 된다.
	///
	/// # 돌려줌
	/// OpenGL(웹은 WebGL2)이면 true.
	///
	/// # 예제
	/// OpenGL 에서만 되는 확장 묻기를 가르기
	/// ```rust,no_run
	/// use vanilla::Graphic;
	///
	/// fn has_timer_extension(graphic: &Graphic) -> bool {
	/// 	let gl = graphic.get_gl();
	/// 	gl.is_opengl() && gl.supported_extensions().contains("GL_ARB_timer_query")
	/// }
	/// ```
	//==============================================================================
	pub fn is_opengl(&self) -> bool {
		self.find_installed().is_none()
	}

	//==============================================================================
	/// 앞단 함수가 갈 길.
	//==============================================================================
	#[inline]
	fn get_route(&self) -> DeviceRoute<'_> {
		match &self.device {
			DeviceSlot::OpenGl(device) => {
				DeviceRoute::OpenGl(device)
			}
			#[cfg(not(target_arch = "wasm32"))]
			DeviceSlot::Installed(installed_device) => {
				DeviceRoute::Installed(installed_device)
			}
		}
	}

	//==============================================================================
	/// 끼운 장치. (OpenGL 이면 None)
	//==============================================================================
	#[inline]
	pub(crate) fn find_installed(&self) -> Option<&InstalledDevice> {
		match self.get_route() {
			DeviceRoute::OpenGl(_) => {
				None
			}
			DeviceRoute::Installed(installed_device) => {
				Some(installed_device)
			}
		}
	}

	//==============================================================================
	/// 끼운 장치. (끼운 길에서만 부른다)
	//==============================================================================
	#[inline]
	pub(crate) fn expect_installed(&self) -> &InstalledDevice {
		self.find_installed().expect("끼운 그래픽 장치가 있는 길이다")
	}

	//==============================================================================
	/// OpenGL 장치의 glow 컨텍스트. (끼운 장치면 None, 상태 함수가 갈래를 나눌 때)
	//==============================================================================
	#[inline]
	pub(crate) fn find_opengl(&self) -> Option<&glow::Context> {
		self.find_opengl_device().map(|device| device.get_context())
	}

	//==============================================================================
	/// OpenGL 장치. (끼운 장치면 None)
	//==============================================================================
	#[inline]
	pub(crate) fn find_opengl_device(&self) -> Option<&GlDevice> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				Some(device)
			}
			DeviceRoute::Installed(_) => {
				None
			}
		}
	}

	//==============================================================================
	/// OpenGL 장치의 glow 컨텍스트 청하기. (Result 를 주는 GL 식 함수에서)
	///
	/// # 인자
	/// - `function_name`: 부르려는 GL 함수의 이름. (GlContext 의 메서드 이름)
	///
	/// # 돌려줌
	/// 안의 glow 컨텍스트. 끼운 장치면 그 함수가 되지 않는다는 글.
	//==============================================================================
	#[inline]
	pub(crate) fn request_opengl(&self, function_name: &str) -> Result<&glow::Context, String> {
		self.find_opengl().ok_or_else(|| self.describe_opengl_only(function_name, ""))
	}

	//==============================================================================
	/// OpenGL 장치의 glow 컨텍스트 읽기. (엔진 안의 GL 넘기기와 상태 캐시만 쓴다, 여기로 상태 함수를 부르면 상태 캐시를 건너뛴다)
	/// - 끼운 장치면 부른 함수의 이름을 담아 멈춘다. 안의 장치가 OpenGL 의 명시 길이라도 같다.
	///
	/// # 인자
	/// - `function_name`: 부르려는 GL 함수의 이름. (GlContext 의 메서드 이름)
	///
	/// # 돌려줌
	/// 안의 glow 컨텍스트.
	//==============================================================================
	#[inline]
	pub(crate) fn read_opengl(&self, function_name: &str) -> &glow::Context {
		self.read_opengl_device(function_name).get_context()
	}

	//==============================================================================
	/// OpenGL 장치 읽기. (GL 에만 있는 물음, 판 버리기와 저장소 잡기 같은 것을 부를 때)
	/// - 끼운 장치면 부른 함수의 이름을 담아 멈춘다.
	///
	/// # 인자
	/// - `function_name`: 부르려는 GL 함수의 이름. (GlContext 의 메서드 이름)
	///
	/// # 돌려줌
	/// OpenGL 장치.
	//==============================================================================
	#[inline]
	pub(crate) fn read_opengl_device(&self, function_name: &str) -> &GlDevice {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device
			}
			DeviceRoute::Installed(_) => {
				self.stop_opengl_only(function_name, "")
			}
		}
	}

	//==============================================================================
	/// OpenGL 에만 있는 함수에서 멈추기.
	///
	/// # 인자
	/// - `function_name`: GL 함수의 이름. (GlContext 의 메서드 이름)
	/// - `detail`: 함수 이름 뒤에 붙일 것. (받은 인자 가운데 되지 않는 것, 없으면 빈 글)
	//==============================================================================
	#[cold]
	#[track_caller]
	pub(crate) fn stop_opengl_only(&self, function_name: &str, detail: &str) -> ! {
		panic!("{}", self.describe_opengl_only(function_name, detail));
	}

	//==============================================================================
	/// OpenGL 에만 있는 함수라는 글. (장치의 이름과 대신 쓸 것)
	//==============================================================================
	#[cold]
	fn describe_opengl_only(&self, function_name: &str, detail: &str) -> String {
		let device_name = self.find_installed().map_or("opengl", |installed_device| installed_device.get_device().get_name());
		format!("GlContext::{}{} 는 OpenGL 장치에서만 됩니다. 지금 장치는 '{}' 입니다. {}", function_name, detail, device_name, describe_replacement(function_name))
	}

	//==============================================================================
	/// 장치의 한도와 기능. (처음 물을 때 한 번 읽는다, 컨텍스트를 잃은 동안 처음 물으면 모두 0 이고 없음)
	///
	/// # 돌려줌
	/// 한도와 기능.
	//==============================================================================
	#[inline]
	pub(crate) fn get_limits(&self) -> &DeviceLimits {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.get_limits()
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().get_limits()
			}
		}
	}

	//==============================================================================
	/// 형식 하나로 장치가 할 수 있는 일. (형식마다 처음 물을 때 한 번 읽는다)
	///
	/// # 인자
	/// - `format`: 물을 형식.
	///
	/// # 돌려줌
	/// 읽기, 거르기, 그리기, 섞기를 할 수 있는지와 받는 표본 수.
	//==============================================================================
	pub(crate) fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.read_format_support(format)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_format_support(format)
			}
		}
	}

	//==============================================================================
	/// OpenGL 장치의 glow 컨텍스트를 고쳐 쓰려고 읽기. (read_opengl 과 같다, glow 가 &mut self 를 받는 debug_message_callback 만 쓴다)
	///
	/// # 인자
	/// - `function_name`: 부르려는 GL 함수의 이름. (GlContext 의 메서드 이름)
	///
	/// # 돌려줌
	/// 안의 glow 컨텍스트.
	//==============================================================================
	#[inline]
	fn read_opengl_mut(&mut self, function_name: &str) -> &mut glow::Context {
		if self.find_installed().is_some() {
			self.stop_opengl_only(function_name, "");
		}
		match &mut self.device {
			DeviceSlot::OpenGl(device) => {
				device.get_context_mut()
			}
			#[cfg(not(target_arch = "wasm32"))]
			DeviceSlot::Installed(_) => {
				unreachable!("위에서 멈춘다")
			}
		}
	}

	//==============================================================================
	/// 이름 붙은 프레임 버퍼 만들기. (데스크탑 GL 의 glCreateFramebuffers, 지운 이름을 GL 이 다시 주면 상태 캐시가 그 이름의 기억을 잊는다)
	///
	/// # 돌려줌
	/// 새 프레임 버퍼. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_named_framebuffer(&self) -> Result<GlFramebuffer, String> {
		let framebuffer = unsafe { self.request_opengl("create_named_framebuffer")?.create_named_framebuffer() }?;
		glstatecache::forget(self, GlStatePart::Framebuffer(framebuffer));
		Ok(framebuffer)
	}

	//==============================================================================
	/// 이름 붙은 텍스처 만들기. (데스크탑 GL 의 glCreateTextures, 지운 이름을 GL 이 다시 주면 상태 캐시가 그 이름의 기억을 잊는다)
	///
	/// # 인자
	/// - `target`: 텍스처 대상. (TEXTURE_2D 같은 것)
	///
	/// # 돌려줌
	/// 새 텍스처. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_named_texture(&self, target: u32) -> Result<GlTexture, String> {
		let texture = unsafe { self.request_opengl("create_named_texture")?.create_named_texture(target) }?;
		glstatecache::forget(self, GlStatePart::Texture(texture));
		Ok(texture)
	}

	//==============================================================================
	/// 이름 붙은 버퍼 만들기. (데스크탑 GL 의 glCreateBuffers, 지운 이름을 GL 이 다시 주면 상태 캐시가 그 이름의 기억을 잊는다)
	///
	/// # 돌려줌
	/// 새 버퍼. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_named_buffer(&self) -> Result<GlBuffer, String> {
		let buffer = unsafe { self.request_opengl("create_named_buffer")?.create_named_buffer() }?;
		glstatecache::forget(self, GlStatePart::Buffer(buffer));
		Ok(buffer)
	}

	//==============================================================================
	/// 이름 붙은 버텍스 어레이 만들기. (데스크탑 GL 의 glCreateVertexArrays, 지운 이름을 GL 이 다시 주면 상태 캐시가 그 이름의 기억을 잊는다)
	///
	/// # 돌려줌
	/// 새 버텍스 어레이. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_named_vertex_array(&self) -> Result<GlVertexArray, String> {
		let vertex_array = unsafe { self.request_opengl("create_named_vertex_array")?.create_named_vertex_array() }?;
		glstatecache::forget(self, GlStatePart::VertexArray(vertex_array));
		Ok(vertex_array)
	}

	//==============================================================================
	/// 프로그램 바이너리 올리기. (GL ES 3 의 glProgramBinary, 링크 결과가 바뀌어 상태 캐시가 그 프로그램의 링크 결과를 잊는다)
	///
	/// # 인자
	/// - `program`: 올릴 프로그램.
	/// - `binary`: get_program_binary 로 받은 바이너리.
	//==============================================================================
	pub unsafe fn program_binary(&self, program: GlProgram, binary: &glow::ProgramBinary) {
		unsafe {
			self.read_opengl("program_binary").program_binary(program, binary);
		}
		glstatecache::forget(self, GlStatePart::Program(program));
	}

	//==============================================================================
	/// 픽셀 저장 설정을 참 거짓으로. (원본 pixelStorei 에 true, false 를 넘긴 것, glow 처럼 0 과 1 로 pixel_store_i32 를 거친다)
	///
	/// # 인자
	/// - `parameter`: 설정 이름. (UNPACK_FLIP_Y_WEBGL 같은 것)
	/// - `value`: 값.
	//==============================================================================
	#[inline]
	pub unsafe fn pixel_store_bool(&self, parameter: u32, value: bool) {
		unsafe { glstatecache::pixel_store_i32(self, parameter, value as i32) }
	}

	//==============================================================================
	/// 바깥에서 만든 프레임 버퍼 묶기. (웹 전용, glow 의 같은 이름, 상태 캐시가 프레임 버퍼 묶음을 잊는다)
	///
	/// # 인자
	/// - `target`: FRAMEBUFFER, DRAW_FRAMEBUFFER, READ_FRAMEBUFFER.
	/// - `framebuffer`: 묶을 WebGL 프레임 버퍼.
	//==============================================================================
	#[cfg(all(target_family = "wasm", not(target_os = "emscripten")))]
	pub unsafe fn bind_external_framebuffer(&self, target: u32, framebuffer: &web_sys::WebGlFramebuffer) {
		unsafe {
			self.read_opengl("bind_external_framebuffer").bind_external_framebuffer(target, framebuffer);
		}
		glstatecache::forget(self, GlStatePart::FramebufferBinding);
	}

	//==============================================================================
	/// 프레임 버퍼 만들기. (glow 의 같은 이름, 지운 이름을 GL 이 다시 주면 상태 캐시가 지운 기억에서 뺀다)
	///
	/// # 돌려줌
	/// 새 프레임 버퍼. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_framebuffer(&self) -> Result<GlFramebuffer, String> {
		unsafe { glstatecache::create_framebuffer(self) }
	}

	//==============================================================================
	/// 프레임 버퍼 묶기. (원본 bindFramebuffer)
	///
	/// # 인자
	/// - `target`: FRAMEBUFFER, DRAW_FRAMEBUFFER, READ_FRAMEBUFFER.
	/// - `framebuffer`: 묶을 프레임 버퍼. None 이면 기본 프레임 버퍼.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_framebuffer(&self, target: u32, framebuffer: Option<GlFramebuffer>) {
		unsafe { glstatecache::bind_framebuffer(self, target, framebuffer) }
	}

	//==============================================================================
	/// 프레임 버퍼 지우기. (원본 deleteFramebuffer, 묶인 것을 지우면 기본 프레임 버퍼로 돌아간다)
	///
	/// # 인자
	/// - `framebuffer`: 지울 프레임 버퍼.
	//==============================================================================
	pub unsafe fn delete_framebuffer(&self, framebuffer: GlFramebuffer) {
		unsafe { glstatecache::delete_framebuffer(self, framebuffer) }
	}

	//==============================================================================
	/// 뷰포트. (원본 viewport)
	///
	/// # 인자
	/// - `x`: 왼쪽. (픽셀, 왼쪽 아래가 원점)
	/// - `y`: 아래쪽. (픽셀)
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	//==============================================================================
	#[inline]
	pub unsafe fn viewport(&self, x: i32, y: i32, width: i32, height: i32) {
		unsafe { glstatecache::viewport(self, x, y, width, height) }
	}

	//==============================================================================
	/// 뷰포트 여럿. (데스크탑 GL 의 glViewportArrayv, 0 번을 바꾸면 상태 캐시가 뷰포트를 잊는다)
	///
	/// # 인자
	/// - `first`: 첫 뷰포트 번호.
	/// - `count`: 뷰포트 수.
	/// - `values`: 뷰포트마다 x, y, 너비, 높이.
	//==============================================================================
	pub unsafe fn viewport_f32_slice(&self, first: u32, count: i32, values: &[[f32; 4]]) {
		unsafe {
			self.read_opengl("viewport_f32_slice").viewport_f32_slice(first, count, values);
		}
		if first == 0 && count > 0 {
			glstatecache::forget(self, GlStatePart::Viewport);
		}
	}

	//==============================================================================
	/// 가위 상자. (원본 scissor)
	///
	/// # 인자
	/// - `x`: 왼쪽. (픽셀, 왼쪽 아래가 원점)
	/// - `y`: 아래쪽. (픽셀)
	/// - `width`: 너비. (픽셀)
	/// - `height`: 높이. (픽셀)
	//==============================================================================
	#[inline]
	pub unsafe fn scissor(&self, x: i32, y: i32, width: i32, height: i32) {
		unsafe { glstatecache::scissor(self, x, y, width, height) }
	}

	//==============================================================================
	/// 가위 상자 여럿. (데스크탑 GL 의 glScissorArrayv, 0 번을 바꾸면 상태 캐시가 가위 상자를 잊는다)
	///
	/// # 인자
	/// - `first`: 첫 가위 상자 번호.
	/// - `count`: 가위 상자 수.
	/// - `scissors`: 가위 상자마다 x, y, 너비, 높이.
	//==============================================================================
	pub unsafe fn scissor_slice(&self, first: u32, count: i32, scissors: &[[i32; 4]]) {
		unsafe {
			self.read_opengl("scissor_slice").scissor_slice(first, count, scissors);
		}
		if first == 0 && count > 0 {
			glstatecache::forget(self, GlStatePart::ScissorBox);
		}
	}

	//==============================================================================
	/// 기능 켜기. (원본 enable)
	///
	/// # 인자
	/// - `parameter`: 켤 기능. (BLEND, DEPTH_TEST, SCISSOR_TEST 같은 것)
	//==============================================================================
	#[inline]
	pub unsafe fn enable(&self, parameter: u32) {
		unsafe { glstatecache::enable(self, parameter) }
	}

	//==============================================================================
	/// 기능 끄기. (원본 disable)
	///
	/// # 인자
	/// - `parameter`: 끌 기능. (BLEND, DEPTH_TEST, SCISSOR_TEST 같은 것)
	//==============================================================================
	#[inline]
	pub unsafe fn disable(&self, parameter: u32) {
		unsafe { glstatecache::disable(self, parameter) }
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 기능 켜기. (데스크탑 GL 의 glEnablei, 상태 캐시가 그 기능을 잊는다)
	///
	/// # 인자
	/// - `parameter`: 켤 기능. (BLEND 같은 것)
	/// - `draw_buffer`: 그리기 버퍼 번호.
	//==============================================================================
	pub unsafe fn enable_draw_buffer(&self, parameter: u32, draw_buffer: u32) {
		unsafe {
			self.read_opengl("enable_draw_buffer").enable_draw_buffer(parameter, draw_buffer);
		}
		glstatecache::forget(self, GlStatePart::Capability(parameter));
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 기능 끄기. (데스크탑 GL 의 glDisablei, 상태 캐시가 그 기능을 잊는다)
	///
	/// # 인자
	/// - `parameter`: 끌 기능. (BLEND 같은 것)
	/// - `draw_buffer`: 그리기 버퍼 번호.
	//==============================================================================
	pub unsafe fn disable_draw_buffer(&self, parameter: u32, draw_buffer: u32) {
		unsafe {
			self.read_opengl("disable_draw_buffer").disable_draw_buffer(parameter, draw_buffer);
		}
		glstatecache::forget(self, GlStatePart::Capability(parameter));
	}

	//==============================================================================
	/// 기능이 켜졌는지. (원본 isEnabled, 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 물을 기능.
	///
	/// # 돌려줌
	/// 켜졌으면 true.
	//==============================================================================
	#[inline]
	pub unsafe fn is_enabled(&self, parameter: u32) -> bool {
		unsafe { glstatecache::is_enabled(self, parameter) }
	}

	//==============================================================================
	/// 비우기 색. (원본 clearColor)
	///
	/// # 인자
	/// - `red`: 빨강. (0 ~ 1)
	/// - `green`: 초록. (0 ~ 1)
	/// - `blue`: 파랑. (0 ~ 1)
	/// - `alpha`: 알파. (0 ~ 1)
	//==============================================================================
	#[inline]
	pub unsafe fn clear_color(&self, red: f32, green: f32, blue: f32, alpha: f32) {
		unsafe { glstatecache::clear_color(self, red, green, blue, alpha) }
	}

	//==============================================================================
	/// 색 쓰기 가림. (원본 colorMask)
	///
	/// # 인자
	/// - `red`: 빨강을 쓰는지.
	/// - `green`: 초록을 쓰는지.
	/// - `blue`: 파랑을 쓰는지.
	/// - `alpha`: 알파를 쓰는지.
	//==============================================================================
	#[inline]
	pub unsafe fn color_mask(&self, red: bool, green: bool, blue: bool, alpha: bool) {
		unsafe { glstatecache::color_mask(self, red, green, blue, alpha) }
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 색 쓰기 가림. (데스크탑 GL 의 glColorMaski, 상태 캐시가 색 쓰기 가림을 잊는다)
	///
	/// # 인자
	/// - `buffer`: 그리기 버퍼 번호.
	/// - `red`: 빨강을 쓰는지.
	/// - `green`: 초록을 쓰는지.
	/// - `blue`: 파랑을 쓰는지.
	/// - `alpha`: 알파를 쓰는지.
	//==============================================================================
	pub unsafe fn color_mask_draw_buffer(&self, buffer: u32, red: bool, green: bool, blue: bool, alpha: bool) {
		unsafe {
			self.read_opengl("color_mask_draw_buffer").color_mask_draw_buffer(buffer, red, green, blue, alpha);
		}
		glstatecache::forget(self, GlStatePart::ColorWriteMask);
	}

	//==============================================================================
	/// 섞기 인자. (원본 blendFunc)
	///
	/// # 인자
	/// - `src`: 소스 인자. (SRC_ALPHA 같은 것)
	/// - `dst`: 대상 인자. (ONE_MINUS_SRC_ALPHA 같은 것)
	//==============================================================================
	#[inline]
	pub unsafe fn blend_func(&self, src: u32, dst: u32) {
		unsafe { glstatecache::blend_func(self, src, dst) }
	}

	//==============================================================================
	/// 섞기 인자 따로. (원본 blendFuncSeparate)
	///
	/// # 인자
	/// - `src_rgb`: 색의 소스 인자.
	/// - `dst_rgb`: 색의 대상 인자.
	/// - `src_alpha`: 알파의 소스 인자.
	/// - `dst_alpha`: 알파의 대상 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn blend_func_separate(&self, src_rgb: u32, dst_rgb: u32, src_alpha: u32, dst_alpha: u32) {
		unsafe { glstatecache::blend_func_separate(self, src_rgb, dst_rgb, src_alpha, dst_alpha) }
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 섞기 인자. (데스크탑 GL 의 glBlendFunci, 상태 캐시가 섞기 인자를 잊는다)
	///
	/// # 인자
	/// - `draw_buffer`: 그리기 버퍼 번호.
	/// - `src`: 소스 인자.
	/// - `dst`: 대상 인자.
	//==============================================================================
	pub unsafe fn blend_func_draw_buffer(&self, draw_buffer: u32, src: u32, dst: u32) {
		unsafe {
			self.read_opengl("blend_func_draw_buffer").blend_func_draw_buffer(draw_buffer, src, dst);
		}
		glstatecache::forget(self, GlStatePart::BlendFactors);
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 섞기 인자 따로. (데스크탑 GL 의 glBlendFuncSeparatei, 상태 캐시가 섞기 인자를 잊는다)
	///
	/// # 인자
	/// - `draw_buffer`: 그리기 버퍼 번호.
	/// - `src_rgb`: 색의 소스 인자.
	/// - `dst_rgb`: 색의 대상 인자.
	/// - `src_alpha`: 알파의 소스 인자.
	/// - `dst_alpha`: 알파의 대상 인자.
	//==============================================================================
	pub unsafe fn blend_func_separate_draw_buffer(&self, draw_buffer: u32, src_rgb: u32, dst_rgb: u32, src_alpha: u32, dst_alpha: u32) {
		unsafe {
			self.read_opengl("blend_func_separate_draw_buffer").blend_func_separate_draw_buffer(draw_buffer, src_rgb, dst_rgb, src_alpha, dst_alpha);
		}
		glstatecache::forget(self, GlStatePart::BlendFactors);
	}

	//==============================================================================
	/// 섞기 식. (원본 blendEquation)
	///
	/// # 인자
	/// - `mode`: 섞기 식. (FUNC_ADD, FUNC_SUBTRACT, FUNC_REVERSE_SUBTRACT, MIN, MAX)
	//==============================================================================
	#[inline]
	pub unsafe fn blend_equation(&self, mode: u32) {
		unsafe { glstatecache::blend_equation(self, mode) }
	}

	//==============================================================================
	/// 섞기 식 따로. (원본 blendEquationSeparate)
	///
	/// # 인자
	/// - `mode_rgb`: 색의 섞기 식.
	/// - `mode_alpha`: 알파의 섞기 식.
	//==============================================================================
	#[inline]
	pub unsafe fn blend_equation_separate(&self, mode_rgb: u32, mode_alpha: u32) {
		unsafe { glstatecache::blend_equation_separate(self, mode_rgb, mode_alpha) }
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 섞기 식. (데스크탑 GL 의 glBlendEquationi, 상태 캐시가 섞기 식을 잊는다)
	///
	/// # 인자
	/// - `draw_buffer`: 그리기 버퍼 번호.
	/// - `mode`: 섞기 식.
	//==============================================================================
	pub unsafe fn blend_equation_draw_buffer(&self, draw_buffer: u32, mode: u32) {
		unsafe {
			self.read_opengl("blend_equation_draw_buffer").blend_equation_draw_buffer(draw_buffer, mode);
		}
		glstatecache::forget(self, GlStatePart::BlendEquations);
	}

	//==============================================================================
	/// 그리기 버퍼 하나의 섞기 식 따로. (데스크탑 GL 의 glBlendEquationSeparatei, 상태 캐시가 섞기 식을 잊는다)
	///
	/// # 인자
	/// - `buffer`: 그리기 버퍼 번호.
	/// - `mode_rgb`: 색의 섞기 식.
	/// - `mode_alpha`: 알파의 섞기 식.
	//==============================================================================
	pub unsafe fn blend_equation_separate_draw_buffer(&self, buffer: u32, mode_rgb: u32, mode_alpha: u32) {
		unsafe {
			self.read_opengl("blend_equation_separate_draw_buffer").blend_equation_separate_draw_buffer(buffer, mode_rgb, mode_alpha);
		}
		glstatecache::forget(self, GlStatePart::BlendEquations);
	}

	//==============================================================================
	/// 깊이 쓰기. (원본 depthMask)
	///
	/// # 인자
	/// - `value`: 깊이를 쓰는지.
	//==============================================================================
	#[inline]
	pub unsafe fn depth_mask(&self, value: bool) {
		unsafe { glstatecache::depth_mask(self, value) }
	}

	//==============================================================================
	/// 깊이 견주기. (원본 depthFunc)
	///
	/// # 인자
	/// - `func`: 견주기. (NEVER ~ ALWAYS)
	//==============================================================================
	#[inline]
	pub unsafe fn depth_func(&self, func: u32) {
		unsafe { glstatecache::depth_func(self, func) }
	}

	//==============================================================================
	/// 스텐실 견주기. (원본 stencilFunc, 앞면과 뒷면 모두)
	///
	/// # 인자
	/// - `func`: 견주기. (NEVER ~ ALWAYS)
	/// - `reference`: 기준값.
	/// - `mask`: 읽기 마스크.
	//==============================================================================
	#[inline]
	pub unsafe fn stencil_func(&self, func: u32, reference: i32, mask: u32) {
		unsafe { glstatecache::stencil_func(self, func, reference, mask) }
	}

	//==============================================================================
	/// 한 면의 스텐실 견주기. (원본 stencilFuncSeparate)
	///
	/// # 인자
	/// - `face`: FRONT, BACK, FRONT_AND_BACK.
	/// - `func`: 견주기. (NEVER ~ ALWAYS)
	/// - `reference`: 기준값.
	/// - `mask`: 읽기 마스크.
	//==============================================================================
	#[inline]
	pub unsafe fn stencil_func_separate(&self, face: u32, func: u32, reference: i32, mask: u32) {
		unsafe { glstatecache::stencil_func_separate(self, face, func, reference, mask) }
	}

	//==============================================================================
	/// 스텐실 쓰기 마스크. (원본 stencilMask, 앞면과 뒷면 모두)
	///
	/// # 인자
	/// - `mask`: 쓰기 마스크.
	//==============================================================================
	#[inline]
	pub unsafe fn stencil_mask(&self, mask: u32) {
		unsafe { glstatecache::stencil_mask(self, mask) }
	}

	//==============================================================================
	/// 한 면의 스텐실 쓰기 마스크. (원본 stencilMaskSeparate)
	///
	/// # 인자
	/// - `face`: FRONT, BACK, FRONT_AND_BACK.
	/// - `mask`: 쓰기 마스크.
	//==============================================================================
	#[inline]
	pub unsafe fn stencil_mask_separate(&self, face: u32, mask: u32) {
		unsafe { glstatecache::stencil_mask_separate(self, face, mask) }
	}

	//==============================================================================
	/// 스텐실 연산. (원본 stencilOp, 앞면과 뒷면 모두)
	///
	/// # 인자
	/// - `stencil_fail`: 스텐실에서 떨어졌을 때의 연산.
	/// - `depth_fail`: 깊이에서 떨어졌을 때의 연산.
	/// - `pass`: 통과했을 때의 연산.
	//==============================================================================
	#[inline]
	pub unsafe fn stencil_op(&self, stencil_fail: u32, depth_fail: u32, pass: u32) {
		unsafe { glstatecache::stencil_op(self, stencil_fail, depth_fail, pass) }
	}

	//==============================================================================
	/// 한 면의 스텐실 연산. (원본 stencilOpSeparate)
	///
	/// # 인자
	/// - `face`: FRONT, BACK, FRONT_AND_BACK.
	/// - `stencil_fail`: 스텐실에서 떨어졌을 때의 연산.
	/// - `depth_fail`: 깊이에서 떨어졌을 때의 연산.
	/// - `pass`: 통과했을 때의 연산.
	//==============================================================================
	#[inline]
	pub unsafe fn stencil_op_separate(&self, face: u32, stencil_fail: u32, depth_fail: u32, pass: u32) {
		unsafe { glstatecache::stencil_op_separate(self, face, stencil_fail, depth_fail, pass) }
	}

	//==============================================================================
	/// 앞면 감김 방향. (원본 frontFace)
	///
	/// # 인자
	/// - `value`: CW 나 CCW.
	//==============================================================================
	#[inline]
	pub unsafe fn front_face(&self, value: u32) {
		unsafe { glstatecache::front_face(self, value) }
	}

	//==============================================================================
	/// 가리는 면. (원본 cullFace)
	///
	/// # 인자
	/// - `value`: FRONT, BACK, FRONT_AND_BACK.
	//==============================================================================
	#[inline]
	pub unsafe fn cull_face(&self, value: u32) {
		unsafe { glstatecache::cull_face(self, value) }
	}

	//==============================================================================
	/// 프로그램 만들기. (glow 의 같은 이름, 지운 이름을 GL 이 다시 주면 상태 캐시가 그 이름의 링크 결과를 잊는다)
	///
	/// # 돌려줌
	/// 새 프로그램. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_program(&self) -> Result<GlProgram, String> {
		unsafe { glstatecache::create_program(self) }
	}

	//==============================================================================
	/// 프로그램 링크. (원본 linkProgram)
	///
	/// # 인자
	/// - `program`: 링크할 프로그램.
	//==============================================================================
	pub unsafe fn link_program(&self, program: GlProgram) {
		unsafe { glstatecache::link_program(self, program) }
	}

	//==============================================================================
	/// 링크 결과 묻기. (원본 getProgramParameter(LINK_STATUS), 상태 캐시가 보고 기억한다)
	///
	/// # 인자
	/// - `program`: 물을 프로그램.
	///
	/// # 돌려줌
	/// 링크에 성공했으면 true.
	//==============================================================================
	pub unsafe fn get_program_link_status(&self, program: GlProgram) -> bool {
		unsafe { glstatecache::get_program_link_status(self, program) }
	}

	//==============================================================================
	/// 프로그램 값 묻기. (원본 getProgramParameter, LINK_STATUS 는 상태 캐시가 보고 기억한다)
	/// - 웹의 COMPLETION_STATUS(KHR_parallel_shader_compile)는 불로 읽어 1 이나 0 으로 돌려준다. WebGL 은 그 값을 수가 아니라 불로 주는데 glow 의 get_program_parameter_i32 는 수만 읽어 늘 0 이 된다.
	///
	/// # 인자
	/// - `program`: 물을 프로그램.
	/// - `parameter`: 물을 값. (LINK_STATUS, ACTIVE_UNIFORMS, COMPLETION_STATUS 같은 것)
	///
	/// # 돌려줌
	/// 그 값.
	//==============================================================================
	pub unsafe fn get_program_parameter_i32(&self, program: GlProgram, parameter: u32) -> i32 {
		if parameter == glow::LINK_STATUS {
			return unsafe { glstatecache::get_program_link_status(self, program) } as i32;
		}
		// glow 의 웹 get_program_completion_status 는 확장을 켜지 않은 컨텍스트에서 멈추므로(panic) 확장이 있을 때만 그 길로 묻는다.
		#[cfg(target_arch = "wasm32")]
		if parameter == glow::COMPLETION_STATUS && self.read_opengl("supported_extensions").supported_extensions().contains("KHR_parallel_shader_compile") {
			return unsafe { self.read_opengl("get_program_completion_status").get_program_completion_status(program) } as i32;
		}
		unsafe { self.read_opengl("get_program_parameter_i32").get_program_parameter_i32(program, parameter) }
	}

	//==============================================================================
	/// 프로그램 쓰기. (원본 useProgram)
	///
	/// # 인자
	/// - `program`: 쓸 프로그램. None 이면 풀기.
	//==============================================================================
	#[inline]
	pub unsafe fn use_program(&self, program: Option<GlProgram>) {
		unsafe { glstatecache::use_program(self, program) }
	}

	//==============================================================================
	/// 프로그램 지우기. (원본 deleteProgram)
	///
	/// # 인자
	/// - `program`: 지울 프로그램.
	//==============================================================================
	pub unsafe fn delete_program(&self, program: GlProgram) {
		unsafe { glstatecache::delete_program(self, program) }
	}

	//==============================================================================
	/// 버텍스 어레이 만들기. (glow 의 같은 이름, 지운 이름을 GL 이 다시 주면 상태 캐시가 지운 기억에서 뺀다)
	///
	/// # 돌려줌
	/// 새 버텍스 어레이. 못 만들면 까닭.
	//==============================================================================
	pub unsafe fn create_vertex_array(&self) -> Result<GlVertexArray, String> {
		unsafe { glstatecache::create_vertex_array(self) }
	}

	//==============================================================================
	/// 버텍스 어레이 묶기. (원본 bindVertexArray)
	///
	/// # 인자
	/// - `vertex_array`: 묶을 버텍스 어레이. None 이면 풀기.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_vertex_array(&self, vertex_array: Option<GlVertexArray>) {
		unsafe { glstatecache::bind_vertex_array(self, vertex_array) }
	}

	//==============================================================================
	/// 버텍스 어레이 지우기. (원본 deleteVertexArray)
	///
	/// # 인자
	/// - `vertex_array`: 지울 버텍스 어레이.
	//==============================================================================
	pub unsafe fn delete_vertex_array(&self, vertex_array: GlVertexArray) {
		unsafe { glstatecache::delete_vertex_array(self, vertex_array) }
	}

	//==============================================================================
	/// 버퍼 만들기. (glow 의 같은 이름, 지운 이름을 GL 이 다시 주면 상태 캐시가 지운 기억과 처음 묶은 대상을 뺀다)
	///
	/// # 돌려줌
	/// 새 버퍼. 못 만들면 까닭.
	//==============================================================================
	#[track_caller]
	pub unsafe fn create_buffer(&self) -> Result<GlBuffer, String> {
		unsafe { glstatecache::create_buffer(self) }
	}

	//==============================================================================
	/// 버퍼 묶기. (원본 bindBuffer, 상태 캐시는 ARRAY_BUFFER 묶음을 기억해 엔진 2D 그리기가 제 정점 버퍼를 다시 묶을지 견준다)
	///
	/// # 인자
	/// - `target`: 묶을 대상. (ARRAY_BUFFER, ELEMENT_ARRAY_BUFFER 같은 것)
	/// - `buffer`: 묶을 버퍼. None 이면 풀기.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_buffer(&self, target: u32, buffer: Option<GlBuffer>) {
		unsafe { glstatecache::bind_buffer(self, target, buffer) }
	}
	//==============================================================================
	/// 버퍼를 번호 자리에 묶기. (원본 bindBufferBase, UNIFORM_BUFFER 면 상태 캐시가 그 번호의 버퍼를 기억하고, 같이 바뀌는 전역 묶음은 잊는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `index`: glow 의 같은 인자.
	/// - `buffer`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_buffer_base(&self, target: u32, index: u32, buffer: Option<glow::Buffer>) {
		if let (true, Some(_)) = (target == glow::UNIFORM_BUFFER, self.find_installed()) {
			installed::bind_uniform_block(self, index, buffer, None);
			return;
		}
		unsafe { self.read_opengl("bind_buffer_base").bind_buffer_base(target, index, buffer) }
		if target == glow::UNIFORM_BUFFER {
			glstatecache::note_uniform_block_bound(self, index, buffer, None);
		}
	}

	//==============================================================================
	/// 버퍼의 한 구간을 번호 자리에 묶기. (원본 bindBufferRange, UNIFORM_BUFFER 면 상태 캐시가 그 번호의 버퍼와 구간을 기억하고, 같이 바뀌는 전역 묶음은 잊는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `index`: glow 의 같은 인자.
	/// - `buffer`: glow 의 같은 인자.
	/// - `offset`: glow 의 같은 인자.
	/// - `size`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_buffer_range(&self, target: u32, index: u32, buffer: Option<glow::Buffer>, offset: i32, size: i32) {
		if let (true, Some(_)) = (target == glow::UNIFORM_BUFFER, self.find_installed()) {
			installed::bind_uniform_block(self, index, buffer, Some((offset, size)));
			return;
		}
		unsafe { self.read_opengl("bind_buffer_range").bind_buffer_range(target, index, buffer, offset, size) }
		if target == glow::UNIFORM_BUFFER {
			glstatecache::note_uniform_block_bound(self, index, buffer, Some((offset, size)));
		}
	}


	//==============================================================================
	/// 버퍼 지우기. (원본 deleteBuffer)
	///
	/// # 인자
	/// - `buffer`: 지울 버퍼.
	//==============================================================================
	pub unsafe fn delete_buffer(&self, buffer: GlBuffer) {
		unsafe { glstatecache::delete_buffer(self, buffer) }
	}

	//==============================================================================
	/// 텍스처 만들기. (glow 의 같은 이름, 지운 이름을 GL 이 다시 주면 상태 캐시가 지운 기억과 처음 묶은 대상을 뺀다)
	///
	/// # 돌려줌
	/// 새 텍스처. 못 만들면 까닭.
	//==============================================================================
	#[track_caller]
	pub unsafe fn create_texture(&self) -> Result<GlTexture, String> {
		unsafe { glstatecache::create_texture(self) }
	}

	//==============================================================================
	/// 활성 텍스처 유닛. (원본 activeTexture)
	///
	/// # 인자
	/// - `unit`: TEXTURE0 + 유닛 번호.
	//==============================================================================
	#[inline]
	pub unsafe fn active_texture(&self, unit: u32) {
		unsafe { glstatecache::active_texture(self, unit) }
	}

	//==============================================================================
	/// 텍스처 묶기. (원본 bindTexture, 활성 유닛에)
	///
	/// # 인자
	/// - `target`: TEXTURE_2D, TEXTURE_CUBE_MAP, TEXTURE_3D, TEXTURE_2D_ARRAY.
	/// - `texture`: 묶을 텍스처. None 이면 풀기.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_texture(&self, target: u32, texture: Option<GlTexture>) {
		unsafe { glstatecache::bind_texture(self, target, texture) }
	}

	//==============================================================================
	/// 유닛에 텍스처 바로 묶기. (데스크탑 GL 의 glBindTextureUnit, 상태 캐시가 그 유닛의 묶음을 잊는다)
	///
	/// # 인자
	/// - `unit`: 유닛 번호. (0 부터)
	/// - `texture`: 묶을 텍스처. None 이면 풀기.
	//==============================================================================
	pub unsafe fn bind_texture_unit(&self, unit: u32, texture: Option<GlTexture>) {
		unsafe {
			self.read_opengl("bind_texture_unit").bind_texture_unit(unit, texture);
		}
		glstatecache::forget(self, GlStatePart::TextureUnit(unit));
	}

	//==============================================================================
	/// 텍스처 지우기. (원본 deleteTexture, 묶인 것을 지우면 그 유닛에서 풀린다)
	///
	/// # 인자
	/// - `texture`: 지울 텍스처.
	//==============================================================================
	pub unsafe fn delete_texture(&self, texture: GlTexture) {
		unsafe { glstatecache::delete_texture(self, texture) }
	}

	//==============================================================================
	/// 픽셀 저장 설정. (원본 pixelStorei)
	///
	/// # 인자
	/// - `parameter`: 설정 이름. (UNPACK_ALIGNMENT, PACK_ALIGNMENT 같은 것)
	/// - `value`: 값.
	//==============================================================================
	#[inline]
	pub unsafe fn pixel_store_i32(&self, parameter: u32, value: i32) {
		unsafe { glstatecache::pixel_store_i32(self, parameter, value) }
	}

	//==============================================================================
	/// 정수 하나 읽기. (원본 getParameter, 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 읽을 값. (DEPTH_FUNC, ACTIVE_TEXTURE, MAX_TEXTURE_SIZE 같은 것)
	///
	/// # 돌려줌
	/// 그 값.
	//==============================================================================
	#[inline]
	pub unsafe fn get_parameter_i32(&self, parameter: u32) -> i32 {
		unsafe { glstatecache::get_parameter_i32(self, parameter) }
	}

	//==============================================================================
	/// 참 거짓 하나 읽기. (원본 getParameter, 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 읽을 값. (DEPTH_WRITEMASK 같은 것)
	///
	/// # 돌려줌
	/// 그 값.
	//==============================================================================
	#[inline]
	pub unsafe fn get_parameter_bool(&self, parameter: u32) -> bool {
		unsafe { glstatecache::get_parameter_bool(self, parameter) }
	}

	//==============================================================================
	/// 참 거짓 여럿 읽기. (원본 getParameter, COLOR_WRITEMASK 는 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 읽을 값.
	///
	/// # 돌려줌
	/// 그 값들.
	//==============================================================================
	#[inline]
	pub unsafe fn get_parameter_bool_array<const N: usize>(&self, parameter: u32) -> [bool; N] {
		unsafe { glstatecache::get_parameter_bool_array::<N>(self, parameter) }
	}

	//==============================================================================
	/// 정수 여럿 읽기. (원본 getParameter, VIEWPORT, SCISSOR_BOX, MAX_VIEWPORT_DIMS 는 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 읽을 값.
	/// - `out`: 값을 받을 자리.
	//==============================================================================
	#[inline]
	pub unsafe fn get_parameter_i32_slice(&self, parameter: u32, out: &mut [i32]) {
		unsafe { glstatecache::get_parameter_i32_slice(self, parameter, out) }
	}

	//==============================================================================
	/// 실수 여럿 읽기. (원본 getParameter, COLOR_CLEAR_VALUE 는 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 읽을 값.
	/// - `out`: 값을 받을 자리.
	//==============================================================================
	#[inline]
	pub unsafe fn get_parameter_f32_slice(&self, parameter: u32, out: &mut [f32]) {
		unsafe { glstatecache::get_parameter_f32_slice(self, parameter, out) }
	}

	//==============================================================================
	/// 묶인 프레임 버퍼 읽기. (원본 getParameter, FRAMEBUFFER_BINDING, DRAW_FRAMEBUFFER_BINDING, READ_FRAMEBUFFER_BINDING 은 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: 읽을 묶음.
	///
	/// # 돌려줌
	/// 묶인 프레임 버퍼. 기본 프레임 버퍼면 None.
	//==============================================================================
	pub unsafe fn get_parameter_framebuffer(&self, parameter: u32) -> Option<GlFramebuffer> {
		match parameter {
			glow::DRAW_FRAMEBUFFER_BINDING => crate::core::graphic::read_framebuffer_binding(self),
			glow::READ_FRAMEBUFFER_BINDING => glstatecache::read_reading_framebuffer(self, || unsafe { self.read_opengl("get_parameter_framebuffer").get_parameter_framebuffer(parameter) }),
			_ => unsafe { self.read_opengl("get_parameter_framebuffer").get_parameter_framebuffer(parameter) },
		}
	}

	//==============================================================================
	/// 화소 읽기. (원본 readPixels, 엔진 화면 판을 읽으면 그 영역을 먼저 풀어 읽는다)
	///
	/// # 인자
	/// - `x`: 읽을 영역의 왼쪽. (픽셀, 왼쪽 아래 원점)
	/// - `y`: 읽을 영역의 아래쪽. (픽셀, 왼쪽 아래 원점)
	/// - `width`: 읽을 영역의 너비. (픽셀)
	/// - `height`: 읽을 영역의 높이. (픽셀)
	/// - `format`: 화소 형식.
	/// - `gltype`: 화소 자료형.
	/// - `pixels`: 받을 자리.
	//==============================================================================
	pub unsafe fn read_pixels(&self, x: i32, y: i32, width: i32, height: i32, format: u32, gltype: u32, pixels: glow::PixelPackData) {
		if self.find_installed().is_some() {
			return self.read_installed_pixels([x, y, width, height], format, gltype, pixels);
		}
		unsafe { glstatecache::with_screen_read(self, x, y, width, height, || self.read_opengl("read_pixels").read_pixels(x, y, width, height, format, gltype, pixels)) }
	}

	//==============================================================================
	/// 읽기 프레임 버퍼에서 텍스처로 옮기기. (원본 copyTexImage2D, 엔진 화면 판을 읽으면 그 영역을 먼저 푼다)
	///
	/// # 인자
	/// - `target`: 텍스처 대상.
	/// - `level`: 밉 단계.
	/// - `internal_format`: 텍스처 형식.
	/// - `x`: 읽을 영역의 왼쪽. (픽셀, 왼쪽 아래 원점)
	/// - `y`: 읽을 영역의 아래쪽. (픽셀, 왼쪽 아래 원점)
	/// - `width`: 읽을 영역의 너비. (픽셀)
	/// - `height`: 읽을 영역의 높이. (픽셀)
	/// - `border`: 0.
	//==============================================================================
	pub unsafe fn copy_tex_image_2d(&self, target: u32, level: i32, internal_format: u32, x: i32, y: i32, width: i32, height: i32, border: i32) {
		unsafe { glstatecache::with_screen_read(self, x, y, width, height, || self.read_opengl("copy_tex_image_2d").copy_tex_image_2d(target, level, internal_format, x, y, width, height, border)) }
	}

	//==============================================================================
	/// 읽기 프레임 버퍼에서 텍스처 일부로 옮기기. (원본 copyTexSubImage2D, 엔진 화면 판을 읽으면 그 영역을 먼저 푼다)
	///
	/// # 인자
	/// - `target`: 텍스처 대상.
	/// - `level`: 밉 단계.
	/// - `x_offset`: 텍스처 안의 가로 자리.
	/// - `y_offset`: 텍스처 안의 세로 자리.
	/// - `x`: 읽을 영역의 왼쪽. (픽셀, 왼쪽 아래 원점)
	/// - `y`: 읽을 영역의 아래쪽. (픽셀, 왼쪽 아래 원점)
	/// - `width`: 읽을 영역의 너비. (픽셀)
	/// - `height`: 읽을 영역의 높이. (픽셀)
	//==============================================================================
	pub unsafe fn copy_tex_sub_image_2d(&self, target: u32, level: i32, x_offset: i32, y_offset: i32, x: i32, y: i32, width: i32, height: i32) {
		unsafe { glstatecache::with_screen_read(self, x, y, width, height, || self.read_opengl("copy_tex_sub_image_2d").copy_tex_sub_image_2d(target, level, x_offset, y_offset, x, y, width, height)) }
	}

	//==============================================================================
	/// 읽기 프레임 버퍼에서 3D 텍스처 한 층으로 옮기기. (원본 copyTexSubImage3D, 엔진 화면 판을 읽으면 그 영역을 먼저 푼다)
	///
	/// # 인자
	/// - `target`: 텍스처 대상.
	/// - `level`: 밉 단계.
	/// - `x_offset`: 텍스처 안의 가로 자리.
	/// - `y_offset`: 텍스처 안의 세로 자리.
	/// - `z_offset`: 텍스처 안의 층.
	/// - `x`: 읽을 영역의 왼쪽. (픽셀, 왼쪽 아래 원점)
	/// - `y`: 읽을 영역의 아래쪽. (픽셀, 왼쪽 아래 원점)
	/// - `width`: 읽을 영역의 너비. (픽셀)
	/// - `height`: 읽을 영역의 높이. (픽셀)
	//==============================================================================
	pub unsafe fn copy_tex_sub_image_3d(&self, target: u32, level: i32, x_offset: i32, y_offset: i32, z_offset: i32, x: i32, y: i32, width: i32, height: i32) {
		unsafe { glstatecache::with_screen_read(self, x, y, width, height, || self.read_opengl("copy_tex_sub_image_3d").copy_tex_sub_image_3d(target, level, x_offset, y_offset, z_offset, x, y, width, height)) }
	}

	//==============================================================================
	/// 프레임 버퍼 붙임 값 읽기. (원본 getFramebufferAttachmentParameter, 엔진 화면 판이 묶였으면 BACK, DEPTH, STENCIL 을 화면 판의 붙임으로 읽는다)
	///
	/// # 인자
	/// - `target`: 프레임 버퍼 대상.
	/// - `attachment`: 붙임.
	/// - `parameter`: 읽을 값.
	///
	/// # 돌려줌
	/// GL 이 돌려주는 값.
	//==============================================================================
	pub unsafe fn get_framebuffer_attachment_parameter_i32(&self, target: u32, attachment: u32, parameter: u32) -> i32 {
		let attachment = glstatecache::translate_screen_attachment(self, target, attachment);
		unsafe { self.read_opengl("get_framebuffer_attachment_parameter_i32").get_framebuffer_attachment_parameter_i32(target, attachment, parameter) }
	}

	//==============================================================================
	/// 프레임 버퍼 내용 버리기. (원본 invalidateFramebuffer, 엔진 화면 판이 묶였으면 기본 프레임 버퍼 붙임 이름을 화면 판의 붙임으로)
	///
	/// # 인자
	/// - `target`: 프레임 버퍼 대상.
	/// - `attachments`: 버릴 붙임.
	//==============================================================================
	pub unsafe fn invalidate_framebuffer(&self, target: u32, attachments: &[u32]) {
		let attachment_list: Vec<u32> = attachments.iter().map(|attachment| glstatecache::translate_screen_attachment(self, target, *attachment)).collect();
		// 끼운 장치에서는 하는 일이 없다. (버린 내용은 정해지지 않으니 남아 있어도 맞다, 장치는 패스를 닫을 때의 StoreAction 으로 버린다)
		if let Some(context) = self.find_opengl() {
			unsafe { context.invalidate_framebuffer(target, &attachment_list) }
		}
	}

	//==============================================================================
	/// 프레임 버퍼 일부 내용 버리기. (원본 invalidateSubFramebuffer, 엔진 화면 판이 묶였으면 기본 프레임 버퍼 붙임 이름을 화면 판의 붙임으로)
	///
	/// # 인자
	/// - `target`: 프레임 버퍼 대상.
	/// - `attachments`: 버릴 붙임.
	/// - `x`: 버릴 영역의 왼쪽. (픽셀, 왼쪽 아래 원점)
	/// - `y`: 버릴 영역의 아래쪽. (픽셀, 왼쪽 아래 원점)
	/// - `width`: 버릴 영역의 너비. (픽셀)
	/// - `height`: 버릴 영역의 높이. (픽셀)
	//==============================================================================
	pub unsafe fn invalidate_sub_framebuffer(&self, target: u32, attachments: &[u32], x: i32, y: i32, width: i32, height: i32) {
		let attachment_list: Vec<u32> = attachments.iter().map(|attachment| glstatecache::translate_screen_attachment(self, target, *attachment)).collect();
		// 끼운 장치에서는 하는 일이 없다. (버린 내용은 정해지지 않으니 남아 있어도 맞다, 장치는 패스를 닫을 때의 StoreAction 으로 버린다)
		if let Some(context) = self.find_opengl() {
			unsafe { context.invalidate_sub_framebuffer(target, &attachment_list, x, y, width, height) }
		}
	}

	//==============================================================================
	/// 읽을 색 버퍼 고르기. (원본 readBuffer, 엔진 화면 판이 읽기 묶음이면 BACK 을 COLOR_ATTACHMENT0 으로)
	///
	/// # 인자
	/// - `src`: 읽을 버퍼.
	//==============================================================================
	pub unsafe fn read_buffer(&self, src: u32) {
		let src = glstatecache::translate_screen_attachment(self, glow::READ_FRAMEBUFFER, src);
		let Some(context) = self.find_opengl() else {
			if let Some(attachment_index) = src.checked_sub(glow::COLOR_ATTACHMENT0).filter(|attachment_index| *attachment_index < self.get_limits().maximum_color_attachments) {
				self.expect_installed().get_draw_context().set_read_attachment(installed::read_read_target(self), attachment_index);
			}
			return;
		};
		unsafe { context.read_buffer(src) }
	}

	//==============================================================================
	/// 그릴 색 버퍼 고르기. (원본 drawBuffers, 그리기에 묶인 판의 성질이라 상태 캐시가 판마다 기억한다, 엔진 화면 판이 그리기 묶음이면 BACK 을 COLOR_ATTACHMENT0 으로)
	///
	/// # 인자
	/// - `buffers`: 그릴 버퍼 목록.
	//==============================================================================
	pub unsafe fn draw_buffers(&self, buffers: &[u32]) {
		let buffer_list: Vec<u32> = buffers.iter().map(|buffer| glstatecache::translate_screen_attachment(self, glow::DRAW_FRAMEBUFFER, *buffer)).collect();
		unsafe { glstatecache::draw_buffers(self, &buffer_list) }
	}

	//==============================================================================
	/// 그릴 색 버퍼 하나 고르기. (데스크탑 GL 의 glDrawBuffer, 상태 캐시가 그리기에 묶인 판의 그릴 색 버퍼를 잊는다)
	///
	/// # 인자
	/// - `buffer`: 그릴 버퍼. (COLOR_ATTACHMENT0 같은 것, NONE 이면 그리지 않는다)
	//==============================================================================
	pub unsafe fn draw_buffer(&self, buffer: u32) {
		unsafe {
			self.read_opengl("draw_buffer").draw_buffer(buffer);
		}
		glstatecache::note_draw_buffers(self, glstatecache::find_bound_framebuffer(self, glow::DRAW_FRAMEBUFFER), None);
	}

	//==============================================================================
	/// 이름으로 고른 판의 그릴 색 버퍼 하나 고르기. (데스크탑 GL 4.5 의 glNamedFramebufferDrawBuffer, 상태 캐시가 그 판의 그릴 색 버퍼를 잊는다)
	///
	/// # 인자
	/// - `framebuffer`: 판. (None 이면 창)
	/// - `draw_buffer`: 그릴 버퍼.
	//==============================================================================
	pub unsafe fn named_framebuffer_draw_buffer(&self, framebuffer: Option<glow::Framebuffer>, draw_buffer: u32) {
		unsafe {
			self.read_opengl("named_framebuffer_draw_buffer").named_framebuffer_draw_buffer(framebuffer, draw_buffer);
		}
		glstatecache::note_draw_buffers(self, Some(framebuffer), None);
	}

	//==============================================================================
	/// 이름으로 고른 판의 그릴 색 버퍼 고르기. (데스크탑 GL 4.5 의 glNamedFramebufferDrawBuffers, 상태 캐시가 그 판의 그릴 색 버퍼를 잊는다)
	///
	/// # 인자
	/// - `framebuffer`: 판. (None 이면 창)
	/// - `buffers`: 그릴 버퍼 목록.
	//==============================================================================
	pub unsafe fn named_framebuffer_draw_buffers(&self, framebuffer: Option<glow::Framebuffer>, buffers: &[u32]) {
		unsafe {
			self.read_opengl("named_framebuffer_draw_buffers").named_framebuffer_draw_buffers(framebuffer, buffers);
		}
		glstatecache::note_draw_buffers(self, Some(framebuffer), None);
	}

	//==============================================================================
	/// 쓰는 프로그램 읽기. (원본 getParameter(CURRENT_PROGRAM), 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: CURRENT_PROGRAM.
	///
	/// # 돌려줌
	/// 쓰는 프로그램. 없으면 None.
	//==============================================================================
	pub unsafe fn get_parameter_program(&self, parameter: u32) -> Option<GlProgram> {
		if parameter == glow::CURRENT_PROGRAM {
			return crate::core::graphic::read_program_binding(self);
		}
		unsafe { self.read_opengl("get_parameter_program").get_parameter_program(parameter) }
	}

	//==============================================================================
	/// 묶인 버텍스 어레이 읽기. (원본 getParameter(VERTEX_ARRAY_BINDING), 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: VERTEX_ARRAY_BINDING.
	///
	/// # 돌려줌
	/// 묶인 버텍스 어레이. 없으면 None.
	//==============================================================================
	pub unsafe fn get_parameter_vertex_array(&self, parameter: u32) -> Option<GlVertexArray> {
		if parameter == glow::VERTEX_ARRAY_BINDING {
			return crate::core::graphic::read_vertex_array_binding(self);
		}
		unsafe { self.read_opengl("get_parameter_vertex_array").get_parameter_vertex_array(parameter) }
	}

	//==============================================================================
	/// 활성 유닛에 묶인 텍스처 읽기. (원본 getParameter, TEXTURE_BINDING_2D 는 기억한 값으로 답한다)
	///
	/// # 인자
	/// - `parameter`: TEXTURE_BINDING_2D 같은 것.
	///
	/// # 돌려줌
	/// 묶인 텍스처. 없으면 None.
	//==============================================================================
	pub unsafe fn get_parameter_texture(&self, parameter: u32) -> Option<GlTexture> {
		if parameter == glow::TEXTURE_BINDING_2D {
			return crate::core::graphic::read_texture_binding(self);
		}
		if self.find_installed().is_some() {
			return match parameter {
				glow::TEXTURE_BINDING_CUBE_MAP => installed::read_texture_binding(self, glow::TEXTURE_CUBE_MAP),
				glow::TEXTURE_BINDING_3D => installed::read_texture_binding(self, glow::TEXTURE_3D),
				glow::TEXTURE_BINDING_2D_ARRAY => installed::read_texture_binding(self, glow::TEXTURE_2D_ARRAY),
				_ => self.stop_opengl_only("get_parameter_texture", &format!("(이름 0x{:X})", parameter)),
			};
		}
		unsafe { self.read_opengl("get_parameter_texture").get_parameter_texture(parameter) }
	}
}

//==============================================================================
// 텍스처와 샘플러의 앞단. (엔진이 부른다, 그래픽 장치로 하고 상태 캐시와 GPU 메모리 셈에 알린다)
// - OpenGL 장치는 활성 유닛에 텍스처를 묶고 일한다. 그 묶음을 상태 캐시에 알리므로 기억이 어긋나지 않는다. 앞의 묶음을 GL 에 묻지 않는다.
// - 짓거나 고친 뒤 그 텍스처가 묶여 있는지는 장치마다 다르다. 이어서 그릴 코드는 스스로 묶고, 앞의 묶음을 지켜야 하는 코드는 스스로 되돌린다.
// - 행 맞춤(UNPACK_ALIGNMENT)은 부르는 쪽이 pixel_store_i32 로 정한 값을 그대로 쓴다. 행의 바이트가 4 의 배수가 아닐 때만 장치가 1 로 바꾼다.
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 텍스처 짓기.
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처. (꼴, 형식, 크기, 밉 단계, 샘플러, 처음 바이트)
	///
	/// # 돌려줌
	/// 지은 텍스처. (다 쓰면 delete_device_texture) 짓지 못하면 까닭.
	//==============================================================================
	#[track_caller]
	pub(crate) fn create_device_texture(&self, descriptor: &TextureDescriptor) -> Result<GlTexture, String> {
		let texture = match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.create_texture(descriptor)?
			}
			DeviceRoute::Installed(installed_device) => {
				let texture = installed_device.get_device().create_texture(descriptor)?;
				installed_device.get_draw_context().note_texture_created(texture, descriptor);
				texture
			}
		};
		self.note_device_texture(texture, descriptor);
		Ok(texture)
	}

	//==============================================================================
	/// 텍스처의 한 네모에 바이트 쓰기.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `region`: 네모. (밉 단계, 층, 왼쪽 아래, 크기)
	/// - `format`: 바이트의 형식. (보통 텍스처의 형식, 반 정밀도 실수 텍스처에는 Rgba32Float 도 된다)
	/// - `bytes`: 바이트. (첫 행이 아래)
	/// - `row_byte_count`: 행 하나의 바이트. (압축 형식은 블록 한 줄)
	//==============================================================================
	pub(crate) fn write_device_texture(&self, texture: GlTexture, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.write_texture(texture, region, format, bytes, row_byte_count);
				self.note_opengl_upload(device, texture);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_texture_write(texture);
				installed_device.get_device().write_texture(texture, region, format, bytes, row_byte_count);
				installed::note_texture_used(self, texture);
			}
		}
	}

	//==============================================================================
	/// 텍스처에 붙은 샘플러 바꾸기. (거르기, 감싸기, 이방성, 견주기, 읽을 밉 단계)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `sampler`: 새 값.
	//==============================================================================
	pub(crate) fn set_device_texture_sampler(&self, texture: GlTexture, sampler: &SamplerDescriptor) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.set_texture_sampler(texture, sampler);
				self.note_opengl_upload(device, texture);
			}
			DeviceRoute::Installed(installed_device) => {
				let sampler = installed_device.get_draw_context().replace_engine_sampler(texture, sampler);
				installed::apply_texture_sampler(self, texture, &sampler);
			}
		}
	}

	//==============================================================================
	/// 0 단계로 나머지 밉 단계 짓기.
	///
	/// # 인자
	/// - `texture`: 텍스처. (지을 때 usage.is_mipmap_generated 를 준 것)
	//==============================================================================
	pub(crate) fn generate_device_texture_mipmap(&self, texture: GlTexture) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.generate_mipmap(texture);
				self.note_opengl_upload(device, texture);
				if gpumemorytracker::is_enabled() {
					gpumemorytracker::set_generated_mipmap(Some(texture), device.read_texture_target(texture));
				}
			}
			DeviceRoute::Installed(installed_device) => {
				// 단계가 하나면 지을 것이 없다. (GL 은 하는 일 없이 지나가고, Metal 은 받지 않는다)
				if installed_device.get_draw_context().read_texture_level_count(texture).0 > 1 {
					installed_device.prepare_command();
					installed_device.get_device().generate_mipmap(texture);
				}
				installed::note_texture_used(self, texture);
				if let (true, Some(shape_index)) = (gpumemorytracker::is_enabled(), installed_device.get_draw_context().find_texture_shape_index(texture)) {
					gpumemorytracker::set_generated_mipmap(Some(texture), glstatecache::read_shape_target(shape_index));
				}
			}
		}
	}

	//==============================================================================
	/// 텍스처 지우기. (묶여 있던 유닛은 빈다)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	//==============================================================================
	pub(crate) fn delete_device_texture(&self, texture: GlTexture) {
		gpumemorytracker::unregister(GpuMemoryKey::Texture(texture));
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_texture(texture);
				glstatecache::note_texture_deleted(self, texture);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_attachment_delete(&RenderTargetAttachment::new_plane(texture));
				installed_device.get_device().delete_texture(texture);
				installed_device.get_draw_context().note_texture_deleted(texture);
			}
		}
	}

	//==============================================================================
	/// 유닛에 따로 묶을 샘플러 짓기. (묶은 유닛에서는 텍스처에 붙은 샘플러를 이긴다)
	///
	/// # 인자
	/// - `sampler`: 샘플러의 값.
	///
	/// # 돌려줌
	/// 지은 샘플러. (다 쓰면 delete_device_sampler) 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn create_device_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let sampler_handle = GraphicsDevice::create_sampler(device, sampler)?;
				glstatecache::note_sampler_created(self, sampler_handle);
				Ok(sampler_handle)
			}
			DeviceRoute::Installed(installed_device) => {
				let sampler_handle = installed_device.get_device().create_sampler(sampler)?;
				installed_device.get_draw_context().note_sampler_created(sampler_handle);
				Ok(sampler_handle)
			}
		}
	}

	//==============================================================================
	/// 샘플러 지우기. (묶여 있던 유닛은 빈다)
	///
	/// # 인자
	/// - `sampler`: 샘플러.
	//==============================================================================
	pub(crate) fn delete_device_sampler(&self, sampler: SamplerHandle) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				GraphicsDevice::delete_sampler(device, sampler);
				glstatecache::note_sampler_deleted(self, sampler);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().delete_sampler(sampler);
				installed_device.get_draw_context().note_sampler_deleted(sampler);
			}
		}
	}

	//==============================================================================
	/// 지금 묶인 TEXTURE_2D 에 저장소와 바이트를 새로 정하기. (게임이 GL 로 짓고 묶은 텍스처, OpenGL 장치에만 있는 길)
	///
	/// # 인자
	/// - `descriptor`: 저장소와 바이트. (꼴은 2D 한 장, 샘플러는 읽을 단계의 끝만 본다)
	///
	/// # 돌려줌
	/// 바이트가 모자라거나 없는 형식이면 까닭.
	//==============================================================================
	pub(crate) fn define_bound_texture(&self, descriptor: &TextureDescriptor) -> Result<(), String> {
		let DeviceRoute::OpenGl(device) = self.get_route() else {
			return Err(self.describe_opengl_only("tex_image_2d", ""));
		};
		device.define_bound_texture(descriptor)?;
		if gpumemorytracker::is_enabled() {
			if let Some(texture) = self.read_tracked_texture(glow::TEXTURE_2D) {
				track_texture_levels(texture, descriptor);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 브라우저가 푼 ImageBitmap 으로 2D 텍스처 짓기. (웹의 OpenGL 장치에만 있는 길)
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처. (크기는 그림의 크기)
	/// - `image_bitmap`: 그림.
	///
	/// # 돌려줌
	/// 지은 텍스처. 짓지 못하면 까닭.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	#[track_caller]
	pub(crate) fn create_device_texture_from_image_bitmap(&self, descriptor: &TextureDescriptor, image_bitmap: &web_sys::ImageBitmap) -> Result<GlTexture, String> {
		let texture = self.read_opengl_device("create_device_texture_from_image_bitmap").create_texture_from_image_bitmap(descriptor, image_bitmap)?;
		self.note_device_texture(texture, descriptor);
		Ok(texture)
	}

	//==============================================================================
	/// 그림 요소로 2D 텍스처 짓기. (박힌 색 프로필은 바꾸지 않는다, 웹의 OpenGL 장치에만 있는 길)
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처. (크기는 그림의 크기)
	/// - `image_element`: 다 받은 그림 요소.
	///
	/// # 돌려줌
	/// 지은 텍스처. 짓지 못하면 까닭.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	#[track_caller]
	pub(crate) fn create_device_texture_from_image_element(&self, descriptor: &TextureDescriptor, image_element: &web_sys::HtmlImageElement) -> Result<GlTexture, String> {
		let texture = self.read_opengl_device("create_device_texture_from_image_element").create_texture_from_image_element(descriptor, image_element)?;
		self.note_device_texture(texture, descriptor);
		Ok(texture)
	}

	//==============================================================================
	/// ImageBitmap 의 줄 띠를 2D 텍스처의 같은 줄에 쓰기. (웹의 OpenGL 장치에만 있는 길)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `region`: 띠.
	/// - `format`: 텍스처의 형식.
	/// - `image_bitmap`: 그림.
	//==============================================================================
	#[cfg(target_arch = "wasm32")]
	pub(crate) fn write_device_texture_from_image_bitmap(&self, texture: GlTexture, region: &TextureRegion, format: TextureFormat, image_bitmap: &web_sys::ImageBitmap) {
		let device = self.read_opengl_device("write_device_texture_from_image_bitmap");
		device.write_texture_from_image_bitmap(texture, region, format, image_bitmap);
		self.note_opengl_upload(device, texture);
	}

	//==============================================================================
	/// 새로 지은 텍스처 알리기. (GPU 메모리 셈, 두 채널 기억, 상태 캐시)
	//==============================================================================
	#[track_caller]
	fn note_device_texture(&self, texture: GlTexture, descriptor: &TextureDescriptor) {
		glstatecache::note_texture_created(self, texture);
		if gpumemorytracker::is_enabled() {
			track_texture_levels(texture, descriptor);
		}
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				self.note_opengl_upload(device, texture);
			}
			DeviceRoute::Installed(_) => {
				installed::note_texture_used(self, texture);
			}
		}
	}

	//==============================================================================
	/// OpenGL 장치가 텍스처를 짓거나 고치며 바꾼 상태를 상태 캐시에 알리기. (활성 유닛의 묶음과 행 맞춤)
	//==============================================================================
	fn note_opengl_upload(&self, device: &GlDevice, texture: GlTexture) {
		glstatecache::note_texture_bound(self, device.read_texture_target(texture), Some(texture));
		if let Some(alignment) = device.take_changed_unpack_alignment() {
			glstatecache::note_pixel_store(self, glow::UNPACK_ALIGNMENT, alignment);
		}
	}
}

//==============================================================================
// 버퍼와 정점 묶음의 앞단. (엔진이 부른다, 그래픽 장치로 하고 상태 캐시와 GPU 메모리 셈에 알린다)
// - OpenGL 장치는 버퍼를 묶고 일한다. 그 묶음을 상태 캐시에 알리므로 기억이 어긋나지 않고, 이미 묶인 버퍼에 쓸 때는 다시 묶지 않는다.
// - 색인 버퍼를 짓거나 쓰거나 정점 묶음을 짓고 고친 뒤에 고른 정점 묶음은 정해지지 않는다. 이어서 그릴 코드는 set_device_vertex_input 으로 스스로 고른다.
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 버퍼 짓기.
	///
	/// # 인자
	/// - `descriptor`: 지을 버퍼. (종류, 고치는 잦기, 크기, 처음 바이트)
	///
	/// # 돌려줌
	/// 지은 버퍼. (다 쓰면 delete_device_buffer) 짓지 못하면 까닭.
	//==============================================================================
	#[track_caller]
	pub(crate) fn create_device_buffer(&self, descriptor: &BufferDescriptor) -> Result<GlBuffer, String> {
		let buffer = match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let buffer = device.create_buffer(descriptor)?;
				let target = device.read_buffer_target(buffer);
				glstatecache::note_buffer_created(self, buffer, Some(target));
				glstatecache::note_device_buffer_bound(self, target, buffer);
				buffer
			}
			DeviceRoute::Installed(installed_device) => {
				let buffer = installed_device.create_buffer(descriptor)?;
				glstatecache::note_buffer_created(self, buffer, None);
				installed::note_buffer_used(self, buffer, Some(descriptor.kind));
				buffer
			}
		};
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_bytes(GpuMemoryKey::Buffer(buffer), None, descriptor.byte_count as u64);
		}
		Ok(buffer)
	}

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기.
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	/// - `byte_offset`: 쓸 자리. (바이트, is_rest_discarded 면 0)
	/// - `bytes`: 바이트.
	/// - `is_rest_discarded`: 앞의 내용을 버리고 버퍼가 이 바이트만 담는지. (크기가 달라도 된다, GPU 가 읽는 중이면 새 저장소를 잡는다)
	//==============================================================================
	#[inline]
	pub(crate) fn write_device_buffer(&self, buffer: GlBuffer, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				if let Some(bound_target) = device.write_buffer_with(buffer, byte_offset, bytes, is_rest_discarded, |target| glstatecache::is_buffer_bound(self, target, Some(buffer))) {
					glstatecache::note_device_buffer_bound(self, bound_target, buffer);
				}
			}
			DeviceRoute::Installed(installed_device) => {
				let kind = installed_device.write_buffer(buffer, byte_offset, bytes, is_rest_discarded);
				installed::note_buffer_used(self, buffer, kind);
			}
		}
		if is_rest_discarded && gpumemorytracker::is_enabled() {
			gpumemorytracker::set_bytes(GpuMemoryKey::Buffer(buffer), None, bytes.len() as u64);
		}
	}

	//==============================================================================
	/// 버퍼의 모든 내용을 기다려 읽기. (GPU 를 기다린다)
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	///
	/// # 돌려줌
	/// 버퍼의 바이트.
	//==============================================================================
	pub(crate) fn read_device_buffer(&self, buffer: GlBuffer) -> Vec<u8> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let bytes = GraphicsDevice::read_buffer(device, buffer);
				glstatecache::note_device_buffer_bound(self, device.read_buffer_target(buffer), buffer);
				bytes
			}
			DeviceRoute::Installed(installed_device) => {
				let (bytes, kind) = installed_device.read_buffer(buffer);
				installed::note_buffer_used(self, buffer, kind);
				bytes
			}
		}
	}

	//==============================================================================
	/// 버퍼 지우기. (묶여 있던 자리는 빈다)
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	//==============================================================================
	pub(crate) fn delete_device_buffer(&self, buffer: GlBuffer) {
		gpumemorytracker::unregister(GpuMemoryKey::Buffer(buffer));
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_buffer(buffer);
				glstatecache::note_buffer_deleted(self, buffer);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.delete_buffer(buffer, installed::read_vertex_array(self));
				installed::note_buffer_deleted(self, buffer);
			}
		}
	}

	//==============================================================================
	/// 정점 묶음 짓기.
	///
	/// # 인자
	/// - `descriptor`: 지을 묶음. (속성, 칸마다의 걸음과 버퍼, 색인 버퍼. VertexInputBuilder 가 모아 준다)
	///
	/// # 돌려줌
	/// 지은 묶음. (다 쓰면 delete_device_vertex_input, 버퍼는 따로 지운다) 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn create_device_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<GlVertexArray, String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let vertex_input = device.create_vertex_input(descriptor)?;
				glstatecache::note_vertex_array_created(self, vertex_input);
				if !descriptor.layouts.is_empty() || descriptor.index.is_some() {
					glstatecache::note_vertex_array_edited(self, None);
				}
				Ok(vertex_input)
			}
			DeviceRoute::Installed(installed_device) => {
				let vertex_input = installed_device.create_vertex_input(descriptor)?;
				if !descriptor.layouts.is_empty() || descriptor.index.is_some() {
					installed::note_vertex_input_edited(self, None, descriptor.buffers.last().map(|(buffer, _)| *buffer));
				}
				Ok(vertex_input)
			}
		}
	}

	//==============================================================================
	/// 지은 정점 묶음에 칸과 속성 더하기.
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음.
	/// - `descriptor`: 더할 칸과 속성. (칸 번호는 이 안에서 0 부터 센다, 색인 버퍼는 보지 않는다)
	//==============================================================================
	pub(crate) fn add_device_vertex_attributes(&self, vertex_input: GlVertexArray, descriptor: &VertexInputDescriptor) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.add_vertex_attributes(vertex_input, descriptor);
				glstatecache::note_vertex_array_edited(self, Some(vertex_input));
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.add_vertex_attributes(vertex_input, descriptor);
				installed::note_vertex_input_edited(self, Some(vertex_input), descriptor.buffers.last().map(|(buffer, _)| *buffer));
			}
		}
	}

	//==============================================================================
	/// 정점 묶음의 색인 버퍼 바꾸기.
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음.
	/// - `index`: 색인 버퍼와 꼴. (None 이면 뺀다)
	//==============================================================================
	pub(crate) fn set_device_index_buffer(&self, vertex_input: GlVertexArray, index: Option<(GlBuffer, IndexFormat)>) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.set_index_buffer(vertex_input, index);
				glstatecache::note_vertex_array_bound(self, Some(vertex_input));
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.set_index_buffer(vertex_input, index);
				installed::note_vertex_input_edited(self, Some(vertex_input), None);
			}
		}
	}

	//==============================================================================
	/// 정점 묶음 지우기. (고른 것이면 풀린다)
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음.
	//==============================================================================
	pub(crate) fn delete_device_vertex_input(&self, vertex_input: GlVertexArray) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_vertex_input(vertex_input);
				glstatecache::note_vertex_array_deleted(self, vertex_input);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.delete_vertex_array(vertex_input);
				installed::note_vertex_input_deleted(self, vertex_input);
			}
		}
	}

	//==============================================================================
	/// 그릴 정점 묶음 고르기. (이미 고른 것이어도 다시 고른다, 건너뛸 코드는 glstatecache::is_vertex_array_bound 로 묻는다)
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음. (None 이면 푼다)
	//==============================================================================
	#[inline]
	pub(crate) fn set_device_vertex_input(&self, vertex_input: Option<GlVertexArray>) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.bind_vertex_input(vertex_input);
				glstatecache::note_vertex_array_bound(self, vertex_input);
			}
			DeviceRoute::Installed(_) => {
				installed::bind_vertex_array(self, vertex_input);
			}
		}
	}

	//==============================================================================
	/// 버퍼에서 읽지 않는 정점 속성의 고정 값.
	///
	/// # 인자
	/// - `location`: 속성 자리.
	/// - `value`: 모든 정점이 읽을 값.
	//==============================================================================
	pub(crate) fn set_device_constant_attribute(&self, location: u32, value: [f32; 4]) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.write_constant_attribute(location, value);
				glstatecache::note_constant_attribute(self, location, Some(value));
			}
			DeviceRoute::Installed(installed_device) => {
				if location < self.get_limits().maximum_vertex_attributes {
					installed_device.get_draw_context().set_constant_attribute(location, value);
				}
			}
		}
	}

	//==============================================================================
	/// 유니폼 블록의 버퍼 고르기.
	///
	/// # 인자
	/// - `block_binding`: 블록 번호.
	/// - `buffer`: 유니폼 버퍼.
	/// - `byte_range`: 시작 자리와 바이트 수. (None 이면 버퍼 전체, 시작 자리는 한도의 uniform_offset_alignment 의 배수)
	//==============================================================================
	#[inline]
	pub(crate) fn set_device_uniform_buffer(&self, block_binding: u32, buffer: GlBuffer, byte_range: Option<(usize, usize)>) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.bind_uniform_buffer(block_binding, buffer, byte_range);
				glstatecache::note_device_uniform_block_bound(self, block_binding, buffer, byte_range);
			}
			DeviceRoute::Installed(_) => {
				installed::bind_uniform_block(self, block_binding, Some(buffer), byte_range.map(|(byte_offset, byte_count)| (byte_offset as i32, byte_count as i32)));
			}
		}
	}

	//==============================================================================
	/// 지금 묶인 버텍스 어레이의 속성 하나를 버퍼에서 읽게 하기. (게임이 GL 식으로 짓고 묶은 버텍스 어레이)
	///
	/// # 인자
	/// - `location`: 속성 자리.
	/// - `buffer`: 빈틈없이 이어 담은 정점 버퍼.
	/// - `component_count`: 정점마다의 성분 수. (1 ~ 4)
	/// - `is_integer`: 실수(f32)가 아니라 셰이더가 정수로 읽는 u16 인지.
	//==============================================================================
	pub(crate) fn attach_bound_attribute(&self, location: u32, buffer: GlBuffer, component_count: i32, is_integer: bool) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.attach_bound_attribute(location, buffer, component_count, is_integer);
				glstatecache::note_device_buffer_bound(self, glow::ARRAY_BUFFER, buffer);
			}
			DeviceRoute::Installed(_) => {
				installed::note_buffer_used(self, buffer, Some(BufferKind::Vertex));
				installed::set_attribute_enabled(self, location, true);
				installed::set_attribute_source(self, "vertex_attrib_pointer_f32", location, (component_count, if is_integer { glow::UNSIGNED_SHORT } else { glow::FLOAT }), false, is_integer, 0, 0);
			}
		}
	}
}

//==============================================================================
// 표면과 렌더 판의 앞단. (엔진이 부른다, 그래픽 장치로 하고 상태 캐시와 GPU 메모리 셈에 알린다)
// - 판을 짓거나 면을 바꾸거나 살핀 뒤에 그리기에 묶인 판은 정해지지 않는다. (OpenGL 장치는 그 판을 그리기에 묶은 채 둔다) 앞의 판에 이어 그릴 코드는 먼저 읽어 둔 것을 bind_framebuffer 로 되돌려 묶는다.
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 표면 짓기. (멀티샘플 판과 셰이더가 읽지 않는 깊이 판)
	///
	/// # 인자
	/// - `descriptor`: 지을 표면. (형식, 크기, 표본 수)
	///
	/// # 돌려줌
	/// 지은 표면. (다 쓰면 delete_device_surface) 짓지 못하면 까닭.
	//==============================================================================
	#[track_caller]
	pub(crate) fn create_device_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		let surface = match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.create_surface(descriptor)?
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().create_surface(descriptor)?
			}
		};
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::register(GpuMemoryKey::Renderbuffer(surface), GpuMemoryKind::Renderbuffer);
			let [width, height] = descriptor.size.map(|length| (length as i32).max(0) as u64);
			let byte_count = width * height * gpumemorytracker::read_format_byte_count(gldevice::read_internal_format(descriptor.format), 0) * descriptor.sample_count.max(1) as u64;
			gpumemorytracker::set_bytes(GpuMemoryKey::Renderbuffer(surface), None, byte_count);
		}
		Ok(surface)
	}

	//==============================================================================
	/// 표면의 실제 표본 수. (기기가 청한 수보다 크게 지을 수 있다, 처음 물을 때 GPU 를 기다릴 수 있다)
	///
	/// # 인자
	/// - `surface`: 표면.
	///
	/// # 돌려줌
	/// 표본 수. (멀티샘플이 아니면 1)
	//==============================================================================
	pub(crate) fn read_device_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.read_surface_sample_count(surface)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_surface_sample_count(surface)
			}
		}
	}

	//==============================================================================
	/// 표면 지우기. (붙은 판을 먼저 지운다)
	///
	/// # 인자
	/// - `surface`: 표면.
	//==============================================================================
	pub(crate) fn delete_device_surface(&self, surface: SurfaceHandle) {
		gpumemorytracker::unregister(GpuMemoryKey::Renderbuffer(surface));
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_surface(surface);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_attachment_delete(&RenderTargetAttachment::Surface(surface));
				installed_device.get_device().delete_surface(surface);
			}
		}
	}

	//==============================================================================
	/// 렌더 판 짓기. (붙이기만 하고 기기가 그릴 수 있는 짝인지는 보지 않는다, check_device_render_target 으로 묻는다)
	///
	/// # 인자
	/// - `descriptor`: 지을 판. (색 판과 깊이 판)
	///
	/// # 돌려줌
	/// 지은 판. (다 쓰면 delete_device_render_target, 붙인 텍스처와 표면은 따로 지운다) 짓지 못하면 까닭.
	//==============================================================================
	pub(crate) fn create_device_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<GlFramebuffer, String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let (render_target, bound_target) = device.create_render_target_with(descriptor)?;
				glstatecache::note_framebuffer_created(self, render_target);
				if let Some(bound_target) = bound_target {
					glstatecache::note_framebuffer_bound(self, bound_target, Some(render_target));
				}
				glstatecache::note_draw_buffers(self, Some(Some(render_target)), GlDrawBufferList::new_enabled(descriptor.colors.len()));
				Ok(render_target)
			}
			DeviceRoute::Installed(installed_device) => {
				let render_target = installed_device.get_device().create_render_target(descriptor)?;
				installed_device.get_draw_context().note_target_created(render_target, descriptor);
				installed::note_render_target_created(self, render_target, descriptor.colors.len(), gldevice::read_creation_binding(descriptor));
				Ok(render_target)
			}
		}
	}

	//==============================================================================
	/// 기기가 그 판에 그릴 수 있는지. (GPU 를 기다릴 수 있다, 물러설 길이 있는 쪽이 지은 뒤 한 번만 묻는다)
	///
	/// # 인자
	/// - `render_target`: 판.
	///
	/// # 돌려줌
	/// 그릴 수 없으면 까닭. (판은 부르는 쪽이 지운다)
	//==============================================================================
	pub(crate) fn check_device_render_target(&self, render_target: GlFramebuffer) -> Result<(), String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let result = device.check_render_target_with(render_target, glstatecache::is_draw_framebuffer_bound(self, render_target));
				glstatecache::note_framebuffer_bound(self, glow::DRAW_FRAMEBUFFER, Some(render_target));
				result
			}
			DeviceRoute::Installed(installed_device) => {
				let result = installed_device.get_device().check_render_target(render_target);
				installed::bind_framebuffer(self, glow::DRAW_FRAMEBUFFER, Some(render_target));
				result
			}
		}
	}

	//==============================================================================
	/// 색 판에 붙은 텍스처의 단계와 면 바꾸기. (이미 그리기에 묶인 판이면 다시 묶지 않는다)
	///
	/// # 인자
	/// - `render_target`: 판.
	/// - `attachment_index`: 색 판 번호.
	/// - `view`: 붙일 텍스처의 한 장. (None 이면 뗀다)
	//==============================================================================
	pub(crate) fn set_device_render_target_view(&self, render_target: GlFramebuffer, attachment_index: usize, view: Option<&TextureView>) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let is_bound = glstatecache::is_draw_framebuffer_bound(self, render_target);
				device.set_render_target_view_with(render_target, attachment_index, view, is_bound);
				if !is_bound {
					glstatecache::note_framebuffer_bound(self, glow::DRAW_FRAMEBUFFER, Some(render_target));
				}
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_target_change(render_target);
				installed_device.get_device().set_render_target_view(render_target, attachment_index, view);
				installed_device.get_draw_context().note_target_view_changed(render_target, attachment_index, view);
				installed::bind_framebuffer(self, glow::DRAW_FRAMEBUFFER, Some(render_target));
			}
		}
	}

	//==============================================================================
	/// 판의 꼴. (형식과 표본 수, 장치가 지은 판은 기억으로 답하고, 창은 처음 한 번, 게임이 GL 로 지은 판은 부를 때마다 GPU 를 기다릴 수 있다)
	///
	/// # 인자
	/// - `render_target`: 판. (None 이면 화면, 엔진 화면 판이 있으면 그것이다)
	///
	/// # 돌려줌
	/// 판의 꼴.
	//==============================================================================
	pub(crate) fn read_device_target_signature(&self, render_target: Option<GlFramebuffer>) -> TargetSignature {
		let render_target = render_target.or_else(|| glstatecache::read_screen_framebuffer(self));
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.read_target_signature(render_target)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_target_signature(render_target)
			}
		}
	}

	//==============================================================================
	/// 창(캔버스)의 꼴. (엔진 화면 판이 있어도 창의 것이다, 처음 한 번만 GPU 를 기다릴 수 있다)
	///
	/// # 돌려줌
	/// 창의 꼴.
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn read_canvas_signature(&self) -> TargetSignature {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.read_target_signature(None)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_target_signature(None)
			}
		}
	}

	//==============================================================================
	/// 지금 그리는 판의 첫 색 판을 떠 올 텍스처의 형식. (장치가 지은 판은 기억으로 답한다)
	/// - 창과 게임이 GL 로 지은 판은 GL 에 둘만 묻고, 엔진의 표에 없는 형식이면 실수인지와 알파가 있는지로 가장 가까운 형식을 준다.
	///
	/// # 인자
	/// - `render_target`: 지금 그리기에 묶인 판. (None 이면 화면, 엔진 화면 판이 있으면 그것이다)
	///
	/// # 돌려줌
	/// 형식.
	//==============================================================================
	pub(crate) fn read_current_color_format(&self, render_target: Option<GlFramebuffer>) -> TextureFormat {
		let render_target = render_target.or_else(|| glstatecache::read_screen_framebuffer(self));
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				render_target.and_then(|render_target| device.find_target_signature(render_target)).and_then(|signature| signature.colors[0]).unwrap_or_else(|| device.read_bound_color_format(render_target.is_none()))
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_target_signature(render_target).colors[0].unwrap_or(TextureFormat::Rgba8Unorm)
			}
		}
	}

	//==============================================================================
	/// 지금 그리는 판의 표본 수. (장치가 지은 판은 기억으로 답하고, 창과 게임이 GL 로 지은 판은 GL 에 하나만 묻는다)
	///
	/// # 인자
	/// - `render_target`: 지금 그리기에 묶인 판. (None 이면 화면, 엔진 화면 판이 있으면 그것이다)
	///
	/// # 돌려줌
	/// 표본 수. (멀티샘플이 아니면 1)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn read_current_sample_count(&self, render_target: Option<GlFramebuffer>) -> u8 {
		let render_target = render_target.or_else(|| glstatecache::read_screen_framebuffer(self));
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				render_target.and_then(|render_target| device.find_target_signature(render_target)).map_or_else(|| device.read_bound_sample_count(), |signature| signature.sample_count)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_target_signature(render_target).sample_count
			}
		}
	}

	//==============================================================================
	/// 렌더 판 지우기. (묶여 있던 자리는 진짜 기본 프레임버퍼가 된다)
	///
	/// # 인자
	/// - `render_target`: 판.
	//==============================================================================
	#[inline]
	pub(crate) fn delete_device_render_target(&self, render_target: GlFramebuffer) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_render_target(render_target);
				glstatecache::note_framebuffer_deleted(self, render_target);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_target_change(render_target);
				installed_device.get_device().delete_render_target(render_target);
				installed_device.get_draw_context().note_target_deleted(render_target);
				installed::note_render_target_deleted(self, render_target);
			}
		}
	}

	//==============================================================================
	/// 게임이 GL 로 판에 붙인 것을 바꿨을 때 장치가 기억한 그 판의 꼴 지우기. (어느 판이 묶였는지 모르면 모든 판의 기억을 지운다, GL 에 묻지 않는다)
	///
	/// # 인자
	/// - `target`: 판을 묶은 대상.
	//==============================================================================
	fn forget_bound_target_signature(&self, target: u32) {
		match glstatecache::find_bound_framebuffer(self, target) {
			Some(Some(framebuffer)) => {
				self.read_opengl_device("framebuffer_texture").forget_target_signature(Some(framebuffer));
			}
			Some(None) => {
			}
			None => {
				self.read_opengl_device("framebuffer_texture").forget_target_signature(None);
			}
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `renderbuffer_target`: glow 의 같은 인자.
	/// - `renderbuffer`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn framebuffer_renderbuffer(&self, target: u32, attachment: u32, renderbuffer_target: u32, renderbuffer: Option<glow::Renderbuffer>) {
		unsafe {
			self.read_opengl("framebuffer_renderbuffer").framebuffer_renderbuffer(target, attachment, renderbuffer_target, renderbuffer);
		}
		self.forget_bound_target_signature(target);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn framebuffer_texture(&self, target: u32, attachment: u32, texture: Option<glow::Texture>, level: i32) {
		unsafe {
			self.read_opengl("framebuffer_texture").framebuffer_texture(target, attachment, texture, level);
		}
		self.forget_bound_target_signature(target);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture_target`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn framebuffer_texture_2d(&self, target: u32, attachment: u32, texture_target: u32, texture: Option<glow::Texture>, level: i32) {
		unsafe {
			self.read_opengl("framebuffer_texture_2d").framebuffer_texture_2d(target, attachment, texture_target, texture, level);
		}
		self.forget_bound_target_signature(target);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture_target`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `samples`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn framebuffer_texture_2d_multisample(&self, target: u32, attachment: u32, texture_target: u32, texture: Option<glow::Texture>, level: i32, samples: i32) {
		unsafe {
			self.read_opengl("framebuffer_texture_2d_multisample").framebuffer_texture_2d_multisample(target, attachment, texture_target, texture, level, samples);
		}
		self.forget_bound_target_signature(target);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture_target`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `layer`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn framebuffer_texture_3d(&self, target: u32, attachment: u32, texture_target: u32, texture: Option<glow::Texture>, level: i32, layer: i32) {
		unsafe {
			self.read_opengl("framebuffer_texture_3d").framebuffer_texture_3d(target, attachment, texture_target, texture, level, layer);
		}
		self.forget_bound_target_signature(target);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `layer`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn framebuffer_texture_layer(&self, target: u32, attachment: u32, texture: Option<glow::Texture>, level: i32, layer: i32) {
		unsafe {
			self.read_opengl("framebuffer_texture_layer").framebuffer_texture_layer(target, attachment, texture, level, layer);
		}
		self.forget_bound_target_signature(target);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `framebuffer`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `renderbuffer_target`: glow 의 같은 인자.
	/// - `renderbuffer`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn named_framebuffer_renderbuffer(&self, framebuffer: Option<glow::Framebuffer>, attachment: u32, renderbuffer_target: u32, renderbuffer: Option<glow::Renderbuffer>) {
		unsafe {
			self.read_opengl("named_framebuffer_renderbuffer").named_framebuffer_renderbuffer(framebuffer, attachment, renderbuffer_target, renderbuffer);
		}
		self.read_opengl_device("named_framebuffer_renderbuffer").forget_target_signature(framebuffer);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `framebuffer`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn named_framebuffer_texture(&self, framebuffer: Option<glow::Framebuffer>, attachment: u32, texture: Option<glow::Texture>, level: i32) {
		unsafe {
			self.read_opengl("named_framebuffer_texture").named_framebuffer_texture(framebuffer, attachment, texture, level);
		}
		self.read_opengl_device("named_framebuffer_texture").forget_target_signature(framebuffer);
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `framebuffer`: glow 의 같은 인자.
	/// - `attachment`: glow 의 같은 인자.
	/// - `texture`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `layer`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn named_framebuffer_texture_layer(&self, framebuffer: Option<glow::Framebuffer>, attachment: u32, texture: Option<glow::Texture>, level: i32, layer: i32) {
		unsafe {
			self.read_opengl("named_framebuffer_texture_layer").named_framebuffer_texture_layer(framebuffer, attachment, texture, level, layer);
		}
		self.read_opengl_device("named_framebuffer_texture_layer").forget_target_signature(framebuffer);
	}
}

//==============================================================================
// 판의 복사와 읽기의 앞단. (엔진이 부른다, 그래픽 장치로 하고 상태 캐시에 알린다)
// - 원본은 읽기에, 옮길 대상은 그리기에 묶는다. 이미 묶인 판은 다시 묶지 않고, 끝나도 앞의 판으로 되돌리지 않는다. 이어서 그릴 코드는 스스로 bind_framebuffer 로 묶는다.
// - 장치의 뜻으로는 가위에 걸리지 않는다. OpenGL 의 판에서 판으로 옮기기(blit)만 가위에 걸리므로, 네모를 다 옮기려면 가위를 끄고 부른다.
// - 멀티샘플 엔진 화면 판에서 텍스처로 옮기거나 읽으면 그 영역을 먼저 푼 판에서 한다. (glstatecache 의 화면 판 절)
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 판에서 판으로 옮기기. (크기가 다르면 늘이고 줄인다, 원본만 멀티샘플이면 푼다)
	///
	/// # 인자
	/// - `descriptor`: 옮길 것. (판이 None 이면 화면, 엔진 화면 판이 있으면 그것이다)
	//==============================================================================
	pub(crate) fn blit_device_target(&self, descriptor: &BlitDescriptor) {
		let read_exact = |render_target: Option<GlFramebuffer>| render_target.or_else(|| glstatecache::read_screen_framebuffer(self));
		self.blit_exact_device_target(&BlitDescriptor { source: read_exact(descriptor.source), target: read_exact(descriptor.target), ..*descriptor });
	}

	//==============================================================================
	/// 판에서 판으로 그대로 옮기기. (엔진 화면 판으로 돌리지 않는다, 화면 판을 창에 낼 때 쓴다)
	///
	/// # 인자
	/// - `descriptor`: 옮길 것. (판이 None 이면 창)
	//==============================================================================
	pub(crate) fn blit_exact_device_target(&self, descriptor: &BlitDescriptor) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				self.bind_opengl_target(glow::READ_FRAMEBUFFER, descriptor.source);
				self.bind_opengl_target(glow::DRAW_FRAMEBUFFER, descriptor.target);
				if let Some(color_count) = device.blit_bound_targets(descriptor) {
					glstatecache::note_draw_buffers(self, Some(descriptor.target), GlDrawBufferList::new_enabled(color_count));
				}
			}
			DeviceRoute::Installed(installed_device) => {
				installed::bind_framebuffer(self, glow::READ_FRAMEBUFFER, descriptor.source);
				installed::bind_framebuffer(self, glow::DRAW_FRAMEBUFFER, descriptor.target);
				installed_device.prepare_command();
				let color_count = installed_device.get_draw_context().read_color_count(descriptor.target).max(descriptor.target_attachment_index + 1);
				// 색 판이 하나인 판은 GL 처럼 그릴 색 버퍼를 껐으면 색을 옮기지 않는다. 여럿이면 장치가 고르고, 옮긴 뒤 모두 켜 둔다.
				let is_color = descriptor.is_color && (color_count > 1 || glstatecache::read_draw_buffers(self).0[0] != glow::NONE);
				if let Some(clipped_descriptor) = self.clip_installed_blit(descriptor).filter(|_| is_color || descriptor.is_depth || descriptor.is_stencil) {
					installed_device.get_device().blit(&BlitDescriptor { is_color, ..clipped_descriptor });
				}
				if descriptor.is_color && color_count > 1 {
					installed::note_draw_buffers(self, descriptor.target, color_count);
				}
			}
		}
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기. (크기가 같은 판에, OpenGL 의 풀기는 가위에 걸리므로 다 풀려면 가위를 끄고 부른다)
	///
	/// # 인자
	/// - `descriptor`: 풀 것. (판이 None 이면 화면, 엔진 화면 판이 있으면 그것이다)
	//==============================================================================
	pub(crate) fn resolve_device_target(&self, descriptor: &ResolveDescriptor) {
		self.resolve_exact_device_target(&ResolveDescriptor { target: descriptor.target.or_else(|| glstatecache::read_screen_framebuffer(self)), ..*descriptor });
	}

	//==============================================================================
	/// 멀티샘플 판을 그대로 풀기. (엔진 화면 판으로 돌리지 않는다, 화면 판을 창에 낼 때 쓴다)
	///
	/// # 인자
	/// - `descriptor`: 풀 것. (판이 None 이면 창)
	//==============================================================================
	pub(crate) fn resolve_exact_device_target(&self, descriptor: &ResolveDescriptor) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				self.bind_opengl_target(glow::READ_FRAMEBUFFER, Some(descriptor.source));
				self.bind_opengl_target(glow::DRAW_FRAMEBUFFER, descriptor.target);
				if let Some(color_count) = device.resolve_bound_target(descriptor) {
					glstatecache::note_draw_buffers(self, Some(descriptor.target), GlDrawBufferList::new_enabled(color_count));
				}
			}
			DeviceRoute::Installed(installed_device) => {
				installed::bind_framebuffer(self, glow::READ_FRAMEBUFFER, Some(descriptor.source));
				installed::bind_framebuffer(self, glow::DRAW_FRAMEBUFFER, descriptor.target);
				let color_count = installed_device.get_draw_context().read_color_count(descriptor.target);
				let is_covered = installed::read_scissor(self).is_none_or(|[left, bottom, width, height]| left <= 0 && bottom <= 0 && left.saturating_add(width) >= descriptor.size[0] as i32 && bottom.saturating_add(height) >= descriptor.size[1] as i32);
				let is_color_blocked = descriptor.color_attachment_mask != 0 && color_count <= 1 && glstatecache::read_draw_buffers(self).0[0] == glow::NONE;
				if !is_covered || is_color_blocked {
					// 가위가 일부만 남기거나 그릴 색 버퍼를 껐으면 통째로 푸는 것이 아니다. (GL 처럼 걸리게 하나씩 옮긴다)
					for blit_descriptor in descriptor.list_blits() {
						self.blit_exact_device_target(&blit_descriptor);
					}
					return;
				}
				installed_device.prepare_resolve(descriptor.source, descriptor.target);
				installed_device.get_device().resolve_target(descriptor);
				if descriptor.color_attachment_mask != 0 && color_count > 1 {
					installed::note_draw_buffers(self, descriptor.target, color_count);
				}
			}
		}
	}

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기. (첫 색 판에서)
	///
	/// # 인자
	/// - `source`: 원본 판. (멀티샘플이 아닌 것)
	/// - `source_origin`: 판 안의 왼쪽과 아래. (픽셀, 왼쪽 아래 원점)
	/// - `texture`: 대상 텍스처. (OpenGL 은 활성 유닛에 묶은 채 둔다)
	/// - `region`: 텍스처 안의 네모. (밉 단계, 큐브의 면이나 층, 왼쪽 아래, 크기)
	//==============================================================================
	pub(crate) fn copy_device_target_to_texture(&self, source: ReadSource, source_origin: [i32; 2], texture: GlTexture, region: &TextureRegion) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				self.bind_opengl_read_source(source);
				unsafe {
					glstatecache::with_screen_read(self, source_origin[0], source_origin[1], region.size[0] as i32, region.size[1] as i32, || device.copy_bound_target_to_texture(source_origin, texture, region));
				}
				glstatecache::note_texture_bound(self, device.read_texture_target(texture), Some(texture));
			}
			DeviceRoute::Installed(installed_device) => {
				let source = self.resolve_installed_source(source, [source_origin[0], source_origin[1], region.size[0] as i32, region.size[1] as i32]);
				installed_device.prepare_command();
				installed_device.get_device().copy_target_to_texture(source, source_origin, texture, region);
				installed::note_texture_used(self, texture);
			}
		}
	}

	//==============================================================================
	/// 판의 네모를 기다려 읽기. (GPU 를 기다린다, 자주 부르지 않는다)
	///
	/// # 인자
	/// - `source`: 판. (멀티샘플이 아닌 것)
	/// - `attachment_index`: 색 판 번호.
	/// - `rect`: 네모. (왼쪽, 아래, 가로, 세로, 픽셀, 왼쪽 아래 원점)
	/// - `format`: 받을 바이트의 형식. (0 ~ 1 로 자르는 색 판은 Rgba8Unorm, 실수 색 판은 Rgba32Float)
	/// - `bytes`: 받을 자리. (첫 행이 아래, 행 사이의 빈틈 없음)
	///
	/// # 돌려줌
	/// 받을 자리가 모자라거나 읽지 못하는 형식이면 까닭. (읽지 않는다)
	//==============================================================================
	pub(crate) fn read_device_target(&self, source: ReadSource, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				self.bind_opengl_read_source(source);
				let render_target = if let ReadSource::Target(render_target) = source { render_target } else { None };
				let result = unsafe { glstatecache::with_screen_read(self, rect[0], rect[1], rect[2], rect[3], || device.read_bound_target(render_target, attachment_index, rect, format, bytes)) };
				if let Some(alignment) = device.take_changed_pack_alignment() {
					glstatecache::note_pixel_store(self, glow::PACK_ALIGNMENT, alignment);
				}
				result
			}
			DeviceRoute::Installed(installed_device) => {
				let is_current = source == ReadSource::Current;
				let source = self.resolve_installed_source(source, rect);
				let draw_context = installed_device.get_draw_context();
				// 판을 골라 읽으면 그 색 판이고, 묶인 것을 읽으면 read_buffer 로 고른 색 판이다.
				let is_chosen = attachment_index > 0 || (!is_current && draw_context.read_color_count(source) > 1);
				let attachment_index = if is_chosen { attachment_index } else { draw_context.read_read_attachment(source) };
				installed_device.prepare_command();
				installed_device.get_device().read_target(source, attachment_index, rect, format, bytes)
			}
		}
	}

	//==============================================================================
	/// 끼운 장치로 옮길 네모를 가위로 자르기. (GL 의 옮기기는 가위에 걸린다)
	/// - 크기를 바꾸지 않는 옮기기는 대상의 네모를 가위로 자르고 원본도 같은 만큼 자른다. 크기를 바꾸거나 뒤집는 옮기기를 가위가 자르면, 가장자리의 거르기를 같게 할 수 없어 멈춘다.
	///
	/// # 돌려줌
	/// 옮길 것. (남는 것이 없으면 None)
	//==============================================================================
	fn clip_installed_blit(&self, descriptor: &BlitDescriptor) -> Option<BlitDescriptor> {
		let Some([scissor_left, scissor_bottom, scissor_width, scissor_height]) = installed::read_scissor(self) else {
			return Some(*descriptor);
		};
		let [left, bottom, right, top] = descriptor.target_rect;
		let clipped_rect = [left.max(scissor_left), bottom.max(scissor_bottom), right.min(scissor_left.saturating_add(scissor_width)), top.min(scissor_bottom.saturating_add(scissor_height))];
		if clipped_rect == descriptor.target_rect {
			return Some(*descriptor);
		}
		let [source_left, source_bottom, source_right, source_top] = descriptor.source_rect;
		if left > right || bottom > top || [source_right - source_left, source_top - source_bottom] != [right - left, top - bottom] {
			self.stop_opengl_only("blit_framebuffer", "(크기를 바꾸는 옮기기를 가위로 자르기)");
		}
		if clipped_rect[0] >= clipped_rect[2] || clipped_rect[1] >= clipped_rect[3] {
			return None;
		}
		let shift = [source_left - left, source_bottom - bottom];
		Some(BlitDescriptor { source_rect: [clipped_rect[0] + shift[0], clipped_rect[1] + shift[1], clipped_rect[2] + shift[0], clipped_rect[3] + shift[1]], target_rect: clipped_rect, ..*descriptor })
	}

	//==============================================================================
	/// 끼운 장치에서 읽을 판 정하기. (읽기에 묶고, 엔진 화면 판이 멀티샘플이면 그 네모를 풀어 푼 판을 준다)
	///
	/// # 인자
	/// - `source`: 원본.
	/// - `rect`: 읽을 네모. (왼쪽, 아래, 가로, 세로)
	///
	/// # 돌려줌
	/// 장치에 줄 판. (None 이면 화면)
	//==============================================================================
	fn resolve_installed_source(&self, source: ReadSource, rect: [i32; 4]) -> Option<GlFramebuffer> {
		match source {
			ReadSource::Current => {
			}
			ReadSource::Target(render_target) => {
				installed::bind_framebuffer(self, glow::READ_FRAMEBUFFER, render_target.or_else(|| glstatecache::read_screen_framebuffer(self)));
			}
			ReadSource::Canvas => {
				installed::bind_framebuffer(self, glow::READ_FRAMEBUFFER, None);
			}
		}
		glstatecache::resolve_bound_screen(self, rect[0], rect[1], rect[2], rect[3]).or_else(|| installed::read_read_target(self))
	}

	//==============================================================================
	/// 복사하고 읽을 판을 OpenGL 의 한 대상에 묶기. (이미 묶여 있으면 하지 않는다, None 이면 창)
	//==============================================================================
	fn bind_opengl_target(&self, target: u32, render_target: Option<GlFramebuffer>) {
		if glstatecache::find_bound_framebuffer(self, target) != Some(render_target) {
			unsafe {
				glstatecache::bind_exact_framebuffer(self, target, render_target);
			}
		}
	}

	//==============================================================================
	/// 원본 판을 OpenGL 의 읽기에 묶기. (지금 묶인 판에서 읽으면 하지 않는다)
	//==============================================================================
	fn bind_opengl_read_source(&self, source: ReadSource) {
		match source {
			ReadSource::Current => {
			}
			ReadSource::Target(render_target) => {
				self.bind_opengl_target(glow::READ_FRAMEBUFFER, render_target.or_else(|| glstatecache::read_screen_framebuffer(self)));
			}
			ReadSource::Canvas => {
				self.bind_opengl_target(glow::READ_FRAMEBUFFER, None);
			}
		}
	}
}

//==============================================================================
// 셰이더 프로그램의 앞단. (ShaderProgram, ShaderWarmer 와 렌더러가 부른다, 그래픽 장치로 하고 상태 캐시에 링크 결과를 알린다)
// - 쓰는 중인 프로그램을 지우기 전에 푸는 것은 부르는 쪽이 한다. (ShaderProgram::destroy, OpenGL 은 다른 프로그램을 쓸 때까지 지우기를 미룬다)
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 프로그램 짓기.
	///
	/// # 인자
	/// - `descriptor`: 지을 프로그램. (GLSL ES 3.00 의 두 글, 정점 속성의 자리, 이을 유니폼 블록, 맡기기만 하는지)
	///
	/// # 돌려줌
	/// 지은 프로그램. (다 쓰면 delete_device_program) 짓지 못하면 까닭. 맡기기만 했으면 finish_device_program 이 결과를 알린다.
	//==============================================================================
	pub(crate) fn create_device_program(&self, descriptor: &ProgramDescriptor) -> Result<GlProgram, String> {
		#[cfg(not(target_arch = "wasm32"))]
		crate::core::graphicsdevice::shaderpack::record::record_program(descriptor);
		let program = match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let program = device.create_program(descriptor)?;
				glstatecache::note_program_built(self, program, !descriptor.is_deferred);
				program
			}
			DeviceRoute::Installed(installed_device) => {
				let program = installed_device.get_device().create_program(descriptor)?;
				installed_device.get_draw_context().note_program_created(program, descriptor);
				program
			}
		};
		Ok(program)
	}

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (기다리지 않는다, 뒤에서 짓지 못하는 기기면 늘 참)
	///
	/// # 인자
	/// - `program`: 프로그램.
	///
	/// # 돌려줌
	/// 끝났으면 true. (잘 지었는지는 finish_device_program 이 알린다)
	//==============================================================================
	pub(crate) fn is_device_program_built(&self, program: GlProgram) -> bool {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.is_program_built(program)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().is_program_built(program)
			}
		}
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기. (끝날 때까지 기다린다)
	///
	/// # 인자
	/// - `program`: 맡긴 프로그램.
	///
	/// # 돌려줌
	/// 짓지 못했으면 까닭. (프로그램은 지워졌다)
	//==============================================================================
	pub(crate) fn finish_device_program(&self, program: GlProgram) -> Result<(), String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				let result = device.finish_program(program);
				match result {
					Ok(()) => {
						glstatecache::note_program_built(self, program, true);
					}
					Err(_) => {
						glstatecache::note_program_deleted(self, program);
					}
				}
				result
			}
			DeviceRoute::Installed(installed_device) => {
				let result = installed_device.get_device().finish_program(program);
				if result.is_err() {
					installed_device.get_draw_context().note_program_deleted(program);
				}
				result
			}
		}
	}

	//==============================================================================
	/// 다 지은 프로그램의 유니폼 블록 하나를 묶는 번호에 잇기.
	///
	/// # 인자
	/// - `program`: 프로그램.
	/// - `block_name`: 블록의 이름. (없으면 하는 일이 없다)
	/// - `block_binding`: 묶는 번호. (set_device_uniform_buffer 의 block_binding)
	//==============================================================================
	pub(crate) fn set_device_program_uniform_block(&self, program: GlProgram, block_name: &str, block_binding: u32) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.set_program_uniform_block(program, block_name, block_binding);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().set_program_uniform_block(program, block_name, block_binding);
			}
		}
	}

	//==============================================================================
	/// 정점 속성의 자리 찾기. (부를 때마다 장치에 묻는다, ShaderProgram 이 기억한다)
	///
	/// # 인자
	/// - `program`: 다 지은 프로그램.
	/// - `name`: 속성의 이름.
	///
	/// # 돌려줌
	/// 자리. 셰이더가 쓰지 않으면 None.
	//==============================================================================
	pub(crate) fn find_device_attribute(&self, program: GlProgram, name: &str) -> Option<u32> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.find_attribute(program, name)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().find_attribute(program, name)
			}
		}
	}

	//==============================================================================
	/// 셰이더가 정수로 읽는 정점 속성의 이름. (부를 때마다 장치에 묻는다)
	///
	/// # 인자
	/// - `program`: 다 지은 프로그램.
	///
	/// # 돌려줌
	/// 이름의 목록.
	//==============================================================================
	pub(crate) fn list_device_integer_attributes(&self, program: GlProgram) -> Vec<String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.list_integer_attributes(program)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().list_integer_attributes(program)
			}
		}
	}

	//==============================================================================
	/// 유니폼의 자리 찾기. (부를 때마다 장치에 묻는다, ShaderProgram 이 기억한다)
	///
	/// # 인자
	/// - `program`: 다 지은 프로그램.
	/// - `name`: 유니폼의 이름.
	///
	/// # 돌려줌
	/// 자리. 셰이더가 쓰지 않으면 None.
	//==============================================================================
	pub(crate) fn find_device_uniform(&self, program: GlProgram, name: &str) -> Option<GlUniformLocation> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.find_uniform(program, name)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().find_uniform(program, name)
			}
		}
	}

	//==============================================================================
	/// 프로그램 지우기. (맡긴 채여도 된다)
	///
	/// # 인자
	/// - `program`: 프로그램.
	//==============================================================================
	pub(crate) fn delete_device_program(&self, program: GlProgram) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_program(program);
				glstatecache::note_program_deleted(self, program);
			}
			DeviceRoute::Installed(_) => {
				installed::delete_program(self, program);
			}
		}
	}

	//==============================================================================
	/// 장치가 지우기를 미룬 프로그램 가운데 지울 수 있게 된 것 지우기. (프레임을 마칠 때 부른다, 웹의 OpenGL 만 미룬다)
	//==============================================================================
	pub(crate) fn delete_settled_programs(&self) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_settled_programs();
			}
			DeviceRoute::Installed(_) => {
				// 장치의 end_frame 이 한다.
			}
		}
	}

	//==============================================================================
	/// 맡긴 명령을 GPU 로 보내기. (기다리지 않는다, 그리지 않는 프레임에도 맡긴 짓기가 나아가게)
	//==============================================================================
	pub(crate) fn flush_device(&self) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				GraphicsDevice::flush(device);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_command();
				installed_device.get_device().flush();
			}
		}
	}
}

//==============================================================================
// 그리기 하나를 장치에 넘길 때 필요한 상태. (섞기 색, 깊이 밀기, 따로 묶은 샘플러, 고정 정점 속성, 상태 캐시를 거쳐 GL 을 부른다. 스텐실과 유니폼 블록 묶음과 그릴 색 버퍼는 위의 절에 있다)
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 섞기 색. (원본 blendColor, 상수 색과 상수 알파 섞기 인자가 읽는다)
	///
	/// # 인자
	/// - `red`: 빨강.
	/// - `green`: 초록.
	/// - `blue`: 파랑.
	/// - `alpha`: 알파.
	//==============================================================================
	#[inline]
	pub unsafe fn blend_color(&self, red: f32, green: f32, blue: f32, alpha: f32) {
		unsafe { glstatecache::blend_color(self, red, green, blue, alpha) }
	}

	//==============================================================================
	/// 깊이 밀기. (원본 polygonOffset, POLYGON_OFFSET_FILL 이 켜져 있을 때 삼각형에 듣는다)
	///
	/// # 인자
	/// - `factor`: 기울기에 곱하는 값.
	/// - `units`: 깊이의 가장 작은 단위에 곱하는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn polygon_offset(&self, factor: f32, units: f32) {
		unsafe { glstatecache::polygon_offset(self, factor, units) }
	}

	//==============================================================================
	/// 샘플러 만들기. (glow 의 같은 이름, 지운 이름을 GL 이 다시 주면 상태 캐시가 지운 기억에서 뺀다)
	///
	/// # 돌려줌
	/// 새 샘플러. 못 만들면 까닭.
	//==============================================================================
	#[inline]
	pub unsafe fn create_sampler(&self) -> Result<glow::Sampler, String> {
		let sampler = unsafe { self.request_opengl("create_sampler")?.create_sampler() }?;
		glstatecache::note_sampler_created(self, sampler);
		Ok(sampler)
	}

	//==============================================================================
	/// 샘플러 지우기. (원본 deleteSampler, 묶여 있던 유닛은 빈다)
	///
	/// # 인자
	/// - `texture`: 지울 샘플러.
	//==============================================================================
	#[inline]
	pub unsafe fn delete_sampler(&self, texture: glow::Sampler) {
		self.delete_device_sampler(texture);
	}

	//==============================================================================
	/// 유닛에 샘플러 따로 묶기. (원본 bindSampler, 텍스처에 붙은 샘플러를 이긴다, 활성 유닛과 상관없다)
	///
	/// # 인자
	/// - `unit`: 유닛 번호. (0 부터)
	/// - `sampler`: 묶을 샘플러. None 이면 풀기.
	//==============================================================================
	#[inline]
	pub unsafe fn bind_sampler(&self, unit: u32, sampler: Option<glow::Sampler>) {
		unsafe { glstatecache::bind_sampler(self, unit, sampler) }
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값. (실수 1 개, 나머지 성분은 0, 0, 1 이다, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `x`: 1 번째 성분.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_1_f32(&self, index: u32, x: f32) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [x, 0.0, 0.0, 1.0]);
			return;
		};
		unsafe { context.vertex_attrib_1_f32(index, x) }
		glstatecache::note_constant_attribute(self, index, Some([x, 0.0, 0.0, 1.0]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값. (실수 2 개, 나머지 성분은 0, 1 이다, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `x`: 1 번째 성분.
	/// - `y`: 2 번째 성분.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_2_f32(&self, index: u32, x: f32, y: f32) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [x, y, 0.0, 1.0]);
			return;
		};
		unsafe { context.vertex_attrib_2_f32(index, x, y) }
		glstatecache::note_constant_attribute(self, index, Some([x, y, 0.0, 1.0]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값. (실수 3 개, 나머지 성분은 1 이다, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `x`: 1 번째 성분.
	/// - `y`: 2 번째 성분.
	/// - `z`: 3 번째 성분.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_3_f32(&self, index: u32, x: f32, y: f32, z: f32) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [x, y, z, 1.0]);
			return;
		};
		unsafe { context.vertex_attrib_3_f32(index, x, y, z) }
		glstatecache::note_constant_attribute(self, index, Some([x, y, z, 1.0]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값. (실수 4 개, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `x`: 1 번째 성분.
	/// - `y`: 2 번째 성분.
	/// - `z`: 3 번째 성분.
	/// - `w`: 4 번째 성분.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_4_f32(&self, index: u32, x: f32, y: f32, z: f32, w: f32) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [x, y, z, w]);
			return;
		};
		unsafe { context.vertex_attrib_4_f32(index, x, y, z, w) }
		glstatecache::note_constant_attribute(self, index, Some([x, y, z, w]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값을 정수로. (부호 있는 정수 넷, 상태 캐시는 실수만 기억하므로 그 자리의 값을 잊는다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `x`: 1 번째 성분.
	/// - `y`: 2 번째 성분.
	/// - `z`: 3 번째 성분.
	/// - `w`: 4 번째 성분.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_4_i32(&self, index: u32, x: i32, y: i32, z: i32, w: i32) {
		unsafe { self.read_opengl("vertex_attrib_4_i32").vertex_attrib_4_i32(index, x, y, z, w) }
		glstatecache::note_constant_attribute(self, index, None);
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값을 정수로. (부호 없는 정수 넷, 상태 캐시는 실수만 기억하므로 그 자리의 값을 잊는다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `x`: 1 번째 성분.
	/// - `y`: 2 번째 성분.
	/// - `z`: 3 번째 성분.
	/// - `w`: 4 번째 성분.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_4_u32(&self, index: u32, x: u32, y: u32, z: u32, w: u32) {
		unsafe { self.read_opengl("vertex_attrib_4_u32").vertex_attrib_4_u32(index, x, y, z, w) }
		glstatecache::note_constant_attribute(self, index, None);
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값을 목록으로. (실수 1 개, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `v`: 성분 1 개.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_1_f32_slice(&self, index: u32, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [v[0], 0.0, 0.0, 1.0]);
			return;
		};
		unsafe { context.vertex_attrib_1_f32_slice(index, v) }
		glstatecache::note_constant_attribute(self, index, Some([v[0], 0.0, 0.0, 1.0]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값을 목록으로. (실수 2 개, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `v`: 성분 2 개.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_2_f32_slice(&self, index: u32, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [v[0], v[1], 0.0, 1.0]);
			return;
		};
		unsafe { context.vertex_attrib_2_f32_slice(index, v) }
		glstatecache::note_constant_attribute(self, index, Some([v[0], v[1], 0.0, 1.0]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값을 목록으로. (실수 3 개, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `v`: 성분 3 개.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_3_f32_slice(&self, index: u32, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [v[0], v[1], v[2], 1.0]);
			return;
		};
		unsafe { context.vertex_attrib_3_f32_slice(index, v) }
		glstatecache::note_constant_attribute(self, index, Some([v[0], v[1], v[2], 1.0]));
	}

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값을 목록으로. (실수 4 개, 상태 캐시가 고정 값을 기억한다)
	///
	/// # 인자
	/// - `index`: 속성 자리.
	/// - `v`: 성분 4 개.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_4_f32_slice(&self, index: u32, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			self.set_device_constant_attribute(index, [v[0], v[1], v[2], v[3]]);
			return;
		};
		unsafe { context.vertex_attrib_4_f32_slice(index, v) }
		glstatecache::note_constant_attribute(self, index, Some([v[0], v[1], v[2], v[3]]));
	}
}

//==============================================================================
// 묻기와 비우는 값.
// - 상태 캐시가 기억하지 않아 OpenGL 에서는 glow 를 그대로 부르고, 끼운 장치에서는 앞단의 기억과 장치의 능력값으로 답하는 것이다.
// - 끼운 장치에는 GL 의 오류가 없고(get_error 는 NO_ERROR), 확장은 엔진이 이어 주는 시간 질의와 비등방 거르기뿐이다. (supported_extensions 의 EXT_disjoint_timer_query_webgl2 와 EXT_texture_filter_anisotropic, 장치가 하지 못하는 것은 빠진다)
//==============================================================================
impl GlContext {
	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub fn supported_extensions(&self) -> &std::collections::HashSet<String> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.get_context().supported_extensions()
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_extension_set()
			}
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn get_error(&self) -> u32 {
		match self.find_opengl() {
			Some(context) => unsafe { context.get_error() },
			None => glow::NO_ERROR,
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `texture`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn is_texture(&self, texture: glow::Texture) -> bool {
		match self.find_opengl() {
			Some(context) => unsafe { context.is_texture(texture) },
			None => self.expect_installed().get_draw_context().find_texture_shape_index(texture).is_some(),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn check_framebuffer_status(&self, target: u32) -> u32 {
		let Some(context) = self.find_opengl() else {
			let render_target = if target == glow::READ_FRAMEBUFFER { installed::read_read_target(self) } else { installed::read_draw_target(self) };
			let is_usable = render_target.is_none_or(|render_target| self.expect_installed().get_device().check_render_target(render_target).is_ok());
			return if is_usable { glow::FRAMEBUFFER_COMPLETE } else { glow::FRAMEBUFFER_UNSUPPORTED };
		};
		unsafe { context.check_framebuffer_status(target) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `program`: glow 의 같은 인자.
	/// - `name`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn get_uniform_location(&self, program: glow::Program, name: &str) -> Option<glow::UniformLocation> {
		match self.find_opengl() {
			Some(context) => unsafe { context.get_uniform_location(program, name) },
			None => self.find_device_uniform(program, name),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `program`: glow 의 같은 인자.
	/// - `name`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn get_attrib_location(&self, program: glow::Program, name: &str) -> Option<u32> {
		match self.find_opengl() {
			Some(context) => unsafe { context.get_attrib_location(program, name) },
			None => self.find_device_attribute(program, name),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `parameter`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[doc(alias = "glGetFloatv")]
	#[inline]
	pub unsafe fn get_parameter_f32(&self, parameter: u32) -> f32 {
		match self.find_opengl() {
			Some(context) => unsafe { context.get_parameter_f32(parameter) },
			None => installed::get_parameter_f32(self, parameter),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `parameter`: glow 의 같은 인자.
	/// - `index`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[doc(alias = "glGetIntegeri_v")]
	#[inline]
	pub unsafe fn get_parameter_indexed_i32(&self, parameter: u32, index: u32) -> i32 {
		#[cfg(not(target_arch = "wasm32"))]
		if let (glow::UNIFORM_BUFFER_BINDING, Some(installed_device)) = (parameter, self.find_installed()) {
			return installed_device.get_draw_context().read_uniform_block(index).buffer.map_or(0, |buffer| buffer.0.get() as i32);
		}
		unsafe { self.read_opengl("get_parameter_indexed_i32").get_parameter_indexed_i32(parameter, index) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `depth`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_depth_f64(&self, depth: f64) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_clear_depth(depth as f32);
			return;
		};
		unsafe { context.clear_depth_f64(depth) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `depth`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_depth_f32(&self, depth: f32) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_clear_depth(depth);
			return;
		};
		unsafe { context.clear_depth_f32(depth) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `depth`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_depth(&self, depth: f64) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_clear_depth(depth as f32);
			return;
		};
		unsafe { context.clear_depth(depth) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `stencil`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_stencil(&self, stencil: i32) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_clear_stencil(stencil);
			return;
		};
		unsafe { context.clear_stencil(stencil) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `near`: glow 의 같은 인자.
	/// - `far`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn depth_range_f32(&self, near: f32, far: f32) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_depth_range(near, far);
			return;
		};
		unsafe { context.depth_range_f32(near, far) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `near`: glow 의 같은 인자.
	/// - `far`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn depth_range_f64(&self, near: f64, far: f64) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_depth_range(near as f32, far as f32);
			return;
		};
		unsafe { context.depth_range_f64(near, far) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `near`: glow 의 같은 인자.
	/// - `far`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn depth_range(&self, near: f64, far: f64) {
		let Some(context) = self.find_opengl() else {
			self.expect_installed().get_draw_context().set_depth_range(near as f32, far as f32);
			return;
		};
		unsafe { context.depth_range(near, far) }
	}
}

//==============================================================================
// 비우기와 그리기. (OpenGL 에서는 glow 를 그대로 부르고, 끼운 장치에서는 앞단이 패스와 파이프라인으로 바꾼다)
//==============================================================================
impl GlContext {
	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `mask`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear(&self, mask: u32) {
		let Some(context) = self.find_opengl() else {
			return installed::clear(self, mask);
		};
		unsafe { context.clear(mask) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `draw_buffer`: glow 의 같은 인자.
	/// - `values`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_buffer_i32_slice(&self, target: u32, draw_buffer: u32, values: &[i32]) {
		let Some(context) = self.find_opengl() else {
			return self.clear_installed_buffer(target, draw_buffer, std::array::from_fn(|index| values.get(index).map_or(0.0, |value| *value as f32)), values.first().copied());
		};
		unsafe { context.clear_buffer_i32_slice(target, draw_buffer, values) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `draw_buffer`: glow 의 같은 인자.
	/// - `values`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_buffer_u32_slice(&self, target: u32, draw_buffer: u32, values: &[u32]) {
		let Some(context) = self.find_opengl() else {
			return self.clear_installed_buffer(target, draw_buffer, std::array::from_fn(|index| values.get(index).map_or(0.0, |value| *value as f32)), None);
		};
		unsafe { context.clear_buffer_u32_slice(target, draw_buffer, values) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `draw_buffer`: glow 의 같은 인자.
	/// - `values`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_buffer_f32_slice(&self, target: u32, draw_buffer: u32, values: &[f32]) {
		let Some(context) = self.find_opengl() else {
			return self.clear_installed_buffer(target, draw_buffer, std::array::from_fn(|index| values.get(index).copied().unwrap_or(0.0)), None);
		};
		unsafe { context.clear_buffer_f32_slice(target, draw_buffer, values) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `draw_buffer`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `stencil`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn clear_buffer_depth_stencil(&self, target: u32, draw_buffer: u32, depth: f32, stencil: i32) {
		let Some(context) = self.find_opengl() else {
			return installed::clear_depth_stencil_buffer(self, Some(depth), Some(stencil));
		};
		unsafe { context.clear_buffer_depth_stencil(target, draw_buffer, depth, stencil) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `mode`: glow 의 같은 인자.
	/// - `first`: glow 의 같은 인자.
	/// - `count`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn draw_arrays(&self, mode: u32, first: i32, count: i32) {
		let Some(context) = self.find_opengl() else {
			return installed::draw_arrays(self, "draw_arrays", mode, first, count, 1);
		};
		unsafe { context.draw_arrays(mode, first, count) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `mode`: glow 의 같은 인자.
	/// - `first`: glow 의 같은 인자.
	/// - `count`: glow 의 같은 인자.
	/// - `instance_count`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn draw_arrays_instanced(&self, mode: u32, first: i32, count: i32, instance_count: i32) {
		let Some(context) = self.find_opengl() else {
			return installed::draw_arrays(self, "draw_arrays_instanced", mode, first, count, instance_count);
		};
		unsafe { context.draw_arrays_instanced(mode, first, count, instance_count) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `mode`: glow 의 같은 인자.
	/// - `count`: glow 의 같은 인자.
	/// - `element_type`: glow 의 같은 인자.
	/// - `offset`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn draw_elements(&self, mode: u32, count: i32, element_type: u32, offset: i32) {
		let Some(context) = self.find_opengl() else {
			return installed::draw_elements(self, "draw_elements", mode, count, element_type, offset, 1);
		};
		unsafe { context.draw_elements(mode, count, element_type, offset) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `mode`: glow 의 같은 인자.
	/// - `count`: glow 의 같은 인자.
	/// - `element_type`: glow 의 같은 인자.
	/// - `offset`: glow 의 같은 인자.
	/// - `instance_count`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn draw_elements_instanced(&self, mode: u32, count: i32, element_type: u32, offset: i32, instance_count: i32) {
		let Some(context) = self.find_opengl() else {
			return installed::draw_elements(self, "draw_elements_instanced", mode, count, element_type, offset, instance_count);
		};
		unsafe { context.draw_elements_instanced(mode, count, element_type, offset, instance_count) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	//==============================================================================
	#[inline]
	pub unsafe fn flush(&self) {
		self.flush_device();
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	//==============================================================================
	#[inline]
	pub unsafe fn finish(&self) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.wait_idle();
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_command();
				installed_device.get_device().wait_idle();
			}
		}
	}

	//==============================================================================
	/// 끼운 장치에서 glClearBuffer 의 대상 하나 비우기. (색 판, 깊이, 스텐실, 받지 않는 짝이면 GL 처럼 무시한다)
	///
	/// # 인자
	/// - `target`: 대상. (COLOR, DEPTH, STENCIL)
	/// - `draw_buffer`: 그릴 색 버퍼의 번호. (깊이와 스텐실은 0)
	/// - `values`: 색이나 깊이. (정수는 실수로 옮긴 것)
	/// - `stencil`: 정수로 받은 첫 값. (스텐실에 쓴다)
	//==============================================================================
	fn clear_installed_buffer(&self, target: u32, draw_buffer: u32, values: [f32; 4], stencil: Option<i32>) {
		match (target, draw_buffer, stencil) {
			(glow::COLOR, _, _) => {
				installed::clear_color_buffer(self, draw_buffer, values);
			}
			(glow::DEPTH, 0, None) => {
				installed::clear_depth_stencil_buffer(self, Some(values[0]), None);
			}
			(glow::STENCIL, 0, Some(stencil)) => {
				installed::clear_depth_stencil_buffer(self, None, Some(stencil));
			}
			_ => {
			}
		}
	}

	//==============================================================================
	/// 끼운 장치에서 읽기에 묶인 판의 화소 읽기. (행의 맞춤은 PACK_ALIGNMENT 를 따른다)
	///
	/// # 인자
	/// - `rect`: 네모. (왼쪽, 아래, 가로, 세로)
	/// - `format`, `component_type`: 받을 바이트의 GL 형식. (장치의 색 형식에 짝이 있는 것만)
	/// - `pixels`: 받을 자리. (바이트 조각만, 픽셀 버퍼는 되지 않는다)
	//==============================================================================
	fn read_installed_pixels(&self, rect: [i32; 4], format: u32, component_type: u32, pixels: glow::PixelPackData) {
		let (Some(texture_format), glow::PixelPackData::Slice(Some(bytes))) = (gldevice::find_pixel_format(format, component_type), pixels) else {
			self.stop_opengl_only("read_pixels", &format!("(형식 0x{:X}, 0x{:X})", format, component_type));
		};
		let [_, _, width, height] = rect.map(|length| length.max(0) as usize);
		let row_byte_count = texture_format.compute_row_byte_count(width as u32);
		let aligned_row_byte_count = row_byte_count.next_multiple_of(unsafe { self.get_parameter_i32(glow::PACK_ALIGNMENT) } as usize);
		let mut tight_bytes = vec![0u8; row_byte_count * height];
		if let Err(error) = self.read_device_target(ReadSource::Current, 0, rect, texture_format, &mut tight_bytes) {
			panic!("{}", error);
		}
		for (row, tight_row) in tight_bytes.chunks_exact(row_byte_count.max(1)).enumerate() {
			bytes[row * aligned_row_byte_count..row * aligned_row_byte_count + row_byte_count].copy_from_slice(tight_row);
		}
	}

	//==============================================================================
	/// 프레임 열기. (플랫폼의 프레임 고리가 프레임 머리에 부른다, OpenGL 은 하는 일이 없다)
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (픽셀)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	pub(crate) fn begin_device_frame(&self, screen_size: [u32; 2]) {
		if let Some(installed_device) = self.find_installed() {
			installed_device.begin_frame(screen_size);
		}
	}

	//==============================================================================
	/// 프레임 닫기. (플랫폼의 프레임 고리가 화면을 넘기기 앞에 부른다, OpenGL 은 하는 일이 없다)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	pub(crate) fn end_device_frame(&self) {
		if let Some(installed_device) = self.find_installed() {
			installed_device.end_frame();
		}
	}

	//==============================================================================
	/// 끼운 장치에 프로그램이 끝난다고 알리기. (플랫폼의 프레임 고리가 끝날 때 부른다, OpenGL 은 하는 일이 없다)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	pub(crate) fn prepare_device_exit(&self) {
		if let Some(installed_device) = self.find_installed() {
			installed_device.prepare_exit();
		}
	}
}

//==============================================================================
// GL 식으로 짓는 정점과 텍스처의 성질. (게임이 부른다, OpenGL 에서는 glow 를 그대로 부른다)
// - 끼운 장치에서는 앞단이 GL 의 뜻대로 기억했다가 장치의 버퍼와 정점 묶음으로 짓는다. (graphicsdevice/drawcontext/vertexmemory.rs) 버퍼 짓기와 묶기, buffer_data_*, 정점 묶음 짓기와 묶기는 위와 아래의 다른 절에 있다.
// - 텍스처의 성질은 묶인 텍스처의 샘플러를 고쳐 장치에 넘긴다. 텍스처를 GL 로 짓는 것(tex_image_2d 같은 것)은 끼운 장치에서 되지 않는다.
//==============================================================================
impl GlContext {
	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `buffer`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn is_buffer(&self, buffer: glow::Buffer) -> bool {
		match self.find_opengl() {
			Some(context) => unsafe { context.is_buffer(buffer) },
			None => self.expect_installed().get_draw_context().is_buffer_object(buffer),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `parameter`: glow 의 같은 인자.
	///
	/// # 돌려줌
	/// glow 가 돌려주는 값.
	//==============================================================================
	#[inline]
	pub unsafe fn get_parameter_buffer(&self, parameter: u32) -> Option<glow::Buffer> {
		let Some(context) = self.find_opengl() else {
			let target = match parameter {
				glow::ARRAY_BUFFER_BINDING => glow::ARRAY_BUFFER,
				glow::ELEMENT_ARRAY_BUFFER_BINDING => glow::ELEMENT_ARRAY_BUFFER,
				glow::UNIFORM_BUFFER_BINDING => glow::UNIFORM_BUFFER,
				_ => self.stop_opengl_only("get_parameter_buffer", &format!("(이름 0x{:X})", parameter)),
			};
			return installed::read_bound_buffer(self, "get_parameter_buffer", target).0;
		};
		unsafe { context.get_parameter_buffer(parameter) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `offset`: glow 의 같은 인자.
	/// - `src_data`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn buffer_sub_data_u8_slice(&self, target: u32, offset: i32, src_data: &[u8]) {
		match self.find_opengl() {
			Some(context) => unsafe { context.buffer_sub_data_u8_slice(target, offset, src_data) },
			None => installed::write_bound_buffer(self, "buffer_sub_data_u8_slice", target, offset, src_data),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `index`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn enable_vertex_attrib_array(&self, index: u32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.enable_vertex_attrib_array(index) },
			None => installed::set_attribute_enabled(self, index, true),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `index`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn disable_vertex_attrib_array(&self, index: u32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.disable_vertex_attrib_array(index) },
			None => installed::set_attribute_enabled(self, index, false),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `index`: glow 의 같은 인자.
	/// - `size`: glow 의 같은 인자.
	/// - `data_type`: glow 의 같은 인자.
	/// - `normalized`: glow 의 같은 인자.
	/// - `stride`: glow 의 같은 인자.
	/// - `offset`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_pointer_f32(&self, index: u32, size: i32, data_type: u32, normalized: bool, stride: i32, offset: i32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.vertex_attrib_pointer_f32(index, size, data_type, normalized, stride, offset) },
			None => installed::set_attribute_source(self, "vertex_attrib_pointer_f32", index, (size, data_type), normalized, false, stride, offset),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `index`: glow 의 같은 인자.
	/// - `size`: glow 의 같은 인자.
	/// - `data_type`: glow 의 같은 인자.
	/// - `stride`: glow 의 같은 인자.
	/// - `offset`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_pointer_i32(&self, index: u32, size: i32, data_type: u32, stride: i32, offset: i32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.vertex_attrib_pointer_i32(index, size, data_type, stride, offset) },
			None => installed::set_attribute_source(self, "vertex_attrib_pointer_i32", index, (size, data_type), false, true, stride, offset),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `index`: glow 의 같은 인자.
	/// - `divisor`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn vertex_attrib_divisor(&self, index: u32, divisor: u32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.vertex_attrib_divisor(index, divisor) },
			None => installed::set_attribute_divisor(self, index, divisor),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `parameter`: glow 의 같은 인자.
	/// - `value`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn tex_parameter_i32(&self, target: u32, parameter: u32, value: i32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.tex_parameter_i32(target, parameter, value) },
			None => installed::set_texture_parameter(self, "tex_parameter_i32", target, parameter, value as f32),
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `parameter`: glow 의 같은 인자.
	/// - `value`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn tex_parameter_f32(&self, target: u32, parameter: u32, value: f32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.tex_parameter_f32(target, parameter, value) },
			None => installed::set_texture_parameter(self, "tex_parameter_f32", target, parameter, value),
		}
	}
}

//==============================================================================
// 유니폼. (엔진과 게임이 같이 부른다, 쓰는 중인 프로그램에 쓴다, f64 를 받는 uniform_1_f64 같은 것은 core/gluniform.rs 가 f32 로 줄여 이 함수를 부른다)
// - OpenGL 장치는 같은 이름의 GL 함수를 그대로 부른다. 그리기마다 여러 번 도는 길이라 장치의 표를 찾거나 값을 싸지 않는다. (웹에서 uniform1f 를 uniform1fv 로 바꾸면 부를 때마다 배열을 짓는다)
// - 끼운 장치는 GraphicsDevice::write_uniform 으로 받는다.
//   프로그램은 상태 캐시가 기억한 쓰는 중인 프로그램이다. 쓰는 프로그램이 없거나 자리가 None 이면 하는 일이 없다. (GL 은 자리 -1 을 말없이 넘긴다)
//   값은 uniform_N_f32 와 그 slice 가 UniformValue::Float(N, 값), uniform_N_i32 와 그 slice 가 UniformValue::Int(N, 값), uniform_N_u32 와 그 slice 가 UniformValue::Uint(N, 값), 행렬이 Matrix3 과 Matrix4 다. 낱개 함수는 값을 스택의 배열에 담아 준다. (샘플러의 유닛 번호도 Int(1, 값) 이다)
//   장치는 행렬을 늘 열 우선으로 받는다. transpose 가 참이면 행렬마다 행과 열을 바꾼 사본을 지어 준다. (엔진은 늘 거짓으로 부른다)
// - 게임만 쓰는 2 x 2 와 정사각이 아닌 행렬, program_uniform_* 은 OpenGL 에만 있는 함수로 glcontext/generated.rs 에 남아 있다.
//==============================================================================
impl GlContext {
	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_1_i32(&self, location: Option<&glow::UniformLocation>, x: i32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(1, &[x]));
		};
		unsafe { context.uniform_1_i32(location, x) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_2_i32(&self, location: Option<&glow::UniformLocation>, x: i32, y: i32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(2, &[x, y]));
		};
		unsafe { context.uniform_2_i32(location, x, y) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	/// - `z`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_3_i32(&self, location: Option<&glow::UniformLocation>, x: i32, y: i32, z: i32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(3, &[x, y, z]));
		};
		unsafe { context.uniform_3_i32(location, x, y, z) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	/// - `z`: glow 의 같은 인자.
	/// - `w`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_4_i32(&self, location: Option<&glow::UniformLocation>, x: i32, y: i32, z: i32, w: i32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(4, &[x, y, z, w]));
		};
		unsafe { context.uniform_4_i32(location, x, y, z, w) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_1_i32_slice(&self, location: Option<&glow::UniformLocation>, v: &[i32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(1, v));
		};
		unsafe { context.uniform_1_i32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_2_i32_slice(&self, location: Option<&glow::UniformLocation>, v: &[i32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(2, v));
		};
		unsafe { context.uniform_2_i32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_3_i32_slice(&self, location: Option<&glow::UniformLocation>, v: &[i32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(3, v));
		};
		unsafe { context.uniform_3_i32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_4_i32_slice(&self, location: Option<&glow::UniformLocation>, v: &[i32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Int(4, v));
		};
		unsafe { context.uniform_4_i32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_1_u32(&self, location: Option<&glow::UniformLocation>, x: u32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(1, &[x]));
		};
		unsafe { context.uniform_1_u32(location, x) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_2_u32(&self, location: Option<&glow::UniformLocation>, x: u32, y: u32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(2, &[x, y]));
		};
		unsafe { context.uniform_2_u32(location, x, y) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	/// - `z`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_3_u32(&self, location: Option<&glow::UniformLocation>, x: u32, y: u32, z: u32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(3, &[x, y, z]));
		};
		unsafe { context.uniform_3_u32(location, x, y, z) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	/// - `z`: glow 의 같은 인자.
	/// - `w`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_4_u32(&self, location: Option<&glow::UniformLocation>, x: u32, y: u32, z: u32, w: u32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(4, &[x, y, z, w]));
		};
		unsafe { context.uniform_4_u32(location, x, y, z, w) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_1_u32_slice(&self, location: Option<&glow::UniformLocation>, v: &[u32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(1, v));
		};
		unsafe { context.uniform_1_u32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_2_u32_slice(&self, location: Option<&glow::UniformLocation>, v: &[u32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(2, v));
		};
		unsafe { context.uniform_2_u32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_3_u32_slice(&self, location: Option<&glow::UniformLocation>, v: &[u32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(3, v));
		};
		unsafe { context.uniform_3_u32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_4_u32_slice(&self, location: Option<&glow::UniformLocation>, v: &[u32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Uint(4, v));
		};
		unsafe { context.uniform_4_u32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_1_f32(&self, location: Option<&glow::UniformLocation>, x: f32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(1, &[x]));
		};
		unsafe { context.uniform_1_f32(location, x) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_2_f32(&self, location: Option<&glow::UniformLocation>, x: f32, y: f32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(2, &[x, y]));
		};
		unsafe { context.uniform_2_f32(location, x, y) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	/// - `z`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_3_f32(&self, location: Option<&glow::UniformLocation>, x: f32, y: f32, z: f32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(3, &[x, y, z]));
		};
		unsafe { context.uniform_3_f32(location, x, y, z) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `x`: glow 의 같은 인자.
	/// - `y`: glow 의 같은 인자.
	/// - `z`: glow 의 같은 인자.
	/// - `w`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_4_f32(&self, location: Option<&glow::UniformLocation>, x: f32, y: f32, z: f32, w: f32) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(4, &[x, y, z, w]));
		};
		unsafe { context.uniform_4_f32(location, x, y, z, w) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_1_f32_slice(&self, location: Option<&glow::UniformLocation>, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(1, v));
		};
		unsafe { context.uniform_1_f32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_2_f32_slice(&self, location: Option<&glow::UniformLocation>, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(2, v));
		};
		unsafe { context.uniform_2_f32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_3_f32_slice(&self, location: Option<&glow::UniformLocation>, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(3, v));
		};
		unsafe { context.uniform_3_f32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_4_f32_slice(&self, location: Option<&glow::UniformLocation>, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			return self.expect_installed().write_uniform(self, location, UniformValue::Float(4, v));
		};
		unsafe { context.uniform_4_f32_slice(location, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `transpose`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_matrix_3_f32_slice(&self, location: Option<&glow::UniformLocation>, transpose: bool, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			if transpose {
				self.stop_opengl_only("uniform_matrix_3_f32_slice", "(transpose)");
			}
			return self.expect_installed().write_uniform(self, location, UniformValue::Matrix3(v));
		};
		unsafe { context.uniform_matrix_3_f32_slice(location, transpose, v) }
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 그대로 부른다. (상태 캐시와 상관없는 GL 함수)
	///
	/// # 인자
	/// - `location`: glow 의 같은 인자.
	/// - `transpose`: glow 의 같은 인자.
	/// - `v`: glow 의 같은 인자.
	//==============================================================================
	#[inline]
	pub unsafe fn uniform_matrix_4_f32_slice(&self, location: Option<&glow::UniformLocation>, transpose: bool, v: &[f32]) {
		let Some(context) = self.find_opengl() else {
			if transpose {
				self.stop_opengl_only("uniform_matrix_4_f32_slice", "(transpose)");
			}
			return self.expect_installed().write_uniform(self, location, UniformValue::Matrix4(v));
		};
		unsafe { context.uniform_matrix_4_f32_slice(location, transpose, v) }
	}
}

//==============================================================================
// GL 의 시간 질의. (게임이 패스마다의 GPU 시간을 재는 길, WebGL2 의 EXT_disjoint_timer_query_webgl2 와 같은 쓰임)
// - OpenGL 이면 glow 를 그대로 부르고, 끼운 장치면 그 장치의 재기로 잇는다. 끼운 장치에서 되는 것은 TIME_ELAPSED 하나를 여닫고 뒤에 읽는 것이다. (다른 질의와 query_counter 는 OpenGL 에만 있다)
// - 잴 수 없는 장치면 supported_extensions 에 이름이 없고 create_query 가 까닭을 준다.
//==============================================================================
impl GlContext {
	//==============================================================================
	/// 끼운 장치의 GL 질의 표. (OpenGL 이면 None)
	//==============================================================================
	fn find_time_queries(&self) -> Option<&std::cell::RefCell<TimeQueryTable>> {
		match self.get_route() {
			DeviceRoute::OpenGl(_) => {
				None
			}
			DeviceRoute::Installed(installed_device) => {
				Some(installed_device.get_time_queries())
			}
		}
	}

	//==============================================================================
	/// 질의 짓기. (glow 의 같은 이름 함수, 끼운 장치면 시간 질의 하나)
	///
	/// # 돌려줌
	/// 질의. (다 쓰면 delete_query) 짓지 못하면 까닭.
	//==============================================================================
	pub unsafe fn create_query(&self) -> Result<glow::Query, String> {
		match self.find_time_queries() {
			// 웹에는 끼운 장치로 도는 게임이 없다.
			#[cfg(not(target_arch = "wasm32"))]
			Some(time_queries) if self.get_limits().has_timer => {
				Ok(time_queries.borrow_mut().create())
			}
			_ => {
				unsafe { self.request_opengl("create_query")?.create_query() }
			}
		}
	}

	//==============================================================================
	/// 질의 지우기. (glow 의 같은 이름 함수)
	///
	/// # 인자
	/// - `query`: 닫은 질의. (아직 나오지 않은 것도 된다)
	//==============================================================================
	pub unsafe fn delete_query(&self, query: glow::Query) {
		let Some(time_queries) = self.find_time_queries() else {
			unsafe { self.read_opengl("delete_query").delete_query(query) };
			return;
		};
		let timer = time_queries.borrow_mut().remove(query);
		if let Some(timer) = timer {
			self.delete_device_timer(timer);
		}
	}

	//==============================================================================
	/// 질의 열기. (glow 의 같은 이름 함수, 겹쳐 열지 못한다)
	///
	/// # 인자
	/// - `target`: 재는 것. (끼운 장치면 glow::TIME_ELAPSED 만)
	/// - `query`: 질의. (다시 열면 앞의 값은 사라진다)
	//==============================================================================
	pub unsafe fn begin_query(&self, target: u32, query: glow::Query) {
		let time_queries = match self.find_time_queries() {
			Some(time_queries) if target == glow::TIME_ELAPSED => time_queries,
			Some(_) => self.stop_opengl_only("begin_query", &format!("(대상 0x{:04X})", target)),
			None => {
				unsafe { self.read_opengl("begin_query").begin_query(target, query) };
				return;
			}
		};
		let previous_timer = time_queries.borrow_mut().take_timer(query);
		let timer = self.begin_device_timer(previous_timer);
		time_queries.borrow_mut().open(query, timer);
	}

	//==============================================================================
	/// 질의 닫기. (glow 의 같은 이름 함수)
	///
	/// # 인자
	/// - `target`: 열 때의 것.
	//==============================================================================
	pub unsafe fn end_query(&self, target: u32) {
		let Some(time_queries) = self.find_time_queries() else {
			unsafe { self.read_opengl("end_query").end_query(target) };
			return;
		};
		if target != glow::TIME_ELAPSED {
			self.stop_opengl_only("end_query", &format!("(대상 0x{:04X})", target));
		}
		let is_measured = time_queries.borrow_mut().close();
		if is_measured {
			// 적어 두기만 한 비우기도 이 재기에 든다.
			if let Some(installed_device) = self.find_installed() {
				installed_device.prepare_command();
			}
			self.end_device_timer();
		}
	}

	//==============================================================================
	/// 질의의 값 읽기. (glow 의 같은 이름 함수, 값은 get_query_parameter_u64 와 같고 32 비트를 넘으면 가장 큰 수다)
	///
	/// # 인자
	/// - `query`: 닫은 질의.
	/// - `parameter`: glow::QUERY_RESULT_AVAILABLE 이면 값이 나왔는지(1, 0), glow::QUERY_RESULT 면 값. (나노초)
	///
	/// # 돌려줌
	/// 물은 값.
	//==============================================================================
	pub unsafe fn get_query_parameter_u32(&self, query: glow::Query, parameter: u32) -> u32 {
		if self.is_opengl() {
			return unsafe { self.read_opengl("get_query_parameter_u32").get_query_parameter_u32(query, parameter) };
		}
		u32::try_from(self.read_time_query("get_query_parameter_u32", query, parameter)).unwrap_or(u32::MAX)
	}

	//==============================================================================
	/// 질의의 값 읽기. (glow 의 같은 이름 함수)
	///
	/// # 인자
	/// - `query`: 닫은 질의.
	/// - `parameter`: glow::QUERY_RESULT_AVAILABLE 이면 값이 나왔는지(1, 0), glow::QUERY_RESULT 면 값. (나노초)
	///
	/// # 돌려줌
	/// 물은 값.
	//==============================================================================
	pub unsafe fn get_query_parameter_u64(&self, query: glow::Query, parameter: u32) -> u64 {
		if self.is_opengl() {
			return unsafe { self.read_opengl("get_query_parameter_u64").get_query_parameter_u64(query, parameter) };
		}
		self.read_time_query("get_query_parameter_u64", query, parameter)
	}

	//==============================================================================
	/// 끼운 장치의 시간 질의 읽기. (열리지 않았거나 장치가 재지 못한 것은 0 으로 나온 것으로 친다)
	/// - 나오지 않은 값을 바로 물으면 OpenGL 처럼 나올 때까지 기다린다.
	//==============================================================================
	fn read_time_query(&self, function_name: &str, query: glow::Query, parameter: u32) -> u64 {
		let timer = self.find_time_queries().and_then(|time_queries| time_queries.borrow().find_timer(query));
		let Some(timer) = timer else {
			return u64::from(parameter == glow::QUERY_RESULT_AVAILABLE);
		};
		match parameter {
			glow::QUERY_RESULT_AVAILABLE => {
				u64::from(self.read_device_timer(timer).is_some())
			}
			glow::QUERY_RESULT => {
				self.read_device_timer(timer).unwrap_or_else(|| {
					unsafe {
						self.finish();
					}
					self.read_device_timer(timer).unwrap_or(0)
				})
			}
			_ => {
				self.stop_opengl_only(function_name, &format!("(이름 0x{:04X})", parameter))
			}
		}
	}
}

//==============================================================================
// GPU 시간 재기의 앞단. (프레임 프로파일러가 부른다)
//==============================================================================
impl GlContext {
	//==============================================================================
	/// GPU 시간 재기 시작. (겹쳐 재지 못한다, 다른 것을 재려면 먼저 닫는다)
	///
	/// # 인자
	/// - `previous_timer`: 다시 쓸 재기. (다 읽었거나 버릴 것, None 이면 새로 짓는다)
	///
	/// # 돌려줌
	/// 재기. (닫고 뒤에 read_device_timer 로 읽는다, 다 쓰면 delete_device_timer) 잴 수 없는 기기거나 짓지 못하면 None.
	//==============================================================================
	pub(crate) fn begin_device_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.begin_timer(previous_timer)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.prepare_frame();
				installed_device.get_device().begin_timer(previous_timer)
			}
		}
	}

	//==============================================================================
	/// GPU 시간 재기 끝.
	//==============================================================================
	pub(crate) fn end_device_timer(&self) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.end_timer();
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().end_timer();
			}
		}
	}

	//==============================================================================
	/// 잰 시간 읽기. (GPU 를 기다리지 않는다)
	///
	/// # 인자
	/// - `timer`: 닫은 재기.
	///
	/// # 돌려줌
	/// 나노초. 아직 나오지 않았으면 None. (나중에 닫은 재기가 나왔으면 앞서 닫은 것도 나와 있다)
	//==============================================================================
	pub(crate) fn read_device_timer(&self, timer: TimerHandle) -> Option<u64> {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.read_timer(timer)
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().read_timer(timer)
			}
		}
	}

	//==============================================================================
	/// 앞서 물은 뒤로 GPU 시계가 끊겼는지. (끊겼으면 기다리던 재기를 모두 버린다, 물으면 지워진다)
	///
	/// # 돌려줌
	/// 끊겼으면 true. (웹에서만 난다)
	//==============================================================================
	pub(crate) fn take_device_timer_disjoint(&self) -> bool {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.take_timer_disjoint()
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().take_timer_disjoint()
			}
		}
	}

	//==============================================================================
	/// 재기 지우기.
	///
	/// # 인자
	/// - `timer`: 닫은 재기. (아직 나오지 않은 것도 된다)
	//==============================================================================
	pub(crate) fn delete_device_timer(&self, timer: TimerHandle) {
		match self.get_route() {
			DeviceRoute::OpenGl(device) => {
				device.delete_timer(timer);
			}
			DeviceRoute::Installed(installed_device) => {
				installed_device.get_device().delete_timer(timer);
			}
		}
	}
}

//==============================================================================
/// 자리를 잡은 단계마다 GPU 메모리 셈에 바이트 적기.
//==============================================================================
fn track_texture_levels(texture: GlTexture, descriptor: &TextureDescriptor) {
	let internal_format = gldevice::read_internal_format(descriptor.format);
	for level in 0..gldevice::read_defined_level_count(descriptor) {
		let (image_target_range, depth) = gldevice::list_level_images(descriptor.shape, level);
		let [width, height] = gldevice::read_level_size(descriptor.size, level).map(|length| length as i32);
		for image_target in image_target_range {
			gpumemorytracker::set_texture_level(Some(texture), image_target, level as i32, internal_format, width, height, depth.unwrap_or(1) as i32, 0);
		}
	}
}

//==============================================================================
// GPU 메모리 셈이 지켜보는 함수. (원본 GpuMemoryTracker 가 가로채는 짓기, 지우기, 크기 정하기, 켜져 있을 때만 셈하고 꺼져 있으면 깃발 하나만 본다)
//==============================================================================
impl GlContext {
	/// 지금 묶인 텍스처. (대상에 맞는 묶음 값, 2D 는 상태 캐시가 기억한 값, 큐브의 여섯 면은 큐브 묶음)
	fn read_tracked_texture(&self, target: u32) -> Option<GlTexture> {
		match target {
			glow::TEXTURE_2D => unsafe { self.get_parameter_texture(glow::TEXTURE_BINDING_2D) },
			glow::TEXTURE_3D => unsafe { self.read_opengl("get_parameter_texture").get_parameter_texture(glow::TEXTURE_BINDING_3D) },
			glow::TEXTURE_2D_ARRAY => unsafe { self.read_opengl("get_parameter_texture").get_parameter_texture(glow::TEXTURE_BINDING_2D_ARRAY) },
			_ => unsafe { self.read_opengl("get_parameter_texture").get_parameter_texture(glow::TEXTURE_BINDING_CUBE_MAP) },
		}
	}

	//==============================================================================
	/// 렌더버퍼 만들기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 적는다)
	///
	/// # 돌려줌
	/// 새 렌더버퍼. 못 만들면 까닭.
	//==============================================================================
	#[track_caller]
	pub unsafe fn create_renderbuffer(&self) -> Result<glow::Renderbuffer, String> {
		let renderbuffer = unsafe { self.request_opengl("create_renderbuffer")?.create_renderbuffer() }?;
		gpumemorytracker::register(GpuMemoryKey::Renderbuffer(renderbuffer), GpuMemoryKind::Renderbuffer);
		Ok(renderbuffer)
	}

	//==============================================================================
	/// 렌더버퍼 지우기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 뺀다)
	///
	/// # 인자
	/// - `renderbuffer`: 지울 렌더버퍼.
	//==============================================================================
	pub unsafe fn delete_renderbuffer(&self, renderbuffer: glow::Renderbuffer) {
		self.delete_device_surface(renderbuffer);
	}

	//==============================================================================
	/// 2D 텍스처 올리기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 묶인 텍스처의 그 단계 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, border: i32, format: u32, ty: u32, pixels: glow::PixelUnpackData) {
		unsafe { self.read_opengl("tex_image_2d").tex_image_2d(target, level, internal_format, width, height, border, format, ty, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// 압축된 2D 텍스처 올리기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 묶인 텍스처의 그 단계 바이트를 블록 수로 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `image_size`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn compressed_tex_image_2d(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, border: i32, image_size: i32, pixels: &[u8]) {
		unsafe { self.read_opengl("compressed_tex_image_2d").compressed_tex_image_2d(target, level, internal_format, width, height, border, image_size, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, 0);
		}
	}

	//==============================================================================
	/// 3D 텍스처 올리기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 묶인 텍스처의 그 단계 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, pixels: glow::PixelUnpackData) {
		unsafe { self.read_opengl("tex_image_3d").tex_image_3d(target, level, internal_format, width, height, depth, border, format, ty, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}

	//==============================================================================
	/// 2D 텍스처 저장 정하기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 단계마다 절반씩 줄여 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `levels`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_storage_2d(&self, target: u32, levels: i32, internal_format: u32, width: i32, height: i32) {
		unsafe { self.read_opengl("tex_storage_2d").tex_storage_2d(target, levels, internal_format, width, height) }
		if gpumemorytracker::is_enabled() {
			let texture = self.read_tracked_texture(target);
			let mut level_width = width;
			let mut level_height = height;
			for level in 0..levels {
				gpumemorytracker::set_texture_level(texture, target, level, internal_format, level_width, level_height, 1, 0);
				level_width = (level_width >> 1).max(1);
				level_height = (level_height >> 1).max(1);
			}
		}
	}

	//==============================================================================
	/// 3D 텍스처 저장 정하기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 단계마다 절반씩 줄여 바이트를 적는다, 깊이는 TEXTURE_3D 만 줄인다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `levels`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_storage_3d(&self, target: u32, levels: i32, internal_format: u32, width: i32, height: i32, depth: i32) {
		unsafe { self.read_opengl("tex_storage_3d").tex_storage_3d(target, levels, internal_format, width, height, depth) }
		if gpumemorytracker::is_enabled() {
			let texture = self.read_tracked_texture(target);
			let mut level_width = width;
			let mut level_height = height;
			let mut level_depth = depth;
			for level in 0..levels {
				gpumemorytracker::set_texture_level(texture, target, level, internal_format, level_width, level_height, level_depth, 0);
				level_width = (level_width >> 1).max(1);
				level_height = (level_height >> 1).max(1);
				if target == glow::TEXTURE_3D {
					level_depth = (level_depth >> 1).max(1);
				}
			}
		}
	}

	//==============================================================================
	/// 밉맵 만들기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 1x1 까지 단계별 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn generate_mipmap(&self, target: u32) {
		let Some(context) = self.find_opengl() else {
			installed::generate_mipmap(self, target);
			return;
		};
		unsafe { context.generate_mipmap(target) }
		if gpumemorytracker::is_enabled() && matches!(target, glow::TEXTURE_2D | glow::TEXTURE_3D | glow::TEXTURE_2D_ARRAY | glow::TEXTURE_CUBE_MAP) {
			gpumemorytracker::set_generated_mipmap(self.read_tracked_texture(target), target);
		}
	}

	//==============================================================================
	/// 렌더버퍼 저장 정하기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 묶인 렌더버퍼의 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn renderbuffer_storage(&self, target: u32, internal_format: u32, width: i32, height: i32) {
		unsafe { self.read_opengl("renderbuffer_storage").renderbuffer_storage(target, internal_format, width, height) }
		if gpumemorytracker::is_enabled() {
			if let Some(renderbuffer) = unsafe { self.read_opengl("get_parameter_renderbuffer").get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING) } {
				let byte_count = (width.max(0) as u64) * (height.max(0) as u64) * gpumemorytracker::read_format_byte_count(internal_format, 0);
				gpumemorytracker::set_bytes(GpuMemoryKey::Renderbuffer(renderbuffer), None, byte_count);
			}
		}
	}

	//==============================================================================
	/// 멀티샘플 렌더버퍼 저장 정하기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 샘플 수를 곱한 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `samples`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn renderbuffer_storage_multisample(&self, target: u32, samples: i32, internal_format: u32, width: i32, height: i32) {
		unsafe { self.read_opengl("renderbuffer_storage_multisample").renderbuffer_storage_multisample(target, samples, internal_format, width, height) }
		if gpumemorytracker::is_enabled() {
			if let Some(renderbuffer) = unsafe { self.read_opengl("get_parameter_renderbuffer").get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING) } {
				let byte_count = (width.max(0) as u64) * (height.max(0) as u64) * gpumemorytracker::read_format_byte_count(internal_format, 0) * (samples.max(1) as u64);
				gpumemorytracker::set_bytes(GpuMemoryKey::Renderbuffer(renderbuffer), None, byte_count);
			}
		}
	}

	/// 버퍼 대상의 지금 묶인 버퍼. (대상이 아니면 None)
	fn read_tracked_buffer(&self, target: u32) -> Option<GlBuffer> {
		if self.find_installed().is_some() {
			return installed::read_bound_buffer(self, "get_parameter_buffer", target).0;
		}
		let binding = match target {
			glow::ARRAY_BUFFER => glow::ARRAY_BUFFER_BINDING,
			glow::ELEMENT_ARRAY_BUFFER => glow::ELEMENT_ARRAY_BUFFER_BINDING,
			glow::PIXEL_PACK_BUFFER => glow::PIXEL_PACK_BUFFER_BINDING,
			glow::PIXEL_UNPACK_BUFFER => glow::PIXEL_UNPACK_BUFFER_BINDING,
			glow::UNIFORM_BUFFER => glow::UNIFORM_BUFFER_BINDING,
			glow::COPY_READ_BUFFER => glow::COPY_READ_BUFFER_BINDING,
			glow::COPY_WRITE_BUFFER => glow::COPY_WRITE_BUFFER_BINDING,
			glow::TRANSFORM_FEEDBACK_BUFFER => glow::TRANSFORM_FEEDBACK_BUFFER_BINDING,
			_ => return None,
		};
		unsafe { self.read_opengl("get_parameter_buffer").get_parameter_buffer(binding) }
	}

	//==============================================================================
	/// 버퍼 크기만 정하기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 묶인 버퍼의 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `size`: glow 의 같은 인자.
	/// - `usage`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn buffer_data_size(&self, target: u32, size: i32, usage: u32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.buffer_data_size(target, size, usage) },
			None if size >= 0 => installed::define_buffer(self, "buffer_data_size", target, BufferContent::Size(size as usize), usage),
			None => {
			}
		}
		if gpumemorytracker::is_enabled() {
			if let Some(buffer) = self.read_tracked_buffer(target) {
				gpumemorytracker::set_bytes(GpuMemoryKey::Buffer(buffer), None, size.max(0) as u64);
			}
		}
	}

	//==============================================================================
	/// 버퍼 채우기. (glow 의 같은 이름, GPU 메모리 셈이 켜져 있으면 묶인 버퍼의 바이트를 적는다)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `data`: glow 의 같은 인자.
	/// - `usage`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn buffer_data_u8_slice(&self, target: u32, data: &[u8], usage: u32) {
		match self.find_opengl() {
			Some(context) => unsafe { context.buffer_data_u8_slice(target, data, usage) },
			None => installed::define_buffer(self, "buffer_data_u8_slice", target, BufferContent::Bytes(data), usage),
		}
		if gpumemorytracker::is_enabled() {
			if let Some(buffer) = self.read_tracked_buffer(target) {
				gpumemorytracker::set_bytes(GpuMemoryKey::Buffer(buffer), None, data.len() as u64);
			}
		}
	}
}

//==============================================================================
// GPU 메모리 셈이 지켜보는 웹의 이미지 원본 올리기. (원본 texImage2D, texImage3D 에 이미지, 캔버스, 비디오, ImageBitmap, ImageData 를 넘기는 꼴, 올린 크기를 센다)
//==============================================================================
#[cfg(all(target_family = "wasm", not(target_os = "emscripten")))]
impl GlContext {
	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_image_bitmap(&self, target: u32, level: i32, internal_format: i32, format: u32, ty: u32, pixels: &web_sys::ImageBitmap) {
		unsafe { self.read_opengl("tex_image_2d_with_image_bitmap").tex_image_2d_with_image_bitmap(target, level, internal_format, format, ty, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, pixels.width() as i32, pixels.height() as i32, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_image_bitmap_and_width_and_height(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, format: u32, ty: u32, pixels: &web_sys::ImageBitmap) {
		unsafe { self.read_opengl("tex_image_2d_with_image_bitmap_and_width_and_height").tex_image_2d_with_image_bitmap_and_width_and_height(target, level, internal_format, width, height, format, ty, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `canvas`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_html_canvas(&self, target: u32, level: i32, internal_format: i32, format: u32, ty: u32, canvas: &web_sys::HtmlCanvasElement) {
		unsafe { self.read_opengl("tex_image_2d_with_html_canvas").tex_image_2d_with_html_canvas(target, level, internal_format, format, ty, canvas) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, canvas.width() as i32, canvas.height() as i32, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `canvas`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_html_canvas_and_width_and_height(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, format: u32, ty: u32, canvas: &web_sys::HtmlCanvasElement) {
		unsafe { self.read_opengl("tex_image_2d_with_html_canvas_and_width_and_height").tex_image_2d_with_html_canvas_and_width_and_height(target, level, internal_format, width, height, format, ty, canvas) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_html_image(&self, target: u32, level: i32, internal_format: i32, format: u32, ty: u32, image: &web_sys::HtmlImageElement) {
		unsafe { self.read_opengl("tex_image_2d_with_html_image").tex_image_2d_with_html_image(target, level, internal_format, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, image.natural_width() as i32, image.natural_height() as i32, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_html_image_and_width_and_height(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, format: u32, ty: u32, image: &web_sys::HtmlImageElement) {
		unsafe { self.read_opengl("tex_image_2d_with_html_image_and_width_and_height").tex_image_2d_with_html_image_and_width_and_height(target, level, internal_format, width, height, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `video`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_html_video(&self, target: u32, level: i32, internal_format: i32, format: u32, ty: u32, video: &web_sys::HtmlVideoElement) {
		unsafe { self.read_opengl("tex_image_2d_with_html_video").tex_image_2d_with_html_video(target, level, internal_format, format, ty, video) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, video.video_width() as i32, video.video_height() as i32, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `video`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_html_video_and_width_and_height(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, format: u32, ty: u32, video: &web_sys::HtmlVideoElement) {
		unsafe { self.read_opengl("tex_image_2d_with_html_video_and_width_and_height").tex_image_2d_with_html_video_and_width_and_height(target, level, internal_format, width, height, format, ty, video) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `video_frame`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_video_frame(&self, target: u32, level: i32, internal_format: i32, format: u32, ty: u32, video_frame: &web_sys::VideoFrame) {
		unsafe { self.read_opengl("tex_image_2d_with_video_frame").tex_image_2d_with_video_frame(target, level, internal_format, format, ty, video_frame) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, video_frame.display_width() as i32, video_frame.display_height() as i32, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `video_frame`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_video_frame_and_width_and_height(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, format: u32, ty: u32, video_frame: &web_sys::VideoFrame) {
		unsafe { self.read_opengl("tex_image_2d_with_video_frame_and_width_and_height").tex_image_2d_with_video_frame_and_width_and_height(target, level, internal_format, width, height, format, ty, video_frame) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_image_data(&self, target: u32, level: i32, internal_format: i32, format: u32, ty: u32, pixels: &web_sys::ImageData) {
		unsafe { self.read_opengl("tex_image_2d_with_image_data").tex_image_2d_with_image_data(target, level, internal_format, format, ty, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, pixels.width() as i32, pixels.height() as i32, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `pixels`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_2d_with_image_data_and_width_and_height(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, format: u32, ty: u32, pixels: &web_sys::ImageData) {
		unsafe { self.read_opengl("tex_image_2d_with_image_data_and_width_and_height").tex_image_2d_with_image_data_and_width_and_height(target, level, internal_format, width, height, format, ty, pixels) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, 1, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d_with_image_bitmap(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, image: &web_sys::ImageBitmap) {
		unsafe { self.read_opengl("tex_image_3d_with_image_bitmap").tex_image_3d_with_image_bitmap(target, level, internal_format, width, height, depth, border, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d_with_html_canvas_element(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, image: &web_sys::HtmlCanvasElement) {
		unsafe { self.read_opengl("tex_image_3d_with_html_canvas_element").tex_image_3d_with_html_canvas_element(target, level, internal_format, width, height, depth, border, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d_with_html_image_element(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, image: &web_sys::HtmlImageElement) {
		unsafe { self.read_opengl("tex_image_3d_with_html_image_element").tex_image_3d_with_html_image_element(target, level, internal_format, width, height, depth, border, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d_with_html_video_element(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, image: &web_sys::HtmlVideoElement) {
		unsafe { self.read_opengl("tex_image_3d_with_html_video_element").tex_image_3d_with_html_video_element(target, level, internal_format, width, height, depth, border, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `video_frame`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d_with_video_frame(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, video_frame: &web_sys::VideoFrame) {
		unsafe { self.read_opengl("tex_image_3d_with_video_frame").tex_image_3d_with_video_frame(target, level, internal_format, width, height, depth, border, format, ty, video_frame) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}

	//==============================================================================
	/// glow 의 같은 이름 함수를 부르고, GPU 메모리 셈이 켜져 있으면 올린 크기의 바이트를 적는다. (웹 전용, 원본 texImage2D, texImage3D 의 이미지 원본 꼴)
	///
	/// # 인자
	/// - `target`: glow 의 같은 인자.
	/// - `level`: glow 의 같은 인자.
	/// - `internal_format`: glow 의 같은 인자.
	/// - `width`: glow 의 같은 인자.
	/// - `height`: glow 의 같은 인자.
	/// - `depth`: glow 의 같은 인자.
	/// - `border`: glow 의 같은 인자.
	/// - `format`: glow 의 같은 인자.
	/// - `ty`: glow 의 같은 인자.
	/// - `image`: glow 의 같은 인자.
	//==============================================================================
	pub unsafe fn tex_image_3d_with_image_data(&self, target: u32, level: i32, internal_format: i32, width: i32, height: i32, depth: i32, border: i32, format: u32, ty: u32, image: &web_sys::ImageData) {
		unsafe { self.read_opengl("tex_image_3d_with_image_data").tex_image_3d_with_image_data(target, level, internal_format, width, height, depth, border, format, ty, image) }
		if gpumemorytracker::is_enabled() {
			gpumemorytracker::set_texture_level(self.read_tracked_texture(target), target, level, internal_format as u32, width, height, depth, ty);
		}
	}
}

//==============================================================================
// 컴파일 시험. (안의 glow::Context 를 꺼내는 공개 길이 없는지, cargo test --doc 이 돌린다)
//==============================================================================
/// `&glow::Context` 를 받는 함수에 GlContext 를 넘기지 못한다.
/// ```compile_fail
/// fn helper(gl: &glow::Context) {
/// 	let _ = gl;
/// }
/// fn draw(graphic: &mut vanilla::Graphic) {
/// 	helper(graphic.get_gl());
/// }
/// ```
///
/// GlContext 는 glow::HasContext 를 구현하지 않는다. (트레이트로 상태 함수를 바로 부르지 못한다)
/// ```compile_fail
/// fn draw(graphic: &mut vanilla::Graphic) {
/// 	unsafe {
/// 		glow::HasContext::enable(graphic.get_gl(), glow::BLEND);
/// 	}
/// }
/// ```
///
/// Deref, AsRef 로 꺼내지 못한다.
/// ```compile_fail
/// fn draw(graphic: &mut vanilla::Graphic) {
/// 	let raw: &glow::Context = graphic.get_gl().as_ref();
/// 	let _ = raw;
/// }
/// ```
///
/// ```compile_fail
/// fn draw(graphic: &mut vanilla::Graphic) {
/// 	let raw: &glow::Context = &*graphic.get_gl();
/// 	let _ = raw;
/// }
/// ```
///
/// crate 안 길은 밖에서 보이지 않는다.
/// ```compile_fail
/// fn draw(graphic: &mut vanilla::Graphic) {
/// 	let raw: &glow::Context = graphic.get_gl().read_opengl("enable");
/// 	let _ = raw;
/// }
/// ```
///
/// 같은 이름의 고유 메서드로는 그대로 돈다. (`use glow::HasContext;` 가 없어도)
/// ```rust,no_run
/// fn helper(gl: &vanilla::GlContext) {
/// 	unsafe {
/// 		gl.enable(glow::BLEND);
/// 		gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
/// 		gl.draw_arrays(glow::TRIANGLES, 0, 3);
/// 	}
/// }
/// fn draw(graphic: &mut vanilla::Graphic) {
/// 	helper(graphic.get_gl());
/// }
/// ```
#[cfg(doctest)]
struct RawContextAccessTest;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
	use super::*;
	use std::panic::{RefUnwindSafe, UnwindSafe};

	//==============================================================================
	/// 네이티브의 GlContext 가 glow::Context 처럼 스레드 사이로 넘기고 나눌 수 있는지와, 상태 캐시가 건 스레드에서만 보이는지.
	//==============================================================================
	#[test]
	fn context_is_shared_between_threads_without_state_cache() {
		fn require_shareable<T: Send + Sync + UnwindSafe + RefUnwindSafe>() {}
		require_shareable::<glow::Context>();
		require_shareable::<GlContext>();
		let gl = crate::core::imagetexturecache::fake_gl::create_context();
		assert!(gl.read_identity().is_none(), "걸기 전에는 기억이 없다");
		glstatecache::attach(&gl);
		let identity = gl.read_identity();
		assert!(identity.is_some(), "건 스레드");
		glstatecache::attach(&gl);
		assert_eq!(gl.read_identity(), identity, "같은 컨텍스트에는 하나만 건다");
		let shared_gl: &GlContext = &gl;
		std::thread::scope(|scope| {
			scope.spawn(move || assert!(shared_gl.read_identity().is_none(), "다른 스레드"));
		});
	}
}
