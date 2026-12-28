//==============================================================================
//! 그래픽 장치. (백엔드가 구현하는 트레이트와 타입, 검사 장치, 빈 장치)
//! - 엔진 밖의 크레이트가 GraphicsDevice 를 구현해 끼우면 엔진과 게임의 그리기가 OpenGL 대신 그 장치로 간다. 게임의 코드는 그대로다. 끼우는 법과 약속은 docs/platform/external-graphics-device.md 에 모아 두었다.
//!   데스크탑은 vanilla::install_graphics_device 로, 바깥 플랫폼은 vanilla::PlatformGraphicSource::Device 로 끼운다. 저장소의 backends/metal 이 이 트레이트로 지은 백엔드의 보기다.
//!
//! # 판의 약속
//! - 백엔드는 같은 판의 엔진과 짝지어 쓴다. 의존에 판을 딱 맞춰 적는다. (`vanilla-engine = "=0.4.5"` 나 같은 tag)
//! - 이 모듈은 판이 오르면 트레이트의 함수와 구조체의 칸과 열거의 값이 늘 수 있다. 늘거나 바뀌면 UPDATE.md 에 적는다. 게임이 쓰는 다른 공개 API 는 있던 꼴을 바꾸지 않지만, 이 모듈은 그 약속에 들지 않는다.
//! - 엔진이 지어 백엔드가 읽기만 하는 구조체(TextureDescriptor, RenderState, PassDescriptor, DrawCall 같은 것)는 풀어 받을 때 `..` 를 붙이고, 열거를 가를 때는 나머지를 `_` 로 받는다. 그러면 칸이 늘어도 그대로 지어진다.
//!   백엔드가 지어 돌려주는 DeviceLimits 는 `..DeviceLimits::new_unknown()`, FormatSupport 는 `..FormatSupport::default()` 로 나머지를 채운다.
//!
//! # 엔진 안에서
//! - GlContext 가 장치 하나를 든다. 엔진은 한도와 형식을 GlContext::get_limits, GlContext::read_format_support 로 묻고, 기기에 묻는 GL 은 gldevice.rs 에만 있다.
//! - OpenGL 장치는 열거의 갈래(DeviceSlot)로 바로 부른다. 가상 호출이 없다. 끼운 장치(네이티브만)는 앞단(drawcontext.rs)이 GL 식의 호출을 모아 이 트레이트로 부른다. 부르는 차례의 약속과 한 프레임의 보기는 그 파일 머리에 있다.
//! - 여기와 types.rs 의 설명이 백엔드와 앞단 사이의 약속이다. 검사 장치(checkdevice.rs)가 아무 장치나 감싸 그것을 지키는지 본다. 빈 장치(nulldevice.rs)는 GPU 없이 답만 한다.
//! - OpenGL 장치(gldevice.rs)와 앞단은 엔진 안의 것이라 문서에 나오지 않는다.
//!
//! # 예제
//! 빈 장치에 텍스처를 짓고 판의 꼴 묻기
//! ```rust
//! use vanilla::graphicsdevice::{GraphicsDevice, MipmapFilter, NullDevice, RenderTargetAttachment, RenderTargetDescriptor, SamplerDescriptor, TextureDescriptor, TextureFormat, WrapMode};
//!
//! let device = NullDevice::new(1);
//! let sampler = SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::ClampToEdge);
//! let texture = device.create_texture(&TextureDescriptor::new_target_plane("color", TextureFormat::Rgba16Float, [64, 64], sampler)).unwrap();
//! let target = device.create_render_target(&RenderTargetDescriptor { label: "small", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).unwrap();
//! assert_eq!(device.read_target_signature(Some(target)).colors[0], Some(TextureFormat::Rgba16Float));
//! ```
//==============================================================================
/// 안의 장치에 그대로 넘기는 함수들. (감싸는 장치를 짓는 시험이 쓴다)
#[cfg(all(test, not(target_arch = "wasm32")))]
macro_rules! forward_calls {
	($($name:ident($($argument:ident: $argument_type:ty),*) $(-> $return_type:ty)?;)*) => {
		$(
			fn $name(&self, $($argument: $argument_type),*) $(-> $return_type)? {
				self.inner.$name($($argument),*)
			}
		)*
	};
}

#[cfg(all(test, target_os = "macos"))]
mod buffertests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod devicelosstests;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod checkdevice;
#[cfg(all(test, target_os = "macos"))]
mod colorencodingtests;
#[cfg(all(test, target_os = "macos"))]
mod copytests;
#[cfg(all(test, target_os = "macos"))]
mod drawstatetests;
pub(crate) mod drawcontext;
#[cfg(all(test, target_os = "macos"))]
mod drawcontexttests;
#[cfg(all(test, target_os = "macos"))]
mod drawpasstests;
#[doc(hidden)]
pub mod gldevice;
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod installedgraphic;
pub(crate) mod glrenderstate;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod nulldevice;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod replaceabledevice;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod nulldevicetests;
#[cfg(all(test, target_os = "macos"))]
mod passtests;
#[cfg(all(test, target_os = "macos"))]
mod programtests;
#[cfg(all(test, target_os = "macos"))]
mod rendertargettests;
#[cfg(not(target_arch = "wasm32"))]
pub mod shaderpack;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod shadertext;
#[cfg(all(test, target_os = "macos"))]
mod texturetests;
#[cfg(all(test, target_os = "macos"))]
mod timertests;
#[cfg(all(test, target_os = "macos"))]
mod vertexmemorytests;
pub mod types;

#[cfg(not(target_arch = "wasm32"))]
pub use checkdevice::CheckDevice;
#[cfg(not(target_arch = "wasm32"))]
pub use nulldevice::NullDevice;
pub use types::*;

//==============================================================================
/// 그래픽 장치. (백엔드가 구현하는 것 모두, GlContext 가 하나를 들고 게임은 부르지 않는다)
/// - 명령은 부른 차례가 곧 그리는 차례다. 장벽과 메모리와 동시에 도는 프레임 수는 백엔드가 스스로 정한다.
/// - 좌표는 GL 과 같다. 깊이는 -1 ~ 1, 텍스처와 판의 첫 행은 아래다.
/// - 그리기는 패스 안에서만 한다. 앞단은 패스를 열고, 그 패스에서 쓰는 것을 모두 고르고, 그 뒤로는 바뀐 것만 다시 고른다. 패스를 닫으면 고른 것이 모두 사라진다.
/// - 자원을 짓고 지우고 쓰는 것은 패스 안에서도 된다. 패스가 이미 읽은 텍스처에 쓰는 것과, 그리는 판의 텍스처에 쓰는 것은 앞단이 패스를 닫고 한다.
///   Metal 과 DirectX 12 의 백엔드는 패스 안에서 받은 텍스처 쓰기를 그 패스 앞에서 하는 옮기기로 낸다. (Metal 은 따로 연 명령 버퍼의 blit encoder, DirectX 12 는 패스 앞에 내는 명령 목록의 CopyTextureRegion) 버퍼 쓰기는 write_buffer 의 뜻대로 새 자리에 쓰고 다음 그리기부터 그 자리를 건다.
///
/// # 예제
/// 장치에 한 프레임 넘기기 (엔진의 앞단이 하는 일이다, 백엔드의 시험도 이렇게 쓴다)
/// ```rust
/// use vanilla::graphicsdevice::*;
///
/// const VERTEX_SOURCE: &str = "#version 300 es
/// in vec2 vertexPosition;
/// void main() {
/// 	gl_Position = vec4(vertexPosition, 0.0, 1.0);
/// }
/// ";
/// const FRAGMENT_SOURCE: &str = "#version 300 es
/// precision highp float;
/// uniform vec4 tint;
/// out vec4 color;
/// void main() {
/// 	color = tint;
/// }
/// ";
///
/// fn draw_triangle(device: &dyn GraphicsDevice) -> Result<(), String> {
/// 	let vertex_bytes: Vec<u8> = [-1.0f32, -1.0, 1.0, -1.0, 0.0, 1.0].iter().flat_map(|value| value.to_ne_bytes()).collect();
/// 	let vertex_buffer = device.create_buffer(&BufferDescriptor::new_filled("triangle", BufferKind::Vertex, BufferUpdate::Rarely, &vertex_bytes))?;
/// 	let mut builder = VertexInputBuilder::new();
/// 	builder.add_buffer(vertex_buffer, 8, false, [(0, VertexFormat::Float2, 0)]);
/// 	let vertex_input = device.create_vertex_input(&builder.get_descriptor())?;
/// 	let program = device.create_program(&ProgramDescriptor { label: "tint", vertex_source: VERTEX_SOURCE, fragment_source: FRAGMENT_SOURCE, attribute_locations: &[("vertexPosition", 0)], uniform_blocks: &[], is_deferred: false })?;
/// 	let tint = device.find_uniform(program, "tint").ok_or("no tint")?;
///
/// 	device.begin_frame([320, 180]).map_err(|error| format!("{:?}", error))?;
/// 	let mut color_actions = [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT];
/// 	color_actions[0].0 = LoadAction::Clear;
/// 	device.begin_pass(&PassDescriptor {
/// 		label: "Screen",
/// 		target: None,
/// 		color_actions,
/// 		clear_colors: [[0.0; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
/// 		depth_actions: (LoadAction::Clear, StoreAction::Store),
/// 		stencil_actions: (LoadAction::Clear, StoreAction::Store),
/// 		clear_depth: 1.0,
/// 		clear_stencil: 0,
/// 	});
/// 	let state = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false };
/// 	device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state, target: device.read_target_signature(None) })?;
/// 	device.set_vertex_input(Some(vertex_input));
/// 	device.set_viewport([0, 0, 320, 180]);
/// 	device.write_uniform(program, &tint, UniformValue::Float(4, &[1.0, 0.5, 0.0, 1.0]));
/// 	device.draw(&DrawCall { is_indexed: false, first: 0, count: 3, instance_count: 1 });
/// 	device.end_pass();
/// 	device.end_frame().map_err(|error| format!("{:?}", error))
/// }
///
/// // The check device stops at the first broken promise.
/// let device = CheckDevice::new(Box::new(NullDevice::new(1)));
/// draw_triangle(&device).unwrap();
/// ```
//==============================================================================
pub trait GraphicsDevice {
	//==============================================================================
	/// 장치의 이름. ("opengl" 같은 것, 오류 글에 쓴다)
	///
	/// # 돌려줌
	/// 이름. (짧은 영문 소문자)
	//==============================================================================
	fn get_name(&self) -> &str;

	//==============================================================================
	/// 한도와 기능. (처음 물을 때 읽고 기억한다)
	///
	/// # 돌려줌
	/// 한도와 기능. (장치가 사는 동안 바뀌지 않는다)
	//==============================================================================
	fn get_limits(&self) -> &DeviceLimits;

	//==============================================================================
	/// 형식 하나로 할 수 있는 일. (처음 물을 때 읽고 기억한다)
	///
	/// # 인자
	/// - `format`: 물을 형식.
	///
	/// # 돌려줌
	/// 할 수 있는 일. (받지 않는 형식이면 모두 거짓이고 표본 수가 빈 것)
	//==============================================================================
	fn read_format_support(&self, format: TextureFormat) -> FormatSupport;

	// 자원. (지우면 이름은 바로 죽고, 메모리는 GPU 가 다 쓴 뒤 백엔드가 놓는다)
	//==============================================================================
	/// 텍스처 짓기.
	/// - 렌더 판에 붙이거나 옮겨 쓰는 텍스처(is_render_target, is_copied)는 initial_data 가 채우지 않은 모든 단계와 층이 WebGL 처럼 색 0, 깊이 1, 스텐실 0 이다. 그래서 막 지은 판을 Load 로 열어도 어느 백엔드에서나 같다. 판에 붙이지 않고 밉맵을 짓는 텍스처(is_mipmap_generated)의 아래 단계는 generate_mipmap 이 채우므로 여기 들지 않는다. 비울 것이 있는지는 TextureDescriptor::needs_clear 가 알려 준다.
	/// - 읽기만 하는 텍스처에서 initial_data 를 주지 않은 자리의 내용은 정해지지 않는다. 쓴 뒤에 읽는다.
	/// - 메모리를 비워 주지 않는 그래픽 API 의 백엔드는 지을 때 한 번 비운다. Metal 은 비우며 여는 빈 패스, DirectX 12 는 ClearRenderTargetView 와 ClearDepthStencilView, Vulkan 은 vkCmdClearColorImage 와 vkCmdClearDepthStencilImage, 데스크탑 OpenGL 은 glClearBuffer 다. 브라우저의 WebGL2 는 스스로 비운다.
	///
	/// # 인자
	/// - `descriptor`: 지을 텍스처.
	///
	/// # 돌려줌
	/// 텍스처의 손잡이. (살아 있는 다른 텍스처와 번호가 겹치지 않는다) 받지 않는 형식이나 크기면 까닭. (멈추지 않는다, 엔진이 다른 형식으로 물러설 수 있다)
	//==============================================================================
	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String>;

	//==============================================================================
	/// 텍스처의 한 네모에 바이트 쓰기. (첫 행이 아래, format 은 바이트의 형식(TextureData 와 같다), row_byte_count 는 행 하나의 바이트이고 압축 형식은 블록 한 줄)
	/// - 패스 안에서도 온다. 그 패스의 그리기가 이미 읽은 텍스처나 그 패스가 그리는 판의 텍스처면 앞단이 먼저 패스를 닫으므로, 백엔드는 대개 쓰기를 그 패스 앞으로 보내도 된다.
	/// - 앞으로 보내면 안 되는 때가 하나 있다. 아직 내지 않은 같은 명령 묶음의 앞선 패스나 옮기기가 이 텍스처를 읽었거나 쓴 때다. 명령 묶음의 맨 앞으로 보내면 앞선 패스가 쓰기 뒤의 내용을 읽거나, 앞선 패스가 그린 것이 쓴 것을 덮는다. 그때는 연 패스를 끊고(내용을 남기고 닫고) 그 자리에서 쓴 뒤 다음 그리기에서 이어 연다. backends/metal 은 자원마다 마지막으로 쓴 명령 묶음의 번호를 적어 가른다.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `region`: 쓸 네모. (밉 단계와 장까지)
	/// - `format`: 바이트의 형식. (TextureData::format 의 약속과 같다)
	/// - `bytes`: 바이트. (마지막 행은 네모의 너비까지만 있을 수 있다)
	/// - `row_byte_count`: 한 행에서 다음 행까지의 바이트. (네모의 너비보다 넓을 수 있다)
	//==============================================================================
	fn write_texture(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize);

	//==============================================================================
	/// 텍스처에 붙은 샘플러 바꾸기. (패스 안에서도 된다, 연 패스의 유닛에 고른 텍스처면 앞단이 다음 그리기 앞에 set_texture 로 다시 고른다)
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `sampler`: 새 값.
	//==============================================================================
	fn set_texture_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor);

	//==============================================================================
	/// 0 단계로 나머지 밉 단계 짓기. (프레임 안, 패스 밖에서 부른다)
	/// - 게임이 GL 식으로 청할 수도 있어, 쓰임에 is_mipmap_generated 가 없어도 단계가 둘 이상이고 압축하지 않은 텍스처면 온다. DirectX 12 의 백엔드는 그런 텍스처를 모두 렌더 판이나 UAV 로 쓸 수 있게 짓는다.
	///
	/// # 인자
	/// - `texture`: 텍스처. (선형으로 거르고 그릴 수 있는 형식)
	//==============================================================================
	fn generate_mipmap(&self, texture: TextureHandle);

	//==============================================================================
	/// 텍스처 지우기.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	//==============================================================================
	fn delete_texture(&self, texture: TextureHandle);

	//==============================================================================
	/// 유닛에 따로 묶을 샘플러 짓기.
	///
	/// # 인자
	/// - `sampler`: 샘플러의 값.
	///
	/// # 돌려줌
	/// 샘플러의 손잡이. 짓지 못하면 까닭.
	//==============================================================================
	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String>;

	//==============================================================================
	/// 샘플러 지우기.
	///
	/// # 인자
	/// - `sampler`: 샘플러.
	//==============================================================================
	fn delete_sampler(&self, sampler: SamplerHandle);

	//==============================================================================
	/// 버퍼 짓기. (initial_bytes 를 주지 않은 버퍼의 내용은 정해지지 않는다)
	///
	/// # 인자
	/// - `descriptor`: 지을 버퍼.
	///
	/// # 돌려줌
	/// 버퍼의 손잡이. (0x8000_0000 아래의 번호) 짓지 못하면 까닭.
	//==============================================================================
	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String>;

	//==============================================================================
	/// 버퍼의 한 자리에 바이트 쓰기. (앞서 맡긴 그리기는 쓰기 전의 내용을 읽는다)
	/// - is_rest_discarded 면 앞의 내용을 버리고 버퍼가 이 바이트만 담는다. byte_offset 은 0 이고, 크기가 지을 때와 달라도 된다. GPU 가 읽는 중이면 기다리지 않고 새 저장소를 잡는다.
	/// - 시작 자리와 길이는 아무 바이트나 된다. 옮기기에 4 바이트 맞춤이 필요한 백엔드(맥의 Metal)는 스스로 맞춘다.
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	/// - `byte_offset`: 쓰기 시작하는 자리. (바이트)
	/// - `bytes`: 쓸 바이트.
	/// - `is_rest_discarded`: 이 바이트만 남기고 앞의 내용을 버리는지. (그러면 버퍼의 크기가 이 길이가 된다)
	//==============================================================================
	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool);

	//==============================================================================
	/// 버퍼의 모든 내용을 기다려 읽기. (프레임 안, 패스 밖에서 부른다, 자주 부르지 않는다)
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	///
	/// # 돌려줌
	/// 버퍼의 크기만큼의 바이트.
	//==============================================================================
	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8>;

	//==============================================================================
	/// 버퍼 지우기.
	///
	/// # 인자
	/// - `buffer`: 버퍼.
	//==============================================================================
	fn delete_buffer(&self, buffer: BufferHandle);

	//==============================================================================
	/// 정점 묶음 짓기. (버퍼의 내용은 그리는 순간의 것을 읽는다)
	/// - 게임이 GL 식으로 지은 버텍스 어레이도 앞단이 여기로 짓는다. 색인의 폭이 묶음에 있으므로, 한 버텍스 어레이를 두 폭으로 그리면 둘이 온다.
	///
	/// # 인자
	/// - `descriptor`: 지을 정점 묶음.
	///
	/// # 돌려줌
	/// 정점 묶음의 손잡이. (0x8000_0000 아래의 번호) 짓지 못하면 까닭.
	//==============================================================================
	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String>;

	//==============================================================================
	/// 지은 묶음에 칸과 속성 더하기. (descriptor 의 칸은 묶음의 칸 뒤에 잇고, 이미 있는 속성 자리는 새것으로 바꾸고, 색인 버퍼는 보지 않는다. 꼴 번호가 바뀐다)
	///
	/// # 인자
	/// - `vertex_input`: 고칠 정점 묶음.
	/// - `descriptor`: 더할 칸과 속성. (속성의 칸 번호는 이 서술자 안의 차례다)
	//==============================================================================
	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor);

	//==============================================================================
	/// 묶음의 칸 하나가 읽을 버퍼와 시작 자리 바꾸기. (바이트, 꼴 번호는 그대로)
	/// - 그리기마다 불러도 되는 가벼운 길이다. 큰 버퍼 하나에 인스턴스를 이어 담고 그리기마다 시작 자리만 옮길 때 묶음을 새로 짓지 않고 이것을 부른다.
	///   백엔드는 그릴 때 정점 버퍼와 그 시작 자리를 넘긴다. (Metal 의 setVertexBuffer 의 offset, DirectX 12 의 정점 버퍼 보기, OpenGL 은 그 칸의 속성 자리를 다시 건다)
	///
	/// # 인자
	/// - `vertex_input`: 고칠 정점 묶음.
	/// - `buffer_slot`: 바꿀 칸.
	/// - `buffer`: 새 버퍼.
	/// - `byte_offset`: 버퍼 안의 시작 자리. (바이트, 4 의 배수)
	//==============================================================================
	fn set_vertex_buffer(&self, vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize);

	//==============================================================================
	/// 묶음의 색인 버퍼 바꾸기. (None 이면 뺀다, 꼴 번호는 그대로)
	///
	/// # 인자
	/// - `vertex_input`: 고칠 정점 묶음.
	/// - `index`: 새 색인 버퍼와 색인의 폭. (None 이면 뺀다)
	//==============================================================================
	fn set_index_buffer(&self, vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>);

	//==============================================================================
	/// 정점 묶음의 꼴 번호. (속성과 걸음이 같으면 같은 번호이고 1 부터다, PipelineDescriptor 의 vertex_layout, 장치가 모르는 묶음이면 0)
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음.
	///
	/// # 돌려줌
	/// 꼴 번호. (속성의 차례는 꼴에 들지 않는다)
	//==============================================================================
	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32;

	//==============================================================================
	/// 정점 묶음 지우기.
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음.
	//==============================================================================
	fn delete_vertex_input(&self, vertex_input: VertexInputHandle);

	//==============================================================================
	/// 표면 짓기. (멀티샘플 판과 셰이더가 읽지 않는 깊이 판)
	/// - 처음 내용은 모든 표본이 WebGL 처럼 색 0, 깊이 1, 스텐실 0 이다. 백엔드가 지을 때 한 번 비운다. (create_texture 와 같다)
	///
	/// # 인자
	/// - `descriptor`: 지을 표면.
	///
	/// # 돌려줌
	/// 표면의 손잡이. 받지 않는 형식이나 표본 수면 까닭.
	//==============================================================================
	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String>;

	//==============================================================================
	/// 표면의 실제 표본 수. (청한 수를 그대로 받지 않는 기기는 더 크게 짓는다. 처음 물을 때 한 번 읽는다, 멀티샘플이 아니면 1)
	///
	/// # 인자
	/// - `surface`: 표면.
	///
	/// # 돌려줌
	/// 지은 표본 수. (청한 수 이상)
	//==============================================================================
	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32;

	//==============================================================================
	/// 표면 지우기.
	///
	/// # 인자
	/// - `surface`: 표면.
	//==============================================================================
	fn delete_surface(&self, surface: SurfaceHandle);

	//==============================================================================
	/// 렌더 판 짓기. (그릴 수 있는 짝인지는 보지 않는다, 물러설 길이 있는 쪽이 check_render_target 으로 묻는다)
	/// - 그리는 판에 붙이는 텍스처는 is_render_target 으로 지은 것이다. 옮기고 읽기만 하는 판이면 is_copied 로 지은 것도 붙인다. 붙인 것들은 크기와 표본 수가 같다. 판을 그리거나 옮기거나 읽을 때까지 붙인 것이 살아 있다.
	///
	/// # 인자
	/// - `descriptor`: 지을 판.
	///
	/// # 돌려줌
	/// 판의 손잡이. 짓지 못하면 까닭.
	//==============================================================================
	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String>;

	//==============================================================================
	/// 기기가 그 판의 붙인 것들에 그릴 수 있는지. (없으면 까닭)
	/// - GL 은 GPU 를 기다릴 수 있다. 지은 뒤 한 번만 묻고, 프레임마다 묻지 않는다.
	///
	/// # 인자
	/// - `render_target`: 판.
	///
	/// # 돌려줌
	/// 그릴 수 있으면 Ok, 아니면 까닭.
	//==============================================================================
	fn check_render_target(&self, render_target: RenderTargetHandle) -> Result<(), String>;

	//==============================================================================
	/// 색 판에 붙은 텍스처의 단계와 면 바꾸기. (attachment_index 는 색 판 번호, None 이면 뗀다)
	///
	/// # 인자
	/// - `render_target`: 판. (연 패스가 그리는 판이 아니다)
	/// - `attachment_index`: 색 판의 번호.
	/// - `view`: 붙일 텍스처의 한 장. (None 이면 뗀다)
	//==============================================================================
	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>);

	//==============================================================================
	/// 판의 꼴. (형식과 표본 수, None 이면 화면)
	/// - 장치가 지은 판은 기억으로 답한다. 화면은 처음 물을 때 한 번 읽고 기억한다.
	/// - 장치가 모르는 판(게임이 GL 로 지은 것, OpenGL 장치에만 있다)은 부를 때마다 GL 에 물어 답하므로 GPU 를 기다릴 수 있다.
	///
	/// # 인자
	/// - `render_target`: 판. (None 이면 화면)
	///
	/// # 돌려줌
	/// 판의 꼴. (붙은 것이 없는 자리는 None)
	//==============================================================================
	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature;

	//==============================================================================
	/// 렌더 판 지우기. (붙은 텍스처와 표면은 그대로 둔다)
	///
	/// # 인자
	/// - `render_target`: 판.
	//==============================================================================
	fn delete_render_target(&self, render_target: RenderTargetHandle);

	// 셰이더와 파이프라인.
	//==============================================================================
	/// 프로그램 짓기. (짓지 못하면 지은 것을 스스로 지우고 까닭을 준다)
	/// - is_deferred 가 아니면 다 지어 결과까지 보고 돌아온다. is_deferred 면 맡기기만 하고 셰이더가 틀린 것도 알리지 않는다. finish_program 이 알린다.
	/// - Metal 과 DirectX 12 의 백엔드는 두 글의 해시로 구운 꾸러미에서 찾는다. 없으면 여기서(맡기기면 finish_program 에서) 까닭을 준다.
	///   맡기기는 셰이더의 마지막 컴파일을 뒤 스레드에 시작만 시킨다. (Metal 은 MSL 이나 metallib 를 뒤 스레드에서 짓고, DirectX 12 는 꾸러미의 DXIL 이 이미 지은 것이라 컴파일이 없다)
	///   맡기기든 아니든, 꾸러미에 그 짝으로 그린 파이프라인(ShaderPackPair::pipelines)이 적혀 있으면 뒤 스레드에서 짓기 시작한다. 처음 그리는 순간에 서지 않게 하는 것이고, 돌아올 때 끝나 있지 않아도 된다.
	///
	/// # 인자
	/// - `descriptor`: 지을 프로그램.
	///
	/// # 돌려줌
	/// 프로그램의 손잡이. 짓지 못하면 까닭. (어느 셰이더인지 알 수 있게 서술자의 이름을 담는다)
	//==============================================================================
	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String>;

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (기다리지 않는다, 잘 지었는지는 finish_program 이 알린다)
	/// - 꾸러미에 적힌 파이프라인을 미리 짓는 백엔드는 그것까지 다 지어야 참이다. 로딩 동안 이 답을 기다린 게임(ShaderWarmer, ToonRenderer::prewarm_draw_queue 같은 것)이 처음 그릴 때 서지 않는다. 먼저 finish_program 을 부르면 셰이더만 기다린다.
	/// - 맡기지 않았거나 이미 끝낸 프로그램이면 참이다. 뒤에서 짓지 못하는 장치(한도의 has_parallel_program_build 가 거짓)도 늘 참이라, 부르는 쪽은 기다리지 않고 finish_program 으로 간다.
	/// - 참은 다시 거짓이 되지 않는다. 장치를 잃어 사라진 프로그램도 참이다. (finish_program 이 까닭을 준다)
	///
	/// # 인자
	/// - `program`: 프로그램.
	///
	/// # 돌려줌
	/// 끝났으면 true.
	//==============================================================================
	fn is_program_built(&self, program: ProgramHandle) -> bool;

	//==============================================================================
	/// 맡긴 짓기 끝내기. (끝날 때까지 기다린다, 맡기지 않았거나 이미 끝냈으면 하는 일이 없다)
	/// - 지을 때 준 유니폼 블록을 여기서 잇는다. 짓지 못했으면 프로그램을 지우고 create_program 과 같은 글의 까닭을 준다.
	///
	/// # 인자
	/// - `program`: 프로그램.
	///
	/// # 돌려줌
	/// 지었으면 Ok, 아니면 까닭. (프로그램은 지워진다)
	//==============================================================================
	fn finish_program(&self, program: ProgramHandle) -> Result<(), String>;

	//==============================================================================
	/// 다 지은 프로그램의 유니폼 블록 하나를 묶는 번호에 잇기. (그 이름의 블록이 없으면 하는 일이 없다)
	/// - Metal 과 DirectX 12 의 백엔드는 되비추기 자료에서 블록을 찾아 프로그램마다의 표(블록의 버퍼 자리와 묶는 번호)에 적고, 그릴 때 set_uniform_buffer 로 고른 버퍼를 그 자리에 건다.
	///
	/// # 인자
	/// - `program`: 프로그램.
	/// - `block_name`: 셰이더 글의 유니폼 블록 이름.
	/// - `block_binding`: 이을 번호. (set_uniform_buffer 의 block_binding)
	//==============================================================================
	fn set_program_uniform_block(&self, program: ProgramHandle, block_name: &str, block_binding: u32);

	//==============================================================================
	/// 정점 속성의 자리 찾기. (셰이더가 쓰지 않으면 None)
	/// - Metal 과 DirectX 12 의 백엔드는 되비추기 자료의 속성 이름으로 답한다. attribute_locations 로 준 이름은 그 자리이고, 주지 않은 이름은 꾸러미를 구울 때 정한 자리다.
	///
	/// # 인자
	/// - `program`: 프로그램.
	/// - `name`: 셰이더 글의 속성 이름.
	///
	/// # 돌려줌
	/// 속성의 자리. (행렬이면 첫 열의 자리)
	//==============================================================================
	fn find_attribute(&self, program: ProgramHandle, name: &str) -> Option<u32>;

	//==============================================================================
	/// 셰이더가 정수(int, uint, 그 벡터)로 읽는 정점 속성의 이름. (정점 묶음의 형식을 고를 때, 차례는 정해지지 않는다)
	/// - Metal 과 DirectX 12 의 백엔드는 되비추기 자료의 속성 타입으로 답한다.
	///
	/// # 인자
	/// - `program`: 프로그램.
	///
	/// # 돌려줌
	/// 속성의 이름들.
	//==============================================================================
	fn list_integer_attributes(&self, program: ProgramHandle) -> Vec<String>;

	//==============================================================================
	/// 셰이더가 읽는 샘플러의 이름과 텍스처의 꼴. (차례는 정해지지 않는다, 배열은 하나로 모은다)
	/// - 앞단이 꼴이 다른 텍스처가 함께 묶인 유닛에서 어느 것을 넘길지 고를 때 프로그램마다 한 번 묻는다. GL 식으로 그린 큐브맵과 2D 가 같은 유닛을 번갈아 쓰면 그렇게 된다.
	/// - Metal 과 DirectX 12 의 백엔드는 되비추기 자료의 텍스처 타입으로 답한다.
	///
	/// # 인자
	/// - `program`: 프로그램.
	///
	/// # 돌려줌
	/// 샘플러들.
	//==============================================================================
	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler>;

	//==============================================================================
	/// 유니폼의 자리 찾기. (셰이더가 쓰지 않으면 None)
	/// - Metal 과 DirectX 12 의 백엔드는 되비추기 자료에서 찾은 유니폼의 번호를 자리에 담는다. (느슨한 유니폼을 모은 블록 안의 시작 자리와 타입, 샘플러면 텍스처 유닛을 적어 둘 칸)
	///
	/// # 인자
	/// - `program`: 프로그램.
	/// - `name`: 유니폼의 이름. (GL 의 꼴, `lights[1].color`, `offsets[2]`)
	///
	/// # 돌려줌
	/// 유니폼의 자리. (번호의 뜻은 장치가 정한다, DeviceUniformLocation 으로 짓는다)
	//==============================================================================
	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<UniformLocationHandle>;

	//==============================================================================
	/// 유니폼 하나 쓰기. (다음 그리기부터 듣는다, 패스 안에서도 밖에서도 된다, 프로그램이 쓰는 중이 아니어도 되고 값은 다시 쓸 때까지 그 프로그램에 남는다)
	/// - OpenGL 은 쓰는 중이 아니면 그 프로그램을 쓰게 하고 그대로 둔다. 연 패스의 프로그램은 다음 그리기 앞에 되돌린다.
	/// - 값의 타입과 성분 수는 셰이더의 선언과 같다. (bool 은 실수와 두 정수 모두 된다, 다르면 쓰이지 않는다. 부호 없는 정수에 Int 를 주는 것도 다른 것이다) 배열을 넘는 원소는 버린다.
	/// - Metal 과 DirectX 12 의 백엔드는 프로그램마다의 그림자 블록에 적고, 바뀐 블록을 다음 그리기 앞에 유니폼 고리에 올린다. 앞서 맡긴 그리기는 쓰기 전의 값을 읽는다.
	///
	/// # 인자
	/// - `program`: 프로그램.
	/// - `location`: 이 프로그램에서 find_uniform 이 준 자리.
	/// - `value`: 값. (샘플러면 텍스처 유닛의 번호)
	//==============================================================================
	fn write_uniform(&self, program: ProgramHandle, location: &UniformLocationHandle, value: UniformValue);

	//==============================================================================
	/// 프로그램 지우기. (짓는 중이어도, 쓰는 중이어도 된다. 이름은 바로 죽고, 짓던 것과 앞서 맡긴 그리기가 읽는 것은 백엔드가 뒤에 놓는다)
	///
	/// # 인자
	/// - `program`: 프로그램.
	//==============================================================================
	fn delete_program(&self, program: ProgramHandle);

	//==============================================================================
	/// 파이프라인 미리 짓기. (패스 밖에서 부른다, 짓지 못하면 다음 set_pipeline 이 까닭을 준다)
	/// - OpenGL 은 그리는 순간의 상태로 그려 하는 일이 없다.
	/// - 앞단은 부르지 않는다. 미리 짓기는 꾸러미에 적힌 파이프라인으로 백엔드가 스스로 한다. 장치를 직접 다루는 도구와 시험이 부른다.
	/// - Metal 과 DirectX 12 의 백엔드는 뒤 스레드에 짓기를 맡기고 서술자를 열쇠로 넣어 둔다. (newRenderPipelineStateWithDescriptor 의 completionHandler 꼴, 작업 스레드의 CreateGraphicsPipelineState) 깊이와 스텐실은 Metal 에서 따로 짓는 MTLDepthStencilState 다.
	///
	/// # 인자
	/// - `descriptor`: 뒤에 set_pipeline 으로 고를 파이프라인.
	//==============================================================================
	fn prepare_pipeline(&self, descriptor: &PipelineDescriptor);

	// 프레임과 패스.
	//==============================================================================
	/// 프레임 열기. (앞 프레임을 기다리는 유일한 자리, screen_size 는 화면의 픽셀이고 바뀌었으면 화면 판을 다시 짓는다)
	/// - 첫 프레임 앞(엔진과 게임의 init)이나 프레임 사이에 그리면 앞단이 그 자리에서 연다. 자원을 짓고 쓰는 것은 프레임 밖에서도 온다.
	/// - 화면의 내용은 앞 프레임의 것이 남지 않는다. (정해지지 않은 채로 연다) 앞단은 화면을 비우지 않은 자리도 Load 로 열 수 있다. 백엔드는 이 프레임에 아직 쓰지 않은 화면을 Load 로 열면 읽어 들이지 않아도 된다. 함께 온 백엔드는 그때 색 0, 깊이 1, 스텐실 0 으로 비우며 연다.
	/// - ScreenOutdated 를 주면 앞단이 같은 크기로 한 번 더 부른다. 그때 화면 판을 다시 짓는다.
	/// - OpenGL 은 기다리지 않는다. 걸린 것의 기억을 모두 잊어 프레임의 첫 그리기가 모두 다시 건다. (프레임 사이에 플랫폼과 게임이 GL 을 부를 수 있다) 컨텍스트를 잃은 동안이면 DeviceLost 다.
	/// - Metal 은 동시에 도는 프레임 수를 세마포어로 막고 CAMetalLayer 의 nextDrawable 을 받는다. DirectX 12 는 그 프레임 자리의 펜스를 기다리고, 창의 크기가 바뀌었으면 ResizeBuffers 를 부른다.
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (픽셀, 늘 1 이상이다. 최소화한 창이면 앞의 크기가 온다)
	///
	/// # 돌려줌
	/// 열었으면 Ok. 화면 판이 낡아 다시 지어야 하면 ScreenOutdated, 장치를 잃었으면 DeviceLost. (잃은 장치는 엔진이 버리고 새것을 짓는다, 두 번 이어 ScreenOutdated 를 주어도 같다)
	//==============================================================================
	fn begin_frame(&self, screen_size: [u32; 2]) -> Result<(), DeviceError>;

	//==============================================================================
	/// 프레임 닫기. (명령을 내고 화면을 넘긴다, 패스를 모두 닫은 뒤에 부른다)
	/// - 그 프레임에 화면(target 이 None)의 패스를 열었거나, 화면으로 옮기거나(blit) 푼(resolve_target) 적이 있을 때만 화면을 넘긴다. 크기가 바뀌어 앞단이 닫은 프레임이나, 그리지 않은 프레임이 빈 화면을 내지 않게 한다.
	/// - OpenGL 은 화면을 넘기지 않는다. 창을 쥔 플랫폼이 넘긴다. (swap_buffers, 웹은 브라우저) 웹에서 지우기를 미룬 프로그램 가운데 링크가 끝난 것을 여기서 지운다. VANILLA_GL_STATE_CHECK=1 이면 쌓인 GL 오류를 표준 오류에 적는다.
	/// - Metal 은 명령 버퍼에 presentDrawable 을 넣고 commit 하고, DirectX 12 는 ExecuteCommandLists 뒤에 Present 와 펜스의 Signal 을 부른다. 지운 자원의 메모리는 그 펜스가 지난 뒤에 놓는다.
	///
	/// # 돌려줌
	/// 닫았으면 Ok. ScreenOutdated 는 다음 begin_frame 에서 다시 지으면 되어 앞단이 넘어가고, DeviceLost 면 엔진이 이 장치를 버리고 새것을 짓는다.
	//==============================================================================
	fn end_frame(&self) -> Result<(), DeviceError>;

	//==============================================================================
	/// 장치를 일부러 잃게 하기. (검증용, 환경 변수 VANILLA_GRAPHICS_DEVICE_LOSE_FRAME 이 부른다)
	/// - 부른 뒤에는 이 프레임의 end_frame 이나 다음 begin_frame 이 DeviceLost 를 주어야 한다. 구현하지 않으면 엔진이 잃은 척한다.
	///
	/// # 돌려줌
	/// 잃었으면 true. (처음 구현은 false)
	//==============================================================================
	#[doc(hidden)]
	fn lose_device(&self) -> bool {
		false
	}

	//==============================================================================
	/// 맡긴 명령을 GPU 로 보내기. (기다리지 않는다, 패스 밖에서 부른다)
	/// - 그리지 않는 프레임에도 맡긴 일이 나아가게 한다. OpenGL 은 뒤에서 짓는 프로그램의 컴파일과 링크도 명령이라 이것으로 시작된다.
	/// - Metal 과 DirectX 12 의 백엔드는 모아 둔 명령을 낸다. (명령 버퍼의 commit, ExecuteCommandLists) 프로그램 짓기는 명령이 아니라 이것과 상관없이 나아간다.
	//==============================================================================
	fn flush(&self);

	//==============================================================================
	/// 패스 열기. (한 번에 하나만 연다)
	/// - Clear 는 판 전체를 비운다. 앞서 고른 가위와 쓰기 마스크에 걸리지 않는다. 색 판마다 제 색으로 비우고, 정수 판은 색의 값을 정수로 바꿔 채운다.
	/// - 연 패스는 비어 있다. 파이프라인, 정점 묶음, 텍스처, 유니폼 버퍼, 고정 정점 속성, 뷰포트를 그 패스에서 쓰기 전에 고른다. 가위는 꺼져 있고 스텐실 기준값과 섞기 색은 0 이다.
	///   같은 판의 패스를 닫았다가 Load 로 다시 열어도 앞 패스에서 고른 것은 이어지지 않는다. (유니폼의 값은 프로그램의 것이라 남는다)
	///   한 번도 고르지 않은 고정 정점 속성은 (0, 0, 0, 1) 이고, 한 번도 고르지 않은 유닛은 비어 있다. 앞선 패스에서 고른 적이 있는 것은 패스마다 다시 고른다. (OpenGL 은 앞 패스의 것이 남아 있다)
	/// - 되먹임: 그리는 색 판의 장은 쓰지 않는 색 판이라도 그 패스의 그리기가 읽지 않는다. 깊이 판의 텍스처는 그 패스가 깊이와 스텐실을 처음부터 끝까지 쓰지 않을 때만 읽는다. (비우며 여는 것과 clear_rect 도 쓰는 것이다) 같은 텍스처의 다른 밉 단계는 읽을 단계(level_range)를 좁혀 두고 읽는다.
	/// - Metal 은 패스 하나가 MTLRenderCommandEncoder 하나다. 새 encoder 는 비어 있어 받은 것을 그대로 건다. 비우기와 남기기는 MTLRenderPassDescriptor 의 loadAction 과 storeAction 이다.
	/// - DirectX 12 는 명령 목록의 상태가 패스를 넘어 남는다. 백엔드는 패스를 열 때 제 기억을 비우고, 가위를 판 전체로, OMSetStencilRef 와 OMSetBlendFactor 를 0 으로 건다. 비우기는 ClearRenderTargetView 와 ClearDepthStencilView, 버리기는 DiscardResource 다.
	/// - OpenGL 은 상태가 남는 기계라, 걸린 것을 기억해 두고 새로 고른 것 가운데 다른 것만 건다.
	///
	/// # 인자
	/// - `descriptor`: 열 패스.
	//==============================================================================
	fn begin_pass(&self, descriptor: &PassDescriptor);

	//==============================================================================
	/// 패스 닫기. (StoreAction::Discard 인 판의 내용은 정해지지 않는다, 멀티샘플 판을 풀면서 닫는 것은 resolve_target 이다)
	/// - OpenGL 은 청한 판이 있고 기기가 지원할 때만 glInvalidateFramebuffer 를 부른다. 이 부르기가 오히려 느린 기기가 있어 장치가 스스로 정해 부르지 않는다.
	//==============================================================================
	fn end_pass(&self);

	// 패스 안. (앞단이 바뀐 것만 부른다, 패스가 열려 있지 않으면 멈춘다)
	//==============================================================================
	/// 파이프라인 고르기. (짓지 못하면 까닭, 맡긴 채인 프로그램이면 끝날 때까지 기다린다)
	/// - 정점 묶음의 꼴과 판의 꼴이 맞는지는 보지 않는다. 서술자의 vertex_layout 과 target 은 Metal 과 DirectX 12 의 백엔드가 파이프라인을 짓고 찾는 데 쓴다.
	/// - 앞단이 맞춰 준다: target 은 연 판의 꼴이고, 그리는 색 판(color_attachment_mask)에는 붙은 것이 있고 조각 셰이더의 출력과 정수인지가 같다. (출력이 없으면 그 색 판의 내용은 정해지지 않는다) 섞기는 섞을 수 있는 형식에만, 깊이와 스텐실은 그 판이 있을 때만 켠다. 점을 그리면 셰이더가 gl_PointSize 를 쓴다.
	/// - OpenGL 은 프로그램을 쓰고 RenderState 에서 바뀐 것만 건다. Metal 은 setRenderPipelineState, setDepthStencilState, setCullMode, setFrontFacingWinding, setDepthBias 이고, DirectX 12 는 SetPipelineState 와 IASetPrimitiveTopology 다.
	///
	/// # 인자
	/// - `descriptor`: 고를 파이프라인.
	///
	/// # 돌려줌
	/// 골랐으면 Ok, 파이프라인을 짓지 못했으면 까닭. (엔진은 그 글을 담아 멈춘다)
	//==============================================================================
	fn set_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String>;

	//==============================================================================
	/// 정점 묶음 고르기. (고른 묶음의 버퍼나 속성을 고치면 앞단이 다시 고른다, None 이면 고른 것을 푼다, 정점 버퍼 없이 정점 번호로 그릴 때도 빈 묶음을 고른다)
	///
	/// # 인자
	/// - `vertex_input`: 정점 묶음. (None 이면 푼다)
	//==============================================================================
	fn set_vertex_input(&self, vertex_input: Option<VertexInputHandle>);

	//==============================================================================
	/// 배열을 끈 정점 속성의 고정 값. (패스 안에서 정점 묶음을 바꿔도 남는다)
	/// - Metal 과 DirectX 12 의 백엔드는 묶음에 없는 속성 자리를 걸음이 0 인 작은 버퍼로 채운다. 어느 자리가 비었는지는 파이프라인의 vertex_layout 이 안다.
	///
	/// # 인자
	/// - `location`: 속성의 자리.
	/// - `value`: 값. (성분이 모자라는 속성은 앞에서부터 읽는다)
	//==============================================================================
	fn set_constant_attribute(&self, location: u32, value: [f32; 4]);

	//==============================================================================
	/// 유닛의 텍스처와 샘플러 고르기. (샘플러가 None 이면 텍스처에 붙은 것, 큐브의 면 사이는 늘 이어서 거른다)
	/// - 프로그램이 읽는 유닛이 비어 있을 수 있다. (None 이거나 고르지 않은 유닛, 셰이더가 유니폼으로 갈라 정말 읽지는 않는 것이 대부분이다) GL 처럼 (0, 0, 0, 1) 을 읽고, 깊이를 견주는 샘플러는 0 이다.
	///   Metal 과 DirectX 12 는 빈 자리를 그대로 두고 그리지 못하므로, 백엔드가 꼴마다(2D, 큐브, 배열, 3D, 깊이) 그 값의 1 x 1 텍스처를 하나씩 두고 건다.
	/// - 프로그램이 읽는 유닛의 텍스처는 꼴과 정수인지와 깊이 견주기가 셰이더의 샘플러와 같다. 거르지 못하는 형식은 가까운 텍셀로만 읽는다.
	/// - 깊이 텍스처를 견주지 않는 샘플러(sampler2D)로 읽으면 r 만 깊이다. g, b, a 는 장치마다 달라 셰이더가 읽지 않는다. (GL 은 0, 0, 1 이고 Metal 은 정해지지 않는다)
	/// - Metal 은 setFragmentTexture 와 setFragmentSamplerState(정점 셰이더가 읽으면 setVertex 도), DirectX 12 는 그리기 앞에 서술자 표를 새로 채운다.
	///
	/// # 인자
	/// - `texture_unit`: 텍스처 유닛의 번호. (샘플러 유니폼에 쓴 수)
	/// - `texture`: 텍스처. (None 이면 비운다)
	/// - `sampler`: 따로 묶은 샘플러. (None 이면 텍스처에 붙은 것)
	//==============================================================================
	fn set_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>);

	//==============================================================================
	/// 유니폼 블록의 버퍼 고르기. (byte_range 는 시작 자리와 바이트 수, None 이면 버퍼 전체)
	/// - 시작 자리는 한도의 uniform_offset_alignment 의 배수이고, 구간은 버퍼 안이고 그 블록보다 작지 않다. 프로그램이 읽는 블록은 패스마다 모두 고른다.
	///
	/// # 인자
	/// - `block_binding`: 유니폼 블록의 번호.
	/// - `buffer`: 버퍼.
	/// - `byte_range`: 시작 자리와 바이트 수. (None 이면 버퍼 전체)
	//==============================================================================
	fn set_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>);

	//==============================================================================
	/// 뷰포트. (왼쪽, 아래, 가로, 세로, 첫 그리기 앞에 고른다)
	/// - Metal 과 DirectX 12 의 백엔드는 정점 셰이더의 끝에서 y 를 뒤집어 판의 첫 행에 아래를 그린다. 그래서 아래에서 잰 자리를 그대로 준다. 가위도 같다. (화면에 낼 때 한 번 위아래를 돌린다)
	///
	/// # 인자
	/// - `rect`: 왼쪽, 아래, 가로, 세로. (픽셀)
	//==============================================================================
	fn set_viewport(&self, rect: [i32; 4]);

	//==============================================================================
	/// 가위. (왼쪽, 아래, 가로, 세로, None 이면 끔)
	/// - Metal 은 가위가 판 밖으로 나가면 멈추므로 백엔드가 판 안으로 자르고, 끄면 판 전체로 건다.
	///
	/// # 인자
	/// - `rect`: 왼쪽, 아래, 가로, 세로. (픽셀, None 이면 끈다)
	//==============================================================================
	fn set_scissor(&self, rect: Option<[i32; 4]>);

	//==============================================================================
	/// 스텐실 기준값.
	///
	/// # 인자
	/// - `reference`: 기준값.
	//==============================================================================
	fn set_stencil_reference(&self, reference: u8);

	//==============================================================================
	/// 섞기 색. (섞기 인자의 ConstantColor 들이 읽는다, Metal 의 setBlendColor, DirectX 12 의 OMSetBlendFactor)
	///
	/// # 인자
	/// - `color`: 빨강, 초록, 파랑, 알파.
	//==============================================================================
	fn set_blend_color(&self, color: [f32; 4]);

	//==============================================================================
	/// 패스 가운데에 네모 비우기. (colors 는 색 판마다의 색이고 None 이거나 목록에 없는 색 판은 그대로 둔다, depth 와 stencil 도 같다, stencil 은 값과 쓰기 마스크)
	/// - 앞서 고른 가위와 쓰기 마스크에 걸리지 않고 이 네모와 받은 마스크만 따른다. 끝나면 고른 것이 그대로다. 네모가 판 밖으로 나가면 장치가 자른다. (판 전체를 비울 때 앞단은 뷰포트의 한도만 한 네모를 준다)
	/// - Metal 에는 패스 가운데의 비우기가 없어 백엔드가 그 마스크의 파이프라인으로 네모를 그린다. DirectX 12 는 마스크가 모두 켜져 있으면 네모를 준 ClearRenderTargetView, 아니면 네모를 그린다. 그린 뒤 고른 것을 다시 건다.
	///
	/// # 인자
	/// - `rect`: 왼쪽, 아래, 가로, 세로. (픽셀)
	/// - `colors`: 색 판마다의 색.
	/// - `color_write`: 쓰는 채널. (빨강, 초록, 파랑, 알파)
	/// - `depth`: 비우는 깊이. (None 이면 그대로)
	/// - `stencil`: 비우는 값과 쓰기 마스크. (None 이면 그대로)
	//==============================================================================
	fn clear_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>);

	//==============================================================================
	/// 그리기. (색인으로 그리면 first 는 색인의 번호이고 바이트가 아니다, 색인의 폭은 정점 묶음이 안다, 수나 인스턴스가 0 이면 그리지 않는다)
	/// - 읽는 정점과 색인은 모두 버퍼 안이다. 정점 번호(gl_VertexID)를 읽는 셰이더를 색인 없이 그리면 first 는 0 이다. (DirectX 12 의 SV_VertexID 는 0 부터 센다) 이어진 삼각형의 색인에는 가장 큰 번호(0xFFFF, 0xFFFFFFFF)가 없다. (Metal 은 거기서 늘 끊는다)
	///
	/// # 인자
	/// - `draw_call`: 그리기.
	//==============================================================================
	fn draw(&self, draw_call: &DrawCall);

	// 패스 밖. (프레임 안에서 부른다)
	//==============================================================================
	/// 판에서 판으로 옮기기. (가위와 쓰기 마스크에 걸리지 않는다, 네모는 두 판 안이다)
	/// - 원본이 화면이면 화면이 멀티샘플이어도 된다. 백엔드가 먼저 푼다. copy_target_to_texture 와 read_target 도 같다.
	/// - GL 의 blit 는 가위에 걸려, OpenGL 장치가 가위를 끄고 옮긴다.
	///
	/// # 인자
	/// - `descriptor`: 옮길 것.
	//==============================================================================
	fn blit(&self, descriptor: &BlitDescriptor);

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀기. (가위와 쓰기 마스크에 걸리지 않는다)
	/// - 원본의 패스가 열린 채로 부르면 그 패스를 닫으면서 푼다. end_pass 는 따로 오지 않고, 돌아오면 패스 밖이다. 패스를 열 때 버리라고 한 것(StoreAction::Discard)은 푼 뒤에 버린다. 열린 패스가 없으면 패스 밖의 일이고, 다른 판의 패스가 열린 채로는 부르지 않는다.
	/// - 연 패스가 풀어 담을 판의 텍스처를 읽었으면 앞단이 패스를 먼저 닫는다. (타일 GPU 는 다른 타일이 읽는 동안 앞선 타일을 풀어 쓴다)
	/// - OpenGL 은 색 판마다의 blit 과 깊이의 blit 이고, 버려도 되면 기기가 지원할 때만 invalidate 를 부른다.
	/// - Metal 은 풀 텍스처(resolveTexture)를 패스를 열 때 걸고, 건 채로 연 패스는 닫을 때 반드시 풀어야 한다. (storeAction 은 storeAndMultisampleResolve 나 multisampleResolve 뿐이다) 앞단은 패스를 열 때 뒤에 풀지 모르므로 알려 주지 못한다. 풀지 않고 end_pass 가 올 수도 있고, 그때 대상 판의 내용이 바뀌면 안 된다.
	///   backends/metal 은 이렇게 한다. 앞서 한 번이라도 통째로 푼 판만, 엔진의 대상이 아니라 장치가 둔 임시 자리(타일 메모리에서 나온 것을 받는 텍스처)를 걸고 연다. resolve_target 이 오면 닫으면서 임시 자리에 풀고 거기서 대상으로 옮긴다. end_pass 가 오면 임시 자리에 푼 것을 버린다. 처음 푸는 판과 패스 밖에서 푸는 것은 Load 로 연 빈 패스로 푼다.
	///   버려도 되는 것은 multisampleResolve, 남길 것은 storeAndMultisampleResolve 이고, 닫을 때 정하려고 열 때는 MTLStoreActionUnknown 으로 둔다. 깊이는 depthResolveFilter 를 sample0 으로 둔다.
	/// - DirectX 12 는 ResolveSubresource 다. 깊이와 스텐실은 평균할 수 없어 ResolveSubresourceRegion 의 MIN 이나 첫 표본을 읽는 패스로 풀고, 버려도 되면 뒤에 DiscardResource 를 부른다.
	///
	/// # 인자
	/// - `descriptor`: 풀 것.
	//==============================================================================
	fn resolve_target(&self, descriptor: &ResolveDescriptor);

	//==============================================================================
	/// 판의 네모를 텍스처로 옮기기. (첫 색 판에서, 가위에 걸리지 않는다, source 가 None 이면 화면, source_origin 은 원본의 왼쪽과 아래, region 이 큐브의 면이나 층, 밉 단계도 고른다)
	/// - 판은 멀티샘플이 아니고(화면은 백엔드가 먼저 푼다), 판의 채널이 텍스처의 채널을 다 갖는다. 네모는 판과 텍스처 안이다. 두 형식은 둘 다 sRGB 이거나 둘 다 아니다.
	///
	/// # 인자
	/// - `source`: 원본 판. (None 이면 화면)
	/// - `source_origin`: 원본의 왼쪽과 아래. (픽셀)
	/// - `texture`: 대상 텍스처.
	/// - `region`: 대상의 네모. (크기는 원본의 것이기도 하다)
	//==============================================================================
	fn copy_target_to_texture(&self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion);

	//==============================================================================
	/// 판의 네모를 기다려 읽기. (첫 행이 아래, 행 사이의 빈틈 없음, source 가 None 이면 화면, rect 는 왼쪽, 아래, 가로, 세로, 판은 멀티샘플이 아니다. 화면은 백엔드가 먼저 푼다)
	/// - format 은 받을 바이트의 형식이다. 0 ~ 1 로 자르는 색 판은 Rgba8Unorm, 실수 색 판은 Rgba32Float 가 어느 기기에서나 된다.
	/// - 바이트가 모자라거나 읽지 못하는 형식이면 까닭을 주고 읽지 않는다.
	///
	/// # 인자
	/// - `source`: 원본 판. (None 이면 화면)
	/// - `attachment_index`: 읽을 색 판의 번호.
	/// - `rect`: 왼쪽, 아래, 가로, 세로. (픽셀)
	/// - `format`: 받을 바이트의 형식.
	/// - `bytes`: 받을 자리.
	///
	/// # 돌려줌
	/// 읽었으면 Ok, 아니면 까닭.
	//==============================================================================
	fn read_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String>;

	// 재기.
	//==============================================================================
	/// GPU 시간 재기 시작. (잴 수 없는 기기거나 짓지 못하면 None, 겹쳐 재지 못하니 end_timer 로 닫고 다시 연다, 패스 안에서도 된다)
	/// - previous_timer 는 다시 쓸 재기다. (다 읽었거나 버릴 것) None 이면 새로 짓는다.
	/// - 그리기 사이에서 시각을 찍지 못하는 GPU 가 있다. (애플 실리콘의 타일 GPU 는 명령 묶음의 처음과 끝에서만 찍는다) 그런 백엔드는 패스 안에서 온 재기의 시작과 끝마다 연 패스를 끊었다가(내용을 남기고 닫고) 이어 연다. 그래서 재면 느려질 수 있고, 잰 값에 끊은 몫이 들어간다. 재지 않는 동안은 끊지 않는다.
	///
	/// # 인자
	/// - `previous_timer`: 다시 쓸 재기.
	///
	/// # 돌려줌
	/// 연 재기의 손잡이.
	//==============================================================================
	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle>;

	//==============================================================================
	/// GPU 시간 재기 끝.
	//==============================================================================
	fn end_timer(&self);

	//==============================================================================
	/// 잰 시간. (나노초, 아직 나오지 않았으면 None, 기다리지 않는다. 나중에 닫은 재기가 나왔으면 앞서 닫은 것도 나와 있다)
	///
	/// # 인자
	/// - `timer`: 닫은 재기.
	///
	/// # 돌려줌
	/// 나노초.
	//==============================================================================
	fn read_timer(&self, timer: TimerHandle) -> Option<u64>;

	//==============================================================================
	/// 앞서 물은 뒤로 GPU 시계가 끊겨 그동안 잰 시간을 믿을 수 없는지. (물으면 지워진다, 끊기지 않는 장치면 늘 거짓)
	///
	/// # 돌려줌
	/// 믿을 수 없으면 true.
	//==============================================================================
	fn take_timer_disjoint(&self) -> bool;

	//==============================================================================
	/// 재기 지우기. (end_timer 로 닫은 뒤에, 아직 나오지 않은 것도 된다)
	///
	/// # 인자
	/// - `timer`: 재기.
	//==============================================================================
	fn delete_timer(&self, timer: TimerHandle);

	//==============================================================================
	/// 맡긴 명령이 모두 끝나기를 기다리기. (패스 밖에서, 장치를 버리거나 화면을 다시 지을 때 부른다)
	/// - OpenGL 은 glFinish 다. Metal 은 마지막 명령 버퍼의 waitUntilCompleted, DirectX 12 는 마지막 펜스를 기다린다.
	//==============================================================================
	fn wait_idle(&self);

	//==============================================================================
	/// 프로그램이 끝난다고 알리기. (플랫폼의 프레임 고리가 끝날 때 한 번 부른다)
	/// - 엔진과 장치는 프로그램이 끝날 때까지 지워지지 않는다. 뒤 스레드에서 도는 일(셰이더와 파이프라인 짓기)이 있으면 여기서 멈추고 끝나기를 기다린다. 남겨 두면 프로그램이 드라이버를 거두는 동안 드라이버 안에서 돌다가 죽을 수 있다.
	/// - 이 뒤에도 게임이 자원을 지우거나 그릴 수 있다. 처음 구현은 하는 일이 없다.
	//==============================================================================
	fn prepare_exit(&self) {
	}
}
