//==============================================================================
//! 검사 장치의 시험. (빈 장치를 감싸므로 GPU 가 없는 기계에서도 돈다)
//! - 약속마다 일부러 어기는 부름을 하나씩 두고, 적힌 글이 그 약속 하나인지 본다. 다른 것이 함께 적히면 검사가 너무 많이 잡는 것이다.
//! - 약속을 모두 지킨 프레임은 아무것도 적히지 않는다.
//! - 장치의 답을 보는 검사는 틀린 답을 주는 장치(LyingDevice)로 본다.
//==============================================================================
use super::*;
use crate::core::compressedtexture::CompressedTextureFormat;
use crate::core::colorspace::ColorSpace;
use crate::core::graphicsdevice::nulldevice::NullDevice;
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use std::cell::Cell;
use std::num::NonZeroU32;
use std::rc::Rc;

/// 판의 한 변. (픽셀)
const SIZE: u32 = 8;
/// 판 전체.
const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];

const VERTEX_SOURCE: &str = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
layout(std140) uniform TestBlock {
	vec4 blockTint;
	mat4 blockMatrix;
};
uniform vec2 shift;
out vec4 fragmentColor;
void main() {
	fragmentColor = vertexColor * blockTint;
	gl_Position = blockMatrix * vec4(vertexPosition.xy + shift, vertexPosition.z, 1.0);
}
";
const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
#define PLANE_COUNT 2
#define USES_EXTRA false
in vec4 fragmentColor;
uniform sampler2D planeTextures[PLANE_COUNT];
uniform sampler2D extraTexture;
uniform float ratios[3];
uniform bool isBright;
out vec4 colorOutput;
void main() {
	colorOutput = fragmentColor * texture(planeTextures[0], vec2(0.5)) * texture(planeTextures[1], vec2(0.5)) * ratios[1] * (isBright ? 2.0 : 1.0);
	if (USES_EXTRA && colorOutput.a > 0.5) {
		colorOutput = texture(extraTexture, vec2(0.5));
	}
}
";
/// 깊이를 견주어 읽는 조각 셰이더.
const SHADOW_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentColor;
uniform highp sampler2DShadow shadowTexture;
out vec4 colorOutput;
void main() {
	colorOutput = fragmentColor * texture(shadowTexture, vec3(0.5));
}
";
/// 깊이를 그대로 읽는 조각 셰이더.
const DEPTH_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentColor;
uniform highp sampler2D depthTexture;
out vec4 colorOutput;
void main() {
	colorOutput = fragmentColor * texture(depthTexture, vec2(0.5)).r;
}
";
/// 정수 판에 그리는 조각 셰이더.
const INTEGER_FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentColor;
out highp uvec4 colorOutput;
void main() {
	colorOutput = uvec4(fragmentColor);
}
";
/// 정점 번호와 정수 속성을 읽는 정점 셰이더.
const NUMBER_VERTEX_SOURCE: &str = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 2) in uvec4 vertexNumbers;
out vec4 fragmentColor;
void main() {
	fragmentColor = vec4(vertexNumbers) * float(gl_VertexID);
	gl_Position = vec4(vertexPosition, 1.0);
}
";

//==============================================================================
/// 틀린 답 하나.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lie {
	None,
	/// 늘 같은 손잡이를 준다.
	Handle,
	Layout,
	Signature,
	SampleCount,
	BufferLength,
	Sampler,
	Uniform,
	/// 어느 형식에도 섞지 못한다고 답한다.
	Blend,
	/// 셰이더 글을 보지 않고 프로그램을 짓는다.
	Program,
}

//==============================================================================
/// 고른 것 하나만 틀리게 답하는 장치. (나머지는 빈 장치의 답이고, 재기는 늘 0 나노초로 끝난다)
//==============================================================================
struct LyingDevice {
	inner: NullDevice,
	lie: Rc<Cell<Lie>>,
	timer_count: Cell<u32>,
}

impl LyingDevice {
	//==============================================================================
	/// 손잡이를 틀리게 답할 때면 늘 같은 것으로 바꾸기.
	//==============================================================================
	fn answer_handle<T: DeviceHandle>(&self, handle: T) -> T {
		if self.lie.get() == Lie::Handle { T::from_index(NonZeroU32::new(9999).unwrap()) } else { handle }
	}
}

impl GraphicsDevice for LyingDevice {
	forward_calls! {
		get_name() -> &str;
		get_limits() -> &DeviceLimits;
		write_texture(texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize);
		set_texture_sampler(texture: TextureHandle, sampler: &SamplerDescriptor);
		generate_mipmap(texture: TextureHandle);
		delete_texture(texture: TextureHandle);
		delete_sampler(sampler: SamplerHandle);
		write_buffer(buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool);
		delete_buffer(buffer: BufferHandle);
		add_vertex_attributes(vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor);
		set_vertex_buffer(vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize);
		set_index_buffer(vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>);
		delete_vertex_input(vertex_input: VertexInputHandle);
		delete_surface(surface: SurfaceHandle);
		check_render_target(render_target: RenderTargetHandle) -> Result<(), String>;
		set_render_target_view(render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>);
		delete_render_target(render_target: RenderTargetHandle);
		is_program_built(program: ProgramHandle) -> bool;
		finish_program(program: ProgramHandle) -> Result<(), String>;
		set_program_uniform_block(program: ProgramHandle, block_name: &str, block_binding: u32);
		find_attribute(program: ProgramHandle, name: &str) -> Option<u32>;
		list_integer_attributes(program: ProgramHandle) -> Vec<String>;
		write_uniform(program: ProgramHandle, location: &GlUniformLocation, value: UniformValue);
		delete_program(program: ProgramHandle);
		prepare_pipeline(descriptor: &PipelineDescriptor);
		begin_frame(screen_size: [u32; 2]) -> Result<(), DeviceError>;
		end_frame() -> Result<(), DeviceError>;
		flush();
		begin_pass(descriptor: &PassDescriptor);
		end_pass();
		set_pipeline(descriptor: &PipelineDescriptor) -> Result<(), String>;
		set_vertex_input(vertex_input: Option<VertexInputHandle>);
		set_constant_attribute(location: u32, value: [f32; 4]);
		set_texture(texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>);
		set_uniform_buffer(block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>);
		set_viewport(rect: [i32; 4]);
		set_scissor(rect: Option<[i32; 4]>);
		set_stencil_reference(reference: u8);
		set_blend_color(color: [f32; 4]);
		clear_rect(rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>);
		draw(draw_call: &DrawCall);
		blit(descriptor: &BlitDescriptor);
		resolve_target(descriptor: &ResolveDescriptor);
		copy_target_to_texture(source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion);
		read_target(source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String>;
		take_timer_disjoint() -> bool;
		wait_idle();
	}

	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		let support = self.inner.read_format_support(format);
		FormatSupport { is_blended: support.is_blended && self.lie.get() != Lie::Blend, ..support }
	}

	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		self.inner.create_texture(descriptor).map(|handle| self.answer_handle(handle))
	}

	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		self.inner.create_sampler(sampler).map(|handle| self.answer_handle(handle))
	}

	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		self.inner.create_buffer(descriptor).map(|handle| self.answer_handle(handle))
	}

	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		let mut bytes = self.inner.read_buffer(buffer);
		if self.lie.get() == Lie::BufferLength {
			bytes.push(0);
		}
		bytes
	}

	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		self.inner.create_vertex_input(descriptor).map(|handle| self.answer_handle(handle))
	}

	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32 {
		if self.lie.get() == Lie::Layout { 1 } else { self.inner.read_vertex_layout(vertex_input) }
	}

	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		self.inner.create_surface(descriptor).map(|handle| self.answer_handle(handle))
	}

	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		if self.lie.get() == Lie::SampleCount { 1 } else { self.inner.read_surface_sample_count(surface) }
	}

	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		self.inner.create_render_target(descriptor).map(|handle| self.answer_handle(handle))
	}

	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		if self.lie.get() == Lie::Signature && render_target.is_some() { TargetSignature::EMPTY } else { self.inner.read_target_signature(render_target) }
	}

	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		let descriptor = if self.lie.get() == Lie::Program { ProgramDescriptor { vertex_source: VERTEX_SOURCE, fragment_source: FRAGMENT_SOURCE, ..*descriptor } } else { *descriptor };
		self.inner.create_program(&descriptor).map(|handle| self.answer_handle(handle))
	}

	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler> {
		if self.lie.get() == Lie::Sampler { vec![ProgramSampler { name: String::from("unknownTexture"), shape: TextureShape::Flat, count: 1 }] } else { self.inner.list_samplers(program) }
	}

	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<GlUniformLocation> {
		if self.lie.get() == Lie::Uniform { Some(glow::NativeUniformLocation(77)) } else { self.inner.find_uniform(program, name) }
	}

	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		self.timer_count.set(self.timer_count.get() + 1);
		previous_timer.or_else(|| Some(TimerHandle::from_index(NonZeroU32::new(self.timer_count.get()).unwrap())))
	}

	fn end_timer(&self) {
	}

	fn read_timer(&self, _timer: TimerHandle) -> Option<u64> {
		Some(0)
	}

	fn delete_timer(&self, _timer: TimerHandle) {
	}
}

//==============================================================================
/// 그리기 하나에 드는 것 모두. (약속을 지키며 짓는다)
//==============================================================================
struct Stage {
	device: CheckDevice,
	lie: Rc<Cell<Lie>>,
	/// 읽는 텍스처. (밉 단계 둘)
	plane_texture: TextureHandle,
	/// 판에 붙은 색과 깊이.
	color_texture: TextureHandle,
	depth_texture: TextureHandle,
	target: RenderTargetHandle,
	/// 표본 넷의 색과 깊이.
	multisample_target: RenderTargetHandle,
	vertex_buffer: BufferHandle,
	index_buffer: BufferHandle,
	uniform_buffer: BufferHandle,
	vertex_input: VertexInputHandle,
	program: ProgramHandle,
}

/// 가까운 텍셀로 읽는 샘플러.
const NEAREST: SamplerDescriptor = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
/// 판의 색.
const COLOR: TextureDescriptor = TextureDescriptor::new_target_plane("Color", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST);
/// 판의 깊이.
const DEPTH: TextureDescriptor = TextureDescriptor::new_target_plane("Depth", TextureFormat::Depth24Stencil8, [SIZE, SIZE], NEAREST);
/// 정점 속성. (자리 실수 셋, 색 실수 넷)
const ATTRIBUTES: [VertexAttribute; 2] = [VertexAttribute { location: 0, buffer_slot: 0, format: VertexFormat::Float3, offset: 0 }, VertexAttribute { location: 1, buffer_slot: 0, format: VertexFormat::Float4, offset: 12 }];
/// 정점 버퍼의 걸음.
const LAYOUTS: [VertexBufferLayout; 1] = [VertexBufferLayout { stride: 28, is_per_instance: false }];
/// 고정 상태.
const STATE: RenderState = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: Some((CompareFunction::LessEqual, true)), stencil: None, depth_bias: None, is_alpha_to_coverage: false };
/// 색인으로 그리기 하나.
const INDEXED_DRAW: DrawCall = DrawCall { is_indexed: true, first: 0, count: 6, instance_count: 1 };
/// 정점의 차례로 그리기 하나.
const PLAIN_DRAW: DrawCall = DrawCall { is_indexed: false, first: 0, count: 4, instance_count: 1 };
/// 텍스처의 0 단계 전체.
const FULL_REGION: TextureRegion = TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [SIZE, SIZE] };
/// 섞기.
const BLEND: BlendState = BlendState { color: [BlendFactor::One, BlendFactor::One], alpha: [BlendFactor::One, BlendFactor::One], operation: [BlendOperation::Add; 2] };

impl Stage {
	//==============================================================================
	/// 짓기.
	//==============================================================================
	fn new() -> Stage {
		let lie = Rc::new(Cell::new(Lie::None));
		let device = CheckDevice::new_reporting(Box::new(LyingDevice { inner: NullDevice::new(4), lie: lie.clone(), timer_count: Cell::new(0) }));
		let plane_bytes = [vec![7; 256], vec![8; 64]];
		let plane_images: Vec<&[u8]> = plane_bytes.iter().map(Vec::as_slice).collect();
		let plane_texture = device.create_texture(&TextureDescriptor { level_count: 2, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &plane_images }), sampler: SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat), ..TextureDescriptor::new_plane("Plane", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST) }).unwrap();
		let color_texture = device.create_texture(&COLOR).unwrap();
		let depth_texture = device.create_texture(&DEPTH).unwrap();
		let target = device.create_render_target(&RenderTargetDescriptor { label: "Target", colors: &[Some(RenderTargetAttachment::new_plane(color_texture))], depth_stencil: Some(RenderTargetAttachment::new_plane(depth_texture)), resolve_source: None }).unwrap();
		let create_surface = |format: TextureFormat| RenderTargetAttachment::Surface(device.create_surface(&SurfaceDescriptor { label: "Samples", format, size: [SIZE, SIZE], sample_count: 4 }).unwrap());
		let multisample_target = device.create_render_target(&RenderTargetDescriptor { label: "Multisample", colors: &[Some(create_surface(TextureFormat::Rgba8Unorm))], depth_stencil: Some(create_surface(TextureFormat::Depth24Stencil8)), resolve_source: None }).unwrap();
		let vertex_buffer = device.create_buffer(&BufferDescriptor::new_filled("Vertices", BufferKind::Vertex, BufferUpdate::Rarely, &[0; 4 * 28])).unwrap();
		let index_bytes: Vec<u8> = [0u16, 1, 2, 2, 1, 3].iter().flat_map(|index| index.to_ne_bytes()).collect();
		let index_buffer = device.create_buffer(&BufferDescriptor::new_filled("Indices", BufferKind::Index, BufferUpdate::Rarely, &index_bytes)).unwrap();
		let uniform_buffer = device.create_buffer(&BufferDescriptor::new_filled("Uniforms", BufferKind::Uniform, BufferUpdate::EveryFrame, &[0; 512])).unwrap();
		let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes: &ATTRIBUTES, layouts: &LAYOUTS, buffers: &[(vertex_buffer, 0)], index: Some((index_buffer, IndexFormat::Uint16)) }).unwrap();
		let program = create_program(&device, VERTEX_SOURCE, FRAGMENT_SOURCE);
		device.write_uniform(program, &device.find_uniform(program, "planeTextures").unwrap(), UniformValue::Int(1, &[0, 2]));
		Stage { device, lie, plane_texture, color_texture, depth_texture, target, multisample_target, vertex_buffer, index_buffer, uniform_buffer, vertex_input, program }
	}

	//==============================================================================
	/// 프레임을 열고 그 판의 패스를 비우며 열기.
	//==============================================================================
	fn open_pass(&self, target: Option<RenderTargetHandle>) {
		self.device.begin_frame([SIZE, SIZE]).unwrap();
		self.device.begin_pass(&create_pass(target, LoadAction::Clear));
	}

	//==============================================================================
	/// 파이프라인. (판의 꼴과 정점의 꼴은 장치에 묻는다)
	//==============================================================================
	fn create_pipeline(&self, program: ProgramHandle, vertex_input: VertexInputHandle, target: Option<RenderTargetHandle>, state: RenderState) -> PipelineDescriptor {
		PipelineDescriptor { program, vertex_layout: self.device.read_vertex_layout(vertex_input), state, target: self.device.read_target_signature(target) }
	}

	//==============================================================================
	/// 그 판에 그릴 것을 모두 고르기.
	//==============================================================================
	fn choose(&self, target: Option<RenderTargetHandle>) {
		self.choose_state(self.program, target, STATE);
	}

	//==============================================================================
	/// 그 프로그램과 고정 상태로 그릴 것을 모두 고르기.
	//==============================================================================
	fn choose_state(&self, program: ProgramHandle, target: Option<RenderTargetHandle>, state: RenderState) {
		let device = &self.device;
		device.set_pipeline(&self.create_pipeline(program, self.vertex_input, target, state)).unwrap();
		device.set_vertex_input(Some(self.vertex_input));
		device.set_texture(0, Some(self.plane_texture), None);
		device.set_texture(2, Some(self.plane_texture), None);
		device.set_uniform_buffer(0, self.uniform_buffer, Some((0, 80)));
		device.set_viewport(FULL_RECT);
	}

	//==============================================================================
	/// 판에 그리기 하나까지 한 채로 두기.
	//==============================================================================
	fn draw_target(&self) {
		self.open_pass(Some(self.target));
		self.choose(Some(self.target));
		self.device.draw(&INDEXED_DRAW);
	}

	//==============================================================================
	/// 색 텍스처 하나를 붙인 판 짓기.
	//==============================================================================
	fn create_color_target(&self, texture: TextureHandle) -> RenderTargetHandle {
		self.device.create_render_target(&RenderTargetDescriptor { label: "Other", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).unwrap()
	}

	//==============================================================================
	/// 그 판을 비우는 패스를 열고 닫기.
	//==============================================================================
	fn clear_target(&self, target: RenderTargetHandle) {
		self.device.begin_pass(&create_pass(Some(target), LoadAction::Clear));
		self.device.end_pass();
	}
}

//==============================================================================
/// 프로그램 짓기. (유니폼 블록은 0 번)
//==============================================================================
fn create_program(device: &CheckDevice, vertex_source: &str, fragment_source: &str) -> ProgramHandle {
	device.create_program(&ProgramDescriptor { label: "Program", vertex_source, fragment_source, attribute_locations: &[], uniform_blocks: &[("TestBlock", 0)], is_deferred: false }).unwrap()
}

//==============================================================================
/// 첫 색 판만 있는 판의 패스. (깊이와 스텐실은 화면과 Target 과 Multisample 만 있어, 그 밖의 판에는 depth 를 뺀 것을 쓴다)
//==============================================================================
fn create_pass(target: Option<RenderTargetHandle>, load_action: LoadAction) -> PassDescriptor<'static> {
	let mut color_actions = [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT];
	color_actions[0].0 = load_action;
	PassDescriptor { label: "Pass", target, color_actions, clear_colors: [[0.0; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT], depth_actions: (load_action, StoreAction::Store), stencil_actions: (load_action, StoreAction::Store), clear_depth: 1.0, clear_stencil: 0 }
}

//==============================================================================
/// 색만 있는 판의 패스.
//==============================================================================
fn create_color_pass(target: RenderTargetHandle) -> PassDescriptor<'static> {
	PassDescriptor { depth_actions: (LoadAction::Load, StoreAction::Store), stencil_actions: (LoadAction::Load, StoreAction::Store), ..create_pass(Some(target), LoadAction::Clear) }
}

//==============================================================================
/// 판에서 판으로 색 옮기기.
//==============================================================================
fn create_blit(source: Option<RenderTargetHandle>, target: Option<RenderTargetHandle>) -> BlitDescriptor {
	BlitDescriptor::new_color(source, FULL_RECT, target, FULL_RECT)
}

//==============================================================================
/// 약속을 지킨 프레임 둘. (그리기, 옮기기, 풀기, 읽기, 밉맵, 재기, 지우기)
//==============================================================================
#[test]
fn kept_contracts_are_silent() {
	take_check_log();
	let stage = Stage::new();
	let device = &stage.device;
	let copied_texture = device.create_texture(&TextureDescriptor { usage: TextureUsage { is_sampled: true, is_copied: true, is_mipmap_generated: true, ..TextureUsage::default() }, level_count: 4, ..TextureDescriptor::new_plane("Copied", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST) }).unwrap();
	// 막 지은 판은 장치가 비워 둔 것이라 바로 이어 그리고 읽어도 된다.
	device.begin_frame([SIZE, SIZE]).unwrap();
	for target in [stage.target, stage.multisample_target] {
		device.begin_pass(&create_pass(Some(target), LoadAction::Load));
		device.end_pass();
	}
	device.read_target(Some(stage.create_color_target(copied_texture)), 0, FULL_RECT, TextureFormat::Rgba8Unorm, &mut [0; 256]).unwrap();
	device.end_frame().unwrap();
	for _ in 0..2 {
		stage.draw_target();
		// 패스 안의 버퍼와 유니폼과 읽지 않은 텍스처 쓰기.
		device.write_buffer(stage.uniform_buffer, 256, &[1; 80], false);
		device.set_uniform_buffer(0, stage.uniform_buffer, Some((256, 80)));
		device.write_uniform(stage.program, &device.find_uniform(stage.program, "shift").unwrap(), UniformValue::Float(2, &[0.0, 1.0]));
		device.write_uniform(stage.program, &device.find_uniform(stage.program, "isBright").unwrap(), UniformValue::Int(1, &[1]));
		device.write_uniform(stage.program, &device.find_uniform(stage.program, "ratios[1]").unwrap(), UniformValue::Float(1, &[0.0, 1.0]));
		device.write_texture(copied_texture, &FULL_REGION, TextureFormat::Rgba8Unorm, &[0; 256], 32);
		let timer = device.begin_timer(None).unwrap();
		device.set_scissor(Some([1, 1, 2, 2]));
		device.clear_rect([0, 0, 2, 2], &[Some([0.0; 4])], [true; 4], Some(0.5), Some((1, 0xFF)));
		device.draw(&PLAIN_DRAW);
		device.end_timer();
		device.end_pass();
		// 앞 판의 색과 깊이를 읽으며 화면에.
		let depth_program = device.create_program(&ProgramDescriptor { label: "Deferred", vertex_source: VERTEX_SOURCE, fragment_source: DEPTH_FRAGMENT_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred: true }).unwrap();
		device.finish_program(depth_program).unwrap();
		device.set_program_uniform_block(depth_program, "TestBlock", 0);
		device.begin_pass(&create_pass(None, LoadAction::Clear));
		stage.choose(None);
		device.set_texture(2, Some(stage.color_texture), None);
		device.draw(&INDEXED_DRAW);
		device.set_pipeline(&stage.create_pipeline(depth_program, stage.vertex_input, None, STATE)).unwrap();
		device.set_texture(0, Some(stage.depth_texture), None);
		device.draw(&INDEXED_DRAW);
		device.end_pass();
		// 깊이를 쓰지 않는 패스는 견주면서 그 깊이를 읽어도 된다.
		device.begin_pass(&create_pass(Some(stage.target), LoadAction::Load));
		stage.choose(Some(stage.target));
		device.set_pipeline(&stage.create_pipeline(depth_program, stage.vertex_input, Some(stage.target), RenderState { depth: Some((CompareFunction::LessEqual, false)), ..STATE })).unwrap();
		device.set_texture(0, Some(stage.depth_texture), None);
		device.draw(&INDEXED_DRAW);
		device.end_pass();
		device.delete_program(depth_program);
		// 정수 색 판은 섞기를 켠 채 그려도 된다.
		let integer_program = create_program(device, VERTEX_SOURCE, INTEGER_FRAGMENT_SOURCE);
		let integer_target = stage.create_color_target(device.create_texture(&TextureDescriptor { format: TextureFormat::R8Uint, ..COLOR }).unwrap());
		device.begin_pass(&create_color_pass(integer_target));
		stage.choose_state(integer_program, Some(integer_target), RenderState { blend: Some(BLEND), depth: None, ..STATE });
		device.draw(&INDEXED_DRAW);
		device.end_pass();
		// 멀티샘플 판을 풀며 닫기.
		device.begin_pass(&create_pass(Some(stage.multisample_target), LoadAction::Clear));
		stage.choose(Some(stage.multisample_target));
		device.draw(&INDEXED_DRAW);
		device.resolve_target(&ResolveDescriptor { is_depth: true, is_stencil: true, is_source_discarded: true, ..ResolveDescriptor::new_color(stage.multisample_target, Some(stage.target), [SIZE, SIZE]) });
		device.copy_target_to_texture(None, [0, 0], copied_texture, &FULL_REGION);
		device.generate_mipmap(copied_texture);
		device.blit(&create_blit(Some(stage.target), Some(stage.create_color_target(device.create_texture(&COLOR).unwrap()))));
		device.read_target(None, 0, FULL_RECT, TextureFormat::Rgba8Unorm, &mut [0; 256]).unwrap();
		device.read_target(Some(stage.create_color_target(copied_texture)), 0, FULL_RECT, TextureFormat::Rgba8Unorm, &mut [0; 256]).unwrap();
		assert_eq!(device.read_buffer(stage.index_buffer).len(), 12);
		device.flush();
		device.end_frame().unwrap();
		device.read_timer(timer);
		device.delete_timer(timer);
		device.wait_idle();
	}
	assert_eq!(take_check_log(), (Vec::new(), Vec::new()));
}

//==============================================================================
/// 어기는 부름 하나의 시험.
///
/// # 인자
/// - `expected`: 적혀야 하는 글의 끝. (약속의 글, 여럿이면 `|` 로 나눈 것 모두)
/// - `run`: 어기는 부름. (앞서 지은 것 위에서)
//==============================================================================
fn check_case(failure_list: &mut Vec<String>, is_violation: bool, expected: &str, run: impl FnOnce(&Stage, &CheckDevice)) {
	take_check_log();
	let stage = Stage::new();
	run(&stage, &stage.device);
	let (violation_list, warning_list) = take_check_log();
	let expected_list: Vec<&str> = expected.split('|').collect();
	let (found_list, other_list) = if is_violation { (&violation_list, &warning_list) } else { (&warning_list, &violation_list) };
	let is_matched = found_list.len() == expected_list.len() && expected_list.iter().all(|expected| found_list.iter().any(|found| found.contains(expected))) && (is_violation || other_list.is_empty());
	if !is_matched {
		failure_list.push(format!("바란 것 {:?}, 적힌 것 {:?}, 다른 쪽 {:?}", expected_list, found_list, other_list));
	}
}

/// 지운 손잡이들. (지은 뒤 바로 지운 것)
struct Dead {
	texture: TextureHandle,
	sampler: SamplerHandle,
	buffer: BufferHandle,
	vertex_input: VertexInputHandle,
	surface: SurfaceHandle,
	target: RenderTargetHandle,
	program: ProgramHandle,
}

impl Dead {
	//==============================================================================
	/// 짓고 지우기.
	//==============================================================================
	fn new(stage: &Stage, device: &CheckDevice) -> Dead {
		let dead = Dead {
			texture: device.create_texture(&COLOR).unwrap(),
			sampler: device.create_sampler(&NEAREST).unwrap(),
			buffer: device.create_buffer(&BufferDescriptor::new_filled("Dead", BufferKind::Vertex, BufferUpdate::Rarely, &[0; 256])).unwrap(),
			vertex_input: device.create_vertex_input(&VertexInputDescriptor::default()).unwrap(),
			surface: device.create_surface(&SurfaceDescriptor { label: "Dead", format: TextureFormat::Depth24, size: [SIZE, SIZE], sample_count: 1 }).unwrap(),
			target: stage.create_color_target(stage.color_texture),
			program: create_program(device, VERTEX_SOURCE, FRAGMENT_SOURCE),
		};
		device.delete_texture(dead.texture);
		device.delete_sampler(dead.sampler);
		device.delete_buffer(dead.buffer);
		device.delete_vertex_input(dead.vertex_input);
		device.delete_surface(dead.surface);
		device.delete_render_target(dead.target);
		device.delete_program(dead.program);
		dead
	}
}

const DEAD: &str = "살아 있는 자원이 아니다";
const NO_PASS: &str = "연 패스가 없다";
const IN_PASS: &str = "패스를 닫지 않고 패스 밖의 일을 불렀다";
const NO_FRAME: &str = "프레임을 열지 않고 불렀다";

//==============================================================================
/// 자원을 짓고 쓰고 지우는 약속마다 하나씩.
//==============================================================================
#[test]
fn broken_resource_contracts_are_caught() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	let texture = |device: &CheckDevice, descriptor: TextureDescriptor| device.create_texture(&descriptor).unwrap();
	let plain = TextureDescriptor::new_plane("Odd", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST);

	// 텍스처 짓기.
	check("크기가 0 이거나 장치의 한도를 넘는다", &|_, device| { texture(device, TextureDescriptor { size: [0, 4], ..plain }); });
	check("크기가 0 이거나 장치의 한도를 넘는다", &|_, device| { texture(device, TextureDescriptor { shape: TextureShape::Array(4000), ..plain }); });
	check("큐브의 가로와 세로가 다르다", &|_, device| { texture(device, TextureDescriptor { shape: TextureShape::Cube, size: [8, 4], ..plain }); });
	check("밉 단계의 수가 크기에 맞지 않는다", &|_, device| { texture(device, TextureDescriptor { level_count: 5, ..plain }); });
	check("멀티샘플 판을 텍스처로 짓는다", &|_, device| { texture(device, TextureDescriptor { sample_count: 4, ..plain }); });
	check("장치가 받지 않는 형식과 쓰임의 짝이다", &|_, device| { texture(device, TextureDescriptor { format: TextureFormat::Compressed(CompressedTextureFormat::Astc4x4, ColorSpace::Gamma), ..plain }); });
	check("장치가 받지 않는 형식과 쓰임의 짝이다", &|_, device| { texture(device, TextureDescriptor { format: TextureFormat::Rgb16Float, ..COLOR }); });
	check("읽을 밉 단계가 텍스처 밖이다", &|_, device| { texture(device, TextureDescriptor { sampler: SamplerDescriptor { level_range: [1, 1], ..NEAREST }, ..plain }); });
	check("바이트의 형식을 이 텍스처에 올리지 못한다", &|_, device| { texture(device, TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba16Uint, image_list: &[&[0; 512]] }), ..plain }); });
	check("처음 바이트의 장 수가 단계와 면의 수에 맞지 않는다", &|_, device| { texture(device, TextureDescriptor { shape: TextureShape::Cube, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[[0; 256].as_slice(); 5] }), ..plain }); });
	check("처음 바이트가 모자란다", &|_, device| { texture(device, TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 255]] }), ..plain }); });
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, device| { stage.lie.set(Lie::Handle); texture(device, plain); texture(device, plain); });

	// 텍스처에 쓰기.
	let write = |device: &CheckDevice, texture: TextureHandle, region: TextureRegion, byte_count: usize, row_byte_count: usize| device.write_texture(texture, &region, TextureFormat::Rgba8Unorm, &vec![0; byte_count], row_byte_count);
	check(DEAD, &|stage, device| write(device, Dead::new(stage, device).texture, FULL_REGION, 256, 32));
	check("네모가 텍스처 밖으로 나간다", &|stage, device| write(device, stage.plane_texture, TextureRegion { origin: [1, 0], ..FULL_REGION }, 256, 32));
	check("네모가 텍스처 밖으로 나간다", &|stage, device| write(device, stage.plane_texture, TextureRegion { layer: 1, ..FULL_REGION }, 256, 32));
	check("압축 텍스처의 네모가 블록에 맞지 않는다", &|_, device| {
		let format = TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, ColorSpace::Gamma);
		let compressed = texture(device, TextureDescriptor { format, ..plain });
		device.write_texture(compressed, &TextureRegion { origin: [2, 0], size: [4, 4], ..FULL_REGION }, format, &[0; 8], 8);
	});
	check("바이트의 형식을 이 텍스처에 올리지 못한다", &|stage, device| device.write_texture(stage.plane_texture, &FULL_REGION, TextureFormat::R8Unorm, &[0; 64], 8));
	check("행의 바이트가 네모의 가로보다 작다", &|stage, device| write(device, stage.plane_texture, FULL_REGION, 256, 28));
	check("바이트가 네모보다 모자란다", &|stage, device| write(device, stage.plane_texture, FULL_REGION, 255, 32));
	check("연 패스의 그리기가 이미 읽은 텍스처에 쓴다", &|stage, device| { stage.draw_target(); write(device, stage.plane_texture, FULL_REGION, 256, 32); });
	check("연 패스가 그리는 판의 텍스처에 쓴다", &|stage, device| { stage.draw_target(); write(device, stage.color_texture, FULL_REGION, 256, 32); });

	// 샘플러와 밉맵과 지우기.
	check(DEAD, &|stage, device| device.set_texture_sampler(Dead::new(stage, device).texture, &NEAREST));
	check("읽을 밉 단계가 텍스처 밖이다", &|stage, device| device.set_texture_sampler(stage.plane_texture, &SamplerDescriptor { level_range: [2, 5], ..NEAREST }));
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.generate_mipmap(stage.plane_texture); });
	check(NO_FRAME, &|stage, device| device.generate_mipmap(stage.plane_texture));
	let in_frame = |device: &CheckDevice| device.begin_frame([SIZE, SIZE]).unwrap();
	check(DEAD, &|stage, device| { in_frame(device); device.generate_mipmap(Dead::new(stage, device).texture); });
	check("밉 단계가 하나인 텍스처다", &|_, device| { in_frame(device); let single = texture(device, plain); write(device, single, FULL_REGION, 256, 32); device.generate_mipmap(single); });
	check("밉맵을 지을 수 없는 형식이다", &|_, device| { in_frame(device); let integer = texture(device, TextureDescriptor { format: TextureFormat::R8Uint, level_count: 2, initial_data: Some(TextureData { format: TextureFormat::R8Uint, image_list: &[&[0; 64]] }), ..plain }); device.generate_mipmap(integer); });
	check(DEAD, &|stage, device| device.delete_texture(Dead::new(stage, device).texture));
	check("연 패스가 그리는 판에 붙은 것을 지운다", &|stage, device| { stage.open_pass(Some(stage.target)); device.delete_texture(stage.color_texture); });
	check(DEAD, &|stage, device| device.delete_sampler(Dead::new(stage, device).sampler));
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, device| { stage.lie.set(Lie::Handle); device.create_sampler(&NEAREST).unwrap(); device.create_sampler(&NEAREST).unwrap(); });

	// 버퍼.
	check("처음 바이트의 길이가 버퍼의 크기와 다르다", &|_, device| { device.create_buffer(&BufferDescriptor { byte_count: 8, ..BufferDescriptor::new_filled("Odd", BufferKind::Vertex, BufferUpdate::Rarely, &[0; 4]) }).unwrap(); });
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, device| { stage.lie.set(Lie::Handle); for _ in 0..2 { device.create_buffer(&BufferDescriptor::new_empty("Odd", BufferKind::Vertex, BufferUpdate::Rarely, 4)).unwrap(); } });
	check(DEAD, &|stage, device| device.write_buffer(Dead::new(stage, device).buffer, 0, &[0; 4], false));
	check("나머지를 버리는 쓰기의 시작 자리가 0 이 아니다", &|stage, device| device.write_buffer(stage.vertex_buffer, 4, &[0; 4], true));
	check("버퍼 밖에 쓴다", &|stage, device| device.write_buffer(stage.vertex_buffer, 110, &[0; 4], false));
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.read_buffer(stage.vertex_buffer); });
	check(DEAD, &|stage, device| { in_frame(device); device.read_buffer(Dead::new(stage, device).buffer); });
	check("장치가 버퍼의 크기와 다른 길이를 주었다", &|stage, device| { in_frame(device); stage.lie.set(Lie::BufferLength); device.read_buffer(stage.vertex_buffer); });
	check(DEAD, &|stage, device| device.delete_buffer(Dead::new(stage, device).buffer));

	// 정점 묶음.
	let vertex_input = |stage: &Stage, device: &CheckDevice, attributes: &[VertexAttribute], stride: u32, byte_offset: usize| { device.create_vertex_input(&VertexInputDescriptor { attributes, layouts: &[VertexBufferLayout { stride, is_per_instance: false }], buffers: &[(stage.vertex_buffer, byte_offset)], index: None }).unwrap(); };
	check("칸의 수와 버퍼의 수가 다르다", &|stage, device| { device.create_vertex_input(&VertexInputDescriptor { attributes: &ATTRIBUTES, layouts: &LAYOUTS, buffers: &[(stage.vertex_buffer, 0), (stage.vertex_buffer, 0)], index: None }).unwrap(); });
	check("속성 자리가 장치의 한도를 넘는다", &|stage, device| vertex_input(stage, device, &[VertexAttribute { location: 16, ..ATTRIBUTES[0] }], 28, 0));
	check("같은 속성 자리가 두 번 나온다", &|stage, device| vertex_input(stage, device, &[ATTRIBUTES[0], ATTRIBUTES[0]], 28, 0));
	check("속성이 없는 칸을 읽는다", &|stage, device| vertex_input(stage, device, &[VertexAttribute { buffer_slot: 1, ..ATTRIBUTES[0] }], 28, 0));
	check("속성이 한 걸음을 넘는다", &|stage, device| vertex_input(stage, device, &ATTRIBUTES, 24, 0));
	check("속성의 자리가 4 바이트에 맞지 않는다", &|stage, device| vertex_input(stage, device, &[VertexAttribute { offset: 2, ..ATTRIBUTES[0] }], 28, 0));
	check("걸음이 4 바이트에 맞지 않는다", &|stage, device| vertex_input(stage, device, &ATTRIBUTES, 30, 0));
	check("정점 버퍼의 시작 자리가 4 바이트에 맞지 않는다", &|stage, device| vertex_input(stage, device, &ATTRIBUTES, 28, 2));
	check(DEAD, &|stage, device| { device.create_vertex_input(&VertexInputDescriptor { attributes: &ATTRIBUTES, layouts: &LAYOUTS, buffers: &[(Dead::new(stage, device).buffer, 0)], index: None }).unwrap(); });
	check(DEAD, &|stage, device| { device.create_vertex_input(&VertexInputDescriptor { index: Some((Dead::new(stage, device).buffer, IndexFormat::Uint16)), ..VertexInputDescriptor::default() }).unwrap(); });
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, device| { stage.lie.set(Lie::Handle); for _ in 0..2 { device.create_vertex_input(&VertexInputDescriptor::default()).unwrap(); } });
	check(DEAD, &|stage, device| device.add_vertex_attributes(Dead::new(stage, device).vertex_input, &VertexInputDescriptor::default()));
	check("걸음이 4 바이트에 맞지 않는다", &|stage, device| device.add_vertex_attributes(stage.vertex_input, &VertexInputDescriptor { layouts: &[VertexBufferLayout { stride: 30, is_per_instance: false }], buffers: &[(stage.vertex_buffer, 0)], ..VertexInputDescriptor::default() }));
	check(DEAD, &|stage, device| device.set_vertex_buffer(stage.vertex_input, 0, Dead::new(stage, device).buffer, 0));
	check(DEAD, &|stage, device| device.set_vertex_buffer(Dead::new(stage, device).vertex_input, 0, stage.vertex_buffer, 0));
	check("없는 칸의 버퍼를 바꾼다", &|stage, device| device.set_vertex_buffer(stage.vertex_input, 1, stage.vertex_buffer, 0));
	check(DEAD, &|stage, device| device.set_index_buffer(stage.vertex_input, Some((Dead::new(stage, device).buffer, IndexFormat::Uint16))));
	check(DEAD, &|stage, device| device.set_index_buffer(Dead::new(stage, device).vertex_input, None));
	check(DEAD, &|stage, device| { device.read_vertex_layout(Dead::new(stage, device).vertex_input); });
	check("장치가 준 정점 꼴의 번호가 틀렸다", &|stage, device| { stage.lie.set(Lie::Layout); device.read_vertex_layout(stage.vertex_input); device.read_vertex_layout(device.create_vertex_input(&VertexInputDescriptor::default()).unwrap()); });
	check(DEAD, &|stage, device| device.delete_vertex_input(Dead::new(stage, device).vertex_input));

	// 표면.
	let surface = |device: &CheckDevice, format: TextureFormat, size: [u32; 2], sample_count: u32| device.create_surface(&SurfaceDescriptor { label: "Odd", format, size, sample_count }).unwrap();
	check("크기가 0 이거나 장치의 한도를 넘는다", &|_, device| { surface(device, TextureFormat::Depth24, [4, 20000], 1); });
	check("장치가 판으로 받지 않는 형식이다", &|_, device| { surface(device, TextureFormat::Rgb16Float, [4, 4], 1); });
	check("장치가 받지 않는 표본 수다", &|_, device| { surface(device, TextureFormat::Depth24, [4, 4], 3); });
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, device| { stage.lie.set(Lie::Handle); for _ in 0..2 { surface(device, TextureFormat::Depth24, [4, 4], 1); } });
	check(DEAD, &|stage, device| { device.read_surface_sample_count(Dead::new(stage, device).surface); });
	check("장치가 청한 것보다 적은 표본으로 지었다", &|stage, device| { stage.lie.set(Lie::SampleCount); device.read_surface_sample_count(surface(device, TextureFormat::Depth24, [4, 4], 4)); });
	check(DEAD, &|stage, device| device.delete_surface(Dead::new(stage, device).surface));
	check("연 패스가 그리는 판에 붙은 것을 지운다", &|_, device| {
		let depth = surface(device, TextureFormat::Depth24Stencil8, [SIZE, SIZE], 1);
		let target = device.create_render_target(&RenderTargetDescriptor { label: "Depth", colors: &[], depth_stencil: Some(RenderTargetAttachment::Surface(depth)), resolve_source: None }).unwrap();
		in_frame(device);
		device.begin_pass(&PassDescriptor { color_actions: [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT], ..create_pass(Some(target), LoadAction::Clear) });
		device.delete_surface(depth);
	});

	// 렌더 판.
	let target = |device: &CheckDevice, colors: &[Option<RenderTargetAttachment>], depth_stencil: Option<RenderTargetAttachment>| device.create_render_target(&RenderTargetDescriptor { label: "Odd", colors, depth_stencil, resolve_source: None }).unwrap();
	let plane = RenderTargetAttachment::new_plane;
	check("색 판이 장치의 한도보다 많다", &|stage, device| { target(device, &[Some(plane(stage.color_texture)); 9], None); });
	check("붙일 것이 없는 판을 짓는다", &|_, device| { target(device, &[], None); });
	check("살아 있지 않은 것을 붙인다", &|stage, device| { target(device, &[Some(plane(Dead::new(stage, device).texture))], None); });
	check("판에 붙이는 쓰임(is_render_target 이나 is_copied)으로 짓지 않았다", &|_, device| { target(device, &[Some(plane(texture(device, plain)))], None); });
	check("없는 단계나 층을 붙인다", &|stage, device| { target(device, &[Some(RenderTargetAttachment::Texture(TextureView { texture: stage.color_texture, level: 1, layer: 0 }))], None); });
	check("색과 깊이의 자리가 바뀌었다", &|stage, device| { target(device, &[Some(plane(stage.depth_texture))], None); });
	check("표면 'Odd': 장치가 판으로 받지 않는 형식이다|판 'Odd': 장치가 판으로 받지 않는 형식이다", &|_, device| { target(device, &[Some(RenderTargetAttachment::Surface(surface(device, TextureFormat::Rgb16Float, [4, 4], 1)))], None); });
	check("붙인 것들의 크기가 다르다", &|stage, device| { target(device, &[Some(plane(stage.color_texture))], Some(RenderTargetAttachment::Surface(surface(device, TextureFormat::Depth24, [4, 4], 1)))); });
	check("붙인 것들의 표본 수가 다르다", &|stage, device| { target(device, &[Some(plane(stage.color_texture))], Some(RenderTargetAttachment::Surface(surface(device, TextureFormat::Depth24, [SIZE, SIZE], 4)))); });
	check(DEAD, &|stage, device| { let resolve_source = Some(Dead::new(stage, device).target); device.create_render_target(&RenderTargetDescriptor { label: "Odd", colors: &[Some(plane(stage.color_texture))], depth_stencil: None, resolve_source }).unwrap(); });
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, _| { stage.lie.set(Lie::Handle); for _ in 0..2 { stage.create_color_target(stage.color_texture); } });
	check(DEAD, &|stage, device| { let _ = device.check_render_target(Dead::new(stage, device).target); });
	let view = |texture: TextureHandle| TextureView { texture, level: 0, layer: 0 };
	check("연 패스가 그리는 판에 붙은 것을 바꾼다", &|stage, device| { stage.open_pass(Some(stage.target)); device.set_render_target_view(stage.target, 0, Some(&view(stage.color_texture))); });
	check(DEAD, &|stage, device| device.set_render_target_view(Dead::new(stage, device).target, 0, None));
	check("색 판이 장치의 한도보다 많다", &|stage, device| device.set_render_target_view(stage.target, 8, None));
	check("붙인 것들의 크기가 다르다", &|stage, device| device.set_render_target_view(stage.target, 0, Some(&view(texture(device, TextureDescriptor { size: [4, 4], ..COLOR })))));
	check(DEAD, &|stage, device| { device.read_target_signature(Some(Dead::new(stage, device).target)); });
	check("장치가 답한 판의 꼴이 붙인 것과 다르다", &|stage, device| { stage.lie.set(Lie::Signature); device.read_target_signature(Some(stage.target)); });
	check(DEAD, &|stage, device| device.delete_render_target(Dead::new(stage, device).target));
	check("연 패스가 그리는 판을 지운다", &|stage, device| { stage.open_pass(Some(stage.target)); device.delete_render_target(stage.target); });
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
}

//==============================================================================
/// 프로그램과 유니폼과 재기의 약속마다 하나씩.
//==============================================================================
#[test]
fn broken_program_contracts_are_caught() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	let descriptor = ProgramDescriptor { label: "Odd", vertex_source: VERTEX_SOURCE, fragment_source: FRAGMENT_SOURCE, attribute_locations: &[], uniform_blocks: &[("TestBlock", 0)], is_deferred: false };
	check("속성 자리가 장치의 한도를 넘는다", &|_, device| { device.create_program(&ProgramDescriptor { attribute_locations: &[("vertexColor", 16)], ..descriptor }).unwrap(); });
	check("한 속성에 자리를 둘 준다", &|_, device| { device.create_program(&ProgramDescriptor { attribute_locations: &[("vertexColor", 1), ("vertexColor", 2)], ..descriptor }).unwrap(); });
	check("장치가 살아 있는 자원의 번호를 다시 주었다", &|stage, device| { stage.lie.set(Lie::Handle); for _ in 0..2 { device.create_program(&descriptor).unwrap(); } });
	check(DEAD, &|stage, device| { device.is_program_built(Dead::new(stage, device).program); });
	check(DEAD, &|stage, device| { let _ = device.finish_program(Dead::new(stage, device).program); });
	check(DEAD, &|stage, device| device.set_program_uniform_block(Dead::new(stage, device).program, "TestBlock", 1));
	check(DEAD, &|stage, device| { device.find_attribute(Dead::new(stage, device).program, "vertexColor"); });
	check(DEAD, &|stage, device| { device.list_integer_attributes(Dead::new(stage, device).program); });
	check(DEAD, &|stage, device| { device.list_samplers(Dead::new(stage, device).program); });
	check(DEAD, &|stage, device| { device.find_uniform(Dead::new(stage, device).program, "shift"); });
	check(DEAD, &|stage, device| { let location = device.find_uniform(stage.program, "shift").unwrap(); device.write_uniform(Dead::new(stage, device).program, &location, UniformValue::Float(2, &[0.0; 2])); });
	check("맡긴 채 끝내지 않은 프로그램이다", &|_, device| { device.find_uniform(device.create_program(&ProgramDescriptor { is_deferred: true, ..descriptor }).unwrap(), "shift"); });
	check(DEAD, &|stage, device| device.delete_program(Dead::new(stage, device).program));
	check("장치가 답한 유니폼이 글에 없다", &|stage, device| { stage.lie.set(Lie::Uniform); device.find_uniform(stage.program, "unknown"); });
	check("장치가 답한 샘플러가 글의 선언과 다르다", &|stage, _| { stage.lie.set(Lie::Sampler); stage.draw_target(); });

	// 유니폼의 값.
	let write = |stage: &Stage, device: &CheckDevice, name: &str, value: UniformValue| device.write_uniform(stage.program, &device.find_uniform(stage.program, name).unwrap(), value);
	check("find_uniform 이 준 자리가 아니다", &|stage, device| device.write_uniform(stage.program, &glow::NativeUniformLocation(500), UniformValue::Float(1, &[0.0])));
	check("유니폼의 타입과 값의 타입이 다르다", &|stage, device| write(stage, device, "shift", UniformValue::Float(3, &[0.0; 3])));
	check("유니폼의 타입과 값의 타입이 다르다", &|stage, device| write(stage, device, "shift", UniformValue::Int(2, &[0; 2])));
	check("유니폼의 타입과 값의 타입이 다르다", &|stage, device| write(stage, device, "shift", UniformValue::Uint(2, &[0; 2])));
	check("값의 수가 유니폼에 맞지 않는다", &|stage, device| write(stage, device, "shift", UniformValue::Float(2, &[0.0; 4])));
	check("샘플러에 정수가 아닌 값을 쓴다", &|stage, device| write(stage, device, "planeTextures", UniformValue::Float(1, &[0.0])));
	check("값의 수가 유니폼에 맞지 않는다", &|stage, device| write(stage, device, "planeTextures", UniformValue::Int(1, &[])));
	check("텍스처 유닛이 장치의 한도를 넘는다", &|stage, device| write(stage, device, "planeTextures", UniformValue::Int(1, &[0, 32])));

	// 파이프라인 미리 짓기와 재기.
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.prepare_pipeline(&stage.create_pipeline(stage.program, stage.vertex_input, None, STATE)); });
	check(DEAD, &|stage, device| device.prepare_pipeline(&stage.create_pipeline(Dead::new(stage, device).program, stage.vertex_input, None, STATE)));
	check(NO_FRAME, &|_, device| { device.begin_timer(None); });
	let in_frame = |device: &CheckDevice| device.begin_frame([SIZE, SIZE]).unwrap();
	check("앞 재기를 닫지 않고 연다", &|_, device| { in_frame(device); device.begin_timer(None); device.begin_timer(None); });
	check(DEAD, &|_, device| { in_frame(device); device.begin_timer(Some(TimerHandle::from_index(NonZeroU32::new(50).unwrap()))); });
	check("연 재기가 없다", &|_, device| device.end_timer());
	check("닫은 재기가 아니다", &|_, device| { in_frame(device); device.read_timer(device.begin_timer(None).unwrap()); });
	check("닫은 재기가 아니다", &|_, device| { in_frame(device); device.delete_timer(device.begin_timer(None).unwrap()); });
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
}

//==============================================================================
/// 프레임과 패스와 고르기의 약속마다 하나씩.
//==============================================================================
#[test]
fn broken_pass_contracts_are_caught() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	let in_frame = |device: &CheckDevice| device.begin_frame([SIZE, SIZE]).unwrap();
	check("앞 프레임을 닫지 않고 연다", &|_, device| { in_frame(device); in_frame(device); });
	check("화면의 크기가 0 이다", &|_, device| device.begin_frame([SIZE, 0]).unwrap());
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.end_frame().unwrap(); });
	check("열지 않은 프레임을 닫는다", &|_, device| device.end_frame().unwrap());
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.flush(); });
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.wait_idle(); });
	check(NO_PASS, &|_, device| device.end_pass());

	// 패스 열기.
	check(IN_PASS, &|stage, device| { stage.open_pass(None); device.begin_pass(&create_pass(Some(stage.target), LoadAction::Clear)); });
	check(NO_FRAME, &|stage, device| device.begin_pass(&create_pass(Some(stage.target), LoadAction::Clear)));
	check("그리는 쓰임(is_render_target)으로 짓지 않은 텍스처에 그린다", &|stage, device| { in_frame(device); let texture = device.create_texture(&TextureDescriptor { usage: TextureUsage { is_copied: true, ..TextureUsage::default() }, ..COLOR }).unwrap(); device.begin_pass(&create_color_pass(stage.create_color_target(texture))); });
	check("비우는 깊이가 0 ~ 1 밖이다", &|_, device| { in_frame(device); device.begin_pass(&PassDescriptor { clear_depth: 1.5, ..create_pass(None, LoadAction::Clear) }); });
	check("붙은 것이 하나도 없는 판을 연다", &|_, device| { in_frame(device); let target = device.create_render_target(&RenderTargetDescriptor { label: "Empty", colors: &[None], depth_stencil: None, resolve_source: None }).unwrap(); device.begin_pass(&PassDescriptor { color_actions: [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT], ..create_color_pass(target) }); });
	check("붙은 것이 없는 자리를 비우거나 버린다", &|stage, device| { in_frame(device); let mut descriptor = create_pass(Some(stage.target), LoadAction::Clear); descriptor.color_actions[1].0 = LoadAction::Clear; device.begin_pass(&descriptor); });
	check("붙은 것이 없는 자리를 비우거나 버린다", &|stage, device| { in_frame(device); let target = stage.create_color_target(stage.color_texture); device.begin_pass(&PassDescriptor { depth_actions: (LoadAction::Clear, StoreAction::Store), ..create_color_pass(target) }); });
	check("지운 텍스처나 표면이 붙어 있다", &|stage, device| { in_frame(device); device.delete_texture(stage.depth_texture); device.begin_pass(&create_pass(Some(stage.target), LoadAction::Clear)); });

	// 패스 안의 고르기. (패스 밖에서 부르는 것과 죽은 자원)
	check(NO_PASS, &|stage, device| device.set_pipeline(&stage.create_pipeline(stage.program, stage.vertex_input, None, STATE)).unwrap());
	check(NO_PASS, &|stage, device| device.set_vertex_input(Some(stage.vertex_input)));
	check(NO_PASS, &|_, device| device.set_constant_attribute(1, [0.0; 4]));
	check(NO_PASS, &|stage, device| device.set_texture(0, Some(stage.plane_texture), None));
	check(NO_PASS, &|stage, device| device.set_uniform_buffer(0, stage.uniform_buffer, None));
	check(NO_PASS, &|_, device| device.set_viewport(FULL_RECT));
	check(NO_PASS, &|_, device| device.set_scissor(None));
	check(NO_PASS, &|_, device| device.set_stencil_reference(1));
	check(NO_PASS, &|_, device| device.set_blend_color([0.0; 4]));
	check(NO_PASS, &|_, device| device.clear_rect(FULL_RECT, &[], [true; 4], None, None));
	check(NO_PASS, &|_, device| device.draw(&PLAIN_DRAW));
	check(DEAD, &|stage, device| { stage.open_pass(None); device.set_vertex_input(Some(Dead::new(stage, device).vertex_input)); });
	check(DEAD, &|stage, device| { stage.open_pass(None); device.set_texture(0, Some(Dead::new(stage, device).texture), None); });
	check(DEAD, &|stage, device| { stage.open_pass(None); device.set_texture(0, None, Some(Dead::new(stage, device).sampler)); });
	check(DEAD, &|stage, device| { stage.open_pass(None); device.set_uniform_buffer(0, Dead::new(stage, device).buffer, None); });
	check("속성 자리가 장치의 한도를 넘는다", &|stage, device| { stage.open_pass(None); device.set_constant_attribute(16, [0.0; 4]); });
	check("텍스처 유닛이 장치의 한도를 넘는다", &|stage, device| { stage.open_pass(None); device.set_texture(32, None, None); });
	check("유니폼 버퍼의 시작 자리가 장치의 맞춤에 맞지 않는다", &|stage, device| { stage.open_pass(None); device.set_uniform_buffer(0, stage.uniform_buffer, Some((16, 80))); });
	check("고른 구간이 비었거나 버퍼 밖으로 나간다", &|stage, device| { stage.open_pass(None); device.set_uniform_buffer(0, stage.uniform_buffer, Some((256, 257))); });
	check("크기가 0 보다 작거나 장치의 한도를 넘는다", &|stage, device| { stage.open_pass(None); device.set_viewport([0, 0, -1, 4]); });
	check("크기가 0 보다 작다", &|stage, device| { stage.open_pass(None); device.set_scissor(Some([0, 0, 4, -1])); });

	// 네모 비우기.
	check("크기가 0 보다 작다", &|stage, device| { stage.open_pass(None); device.clear_rect([0, 0, -1, 1], &[], [true; 4], None, None); });
	check("비우는 깊이가 0 ~ 1 밖이다", &|stage, device| { stage.open_pass(None); device.clear_rect(FULL_RECT, &[], [true; 4], Some(-0.5), None); });
	check("붙은 것이 없는 자리를 비운다", &|stage, device| { stage.open_pass(None); device.clear_rect(FULL_RECT, &[None, Some([0.0; 4])], [true; 4], None, None); });

	// 파이프라인.
	let set_pipeline = |stage: &Stage, device: &CheckDevice, program: ProgramHandle, target: Option<RenderTargetHandle>, state: RenderState| device.set_pipeline(&stage.create_pipeline(program, stage.vertex_input, target, state)).unwrap();
	check(DEAD, &|stage, device| { stage.open_pass(None); set_pipeline(stage, device, Dead::new(stage, device).program, None, STATE); });
	check("파이프라인의 판의 꼴이 연 판과 다르다", &|stage, device| { stage.open_pass(None); set_pipeline(stage, device, stage.program, Some(stage.target), STATE); });
	check("정점 꼴의 번호가 0 이다", &|stage, device| { stage.open_pass(None); device.set_pipeline(&PipelineDescriptor { vertex_layout: 0, ..stage.create_pipeline(stage.program, stage.vertex_input, None, STATE) }).unwrap(); });
	check("붙은 것이 없는 색 판에 그린다", &|stage, device| { stage.open_pass(None); set_pipeline(stage, device, stage.program, None, RenderState { color_attachment_mask: 3, ..STATE }); });
	check("그리는 색 판이 없는데 색 쓰기가 켜져 있다", &|stage, device| { stage.open_pass(None); set_pipeline(stage, device, stage.program, None, RenderState { color_attachment_mask: 0, ..STATE }); });
	let open_color_target = |stage: &Stage, device: &CheckDevice, format: TextureFormat| {
		let target = stage.create_color_target(device.create_texture(&TextureDescriptor { format, ..COLOR }).unwrap());
		in_frame(device);
		device.begin_pass(&create_color_pass(target));
		target
	};
	let flat_state = RenderState { depth: None, ..STATE };
	check("깊이 판이 없는데 깊이를 견준다", &|stage, device| { let target = open_color_target(stage, device, TextureFormat::Rgba8Unorm); set_pipeline(stage, device, stage.program, Some(target), STATE); });
	let stencil_face = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Keep; 3] };
	let stencil = Some(StencilFaces { front: stencil_face, back: stencil_face, read_mask: 0xFF, write_mask: 0xFF });
	check("스텐실 판이 없는데 스텐실을 견준다", &|stage, device| { let target = open_color_target(stage, device, TextureFormat::Rgba8Unorm); set_pipeline(stage, device, stage.program, Some(target), RenderState { stencil, ..flat_state }); });
	check("멀티샘플이 아닌 판에 알파로 표본을 덮는다", &|stage, device| { stage.open_pass(Some(stage.target)); set_pipeline(stage, device, stage.program, Some(stage.target), RenderState { is_alpha_to_coverage: true, ..STATE }); });
	check("섞지 못하는 형식의 색 판에 섞는다", &|stage, device| { stage.lie.set(Lie::Blend); let target = open_color_target(stage, device, TextureFormat::Rgba32Float); set_pipeline(stage, device, stage.program, Some(target), RenderState { blend: Some(BLEND), ..flat_state }); });
	check("조각 셰이더의 출력과 색 판의 형식이 정수와 실수로 갈린다", &|stage, device| { let target = open_color_target(stage, device, TextureFormat::R8Uint); set_pipeline(stage, device, stage.program, Some(target), flat_state); });
	check("점을 그리는데 셰이더가 점의 크기(gl_PointSize)를 쓰지 않는다", &|stage, device| { stage.open_pass(None); set_pipeline(stage, device, stage.program, None, RenderState { topology: Topology::Points, ..STATE }); });
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
}

//==============================================================================
/// 그리기의 약속마다 하나씩.
//==============================================================================
#[test]
fn broken_draw_contracts_are_caught() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	// 화면의 패스에서 다 고른 뒤 한 가지를 어기고 그린다.
	let chosen = |stage: &Stage| { stage.open_pass(None); stage.choose(None); };
	let pipeline = |stage: &Stage, device: &CheckDevice, program: ProgramHandle, vertex_input: VertexInputHandle, state: RenderState| device.set_pipeline(&stage.create_pipeline(program, vertex_input, None, state)).unwrap();

	// 고르지 않은 것.
	check("이 패스에서 뷰포트를 고르지 않았다|이 패스에서 파이프라인을 고르지 않았다|이 패스에서 정점 묶음을 고르지 않았다", &|stage, device| { stage.draw_target(); device.end_pass(); device.begin_pass(&create_pass(None, LoadAction::Clear)); device.draw(&INDEXED_DRAW); });
	check("셰이더가 읽는 유니폼 블록의 버퍼를 이 패스에서 고르지 않았다|앞선 패스에서 고른 유닛을 이 패스에서 다시 고르지 않았다", &|stage, device| {
		stage.draw_target();
		device.end_pass();
		device.begin_pass(&create_pass(None, LoadAction::Clear));
		pipeline(stage, device, stage.program, stage.vertex_input, STATE);
		device.set_vertex_input(Some(stage.vertex_input));
		device.set_viewport(FULL_RECT);
		device.set_texture(0, Some(stage.plane_texture), None);
		device.draw(&INDEXED_DRAW);
	});
	check("앞선 패스에서 고른 고정 정점 속성을 이 패스에서 다시 고르지 않았다", &|stage, device| {
		let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes: &ATTRIBUTES[..1], layouts: &LAYOUTS, buffers: &[(stage.vertex_buffer, 0)], index: None }).unwrap();
		for is_given in [true, false] {
			if is_given {
				stage.open_pass(None);
			}
			else {
				device.end_pass();
				device.begin_pass(&create_pass(None, LoadAction::Clear));
			}
			stage.choose(None);
			pipeline(stage, device, stage.program, vertex_input, STATE);
			device.set_vertex_input(Some(vertex_input));
			if is_given {
				device.set_constant_attribute(1, [1.0; 4]);
			}
			device.draw(&PLAIN_DRAW);
		}
	});

	// 정점과 색인.
	check(DEAD, &|stage, device| { chosen(stage); device.delete_program(stage.program); device.draw(&INDEXED_DRAW); });
	check("read_vertex_layout: 정점 묶음|draw: 정점 묶음", &|stage, device| { chosen(stage); device.delete_vertex_input(stage.vertex_input); device.read_vertex_layout(stage.vertex_input); device.draw(&INDEXED_DRAW); });
	check("고른 뒤에 고친 정점 묶음을 다시 고르지 않았다", &|stage, device| { chosen(stage); device.set_vertex_buffer(stage.vertex_input, 0, stage.vertex_buffer, 0); device.draw(&INDEXED_DRAW); });
	check("고른 뒤에 고친 정점 묶음을 다시 고르지 않았다", &|stage, device| { chosen(stage); device.set_index_buffer(stage.vertex_input, Some((stage.index_buffer, IndexFormat::Uint16))); device.draw(&INDEXED_DRAW); });
	check("파이프라인의 정점 꼴이 고른 정점 묶음과 다르다", &|stage, device| {
		chosen(stage);
		let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes: &[ATTRIBUTES[0], VertexAttribute { format: VertexFormat::Unorm8x4, ..ATTRIBUTES[1] }], layouts: &LAYOUTS, buffers: &[(stage.vertex_buffer, 0)], index: None }).unwrap();
		device.set_vertex_input(Some(vertex_input));
		device.draw(&PLAIN_DRAW);
	});
	check("색인으로 그리는데 정점 묶음에 색인 버퍼가 없다", &|stage, device| { device.set_index_buffer(stage.vertex_input, None); chosen(stage); device.draw(&INDEXED_DRAW); });
	check("버퍼 'Indices': 그리기가 버퍼 밖을 읽는다", &|stage, device| { chosen(stage); device.draw(&DrawCall { first: 1, ..INDEXED_DRAW }); });
	check("버퍼 'Vertices': 그리기가 버퍼 밖을 읽는다", &|stage, device| { chosen(stage); device.draw(&DrawCall { first: 1, ..PLAIN_DRAW }); });
	check("버퍼 'Vertices': 그리기가 버퍼 밖을 읽는다", &|stage, device| { device.write_buffer(stage.index_buffer, 4, &4u16.to_ne_bytes(), false); chosen(stage); device.draw(&INDEXED_DRAW); });
	check("그리기가 지운 버퍼를 읽는다", &|stage, device| { chosen(stage); device.delete_buffer(stage.vertex_buffer); device.draw(&PLAIN_DRAW); });
	check("이어진 삼각형의 색인에 끊는 번호가 있다", &|stage, device| {
		// 정점 셋은 버퍼를 읽지 않는 셰이더로 그려, 끊는 번호 말고는 걸리지 않게 한다.
		let program = create_program(device, "#version 300 es\nout vec4 fragmentColor;\nvoid main() {\n\tfragmentColor = vec4(1.0);\n\tgl_Position = vec4(0.0);\n}\n", FRAGMENT_SOURCE);
		device.write_uniform(program, &device.find_uniform(program, "planeTextures").unwrap(), UniformValue::Int(1, &[0, 2]));
		device.write_buffer(stage.index_buffer, 0, &u16::MAX.to_ne_bytes(), false);
		chosen(stage);
		pipeline(stage, device, program, stage.vertex_input, RenderState { topology: Topology::TriangleStrip, ..STATE });
		device.draw(&INDEXED_DRAW);
	});
	let number_attributes = [ATTRIBUTES[0], VertexAttribute { location: 2, buffer_slot: 0, format: VertexFormat::Uint16x4, offset: 12 }];
	let choose_numbers = |stage: &Stage, device: &CheckDevice, attributes: &[VertexAttribute]| {
		chosen(stage);
		let program = create_program(device, NUMBER_VERTEX_SOURCE, FRAGMENT_SOURCE);
		device.write_uniform(program, &device.find_uniform(program, "planeTextures").unwrap(), UniformValue::Int(1, &[0, 2]));
		let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes, layouts: &LAYOUTS, buffers: &[(stage.vertex_buffer, 0)], index: None }).unwrap();
		pipeline(stage, device, program, vertex_input, STATE);
		device.set_vertex_input(Some(vertex_input));
	};
	check("정점 번호를 읽는 셰이더를 첫 정점이 0 이 아니게 그린다", &|stage, device| { choose_numbers(stage, device, &number_attributes); device.draw(&DrawCall { first: 1, count: 3, ..PLAIN_DRAW }); });
	check("정수로 읽는 속성을 고정 값으로 준다", &|stage, device| { choose_numbers(stage, device, &number_attributes[..1]); device.draw(&PLAIN_DRAW); });
	check("속성의 형식과 셰이더의 타입이 정수와 실수로 갈린다", &|stage, device| { choose_numbers(stage, device, &[number_attributes[0], VertexAttribute { format: VertexFormat::Float2, ..number_attributes[1] }]); device.draw(&PLAIN_DRAW); });

	// 유니폼 블록.
	check("유니폼 블록보다 작은 구간을 골랐다", &|stage, device| { chosen(stage); device.set_uniform_buffer(0, stage.uniform_buffer, Some((0, 64))); device.draw(&INDEXED_DRAW); });
	check("그리기가 지운 버퍼를 읽는다", &|stage, device| { chosen(stage); device.delete_buffer(stage.uniform_buffer); device.draw(&INDEXED_DRAW); });
	check("셰이더가 읽는 유니폼 블록의 버퍼를 이 패스에서 고르지 않았다", &|stage, device| { chosen(stage); device.set_program_uniform_block(stage.program, "TestBlock", 5); device.draw(&INDEXED_DRAW); });

	// 텍스처.
	check("그리기가 지운 텍스처를 읽는다", &|stage, device| { chosen(stage); device.delete_texture(stage.plane_texture); device.draw(&INDEXED_DRAW); });
	check("그리기가 지운 샘플러로 읽는다", &|stage, device| { chosen(stage); let sampler = device.create_sampler(&NEAREST).unwrap(); device.set_texture(0, Some(stage.plane_texture), Some(sampler)); device.delete_sampler(sampler); device.draw(&INDEXED_DRAW); });
	check("고른 뒤에 샘플러를 바꾼 텍스처를 다시 고르지 않았다", &|stage, device| { chosen(stage); device.set_texture_sampler(stage.plane_texture, &NEAREST); device.draw(&INDEXED_DRAW); });
	let draw_with_texture = |stage: &Stage, device: &CheckDevice, descriptor: TextureDescriptor| { let texture = device.create_texture(&descriptor).unwrap(); chosen(stage); device.set_texture(0, Some(texture), None); device.draw(&INDEXED_DRAW); };
	let filled = TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 256]] }), ..TextureDescriptor::new_plane("Odd", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST) };
	check("텍스처의 꼴이 셰이더가 읽는 것과 다르다", &|stage, device| draw_with_texture(stage, device, TextureDescriptor { shape: TextureShape::Array(1), ..filled }));
	check("셰이더가 읽는 쓰임(is_sampled)으로 짓지 않았다", &|stage, device| draw_with_texture(stage, device, TextureDescriptor { usage: TextureUsage::default(), ..filled }));
	check("텍스처의 형식과 셰이더의 샘플러가 정수와 실수로 갈린다", &|stage, device| draw_with_texture(stage, device, TextureDescriptor { format: TextureFormat::R8Uint, initial_data: Some(TextureData { format: TextureFormat::R8Uint, image_list: &[&[0; 64]] }), ..filled }));
	check("텍스처의 형식과 셰이더의 샘플러가 정수와 실수로 갈린다|거르지 못하는 형식을 선형으로 읽는다", &|stage, device| draw_with_texture(stage, device, TextureDescriptor { sampler: SamplerDescriptor::new(true, MipmapFilter::None, WrapMode::Repeat), format: TextureFormat::R8Uint, initial_data: Some(TextureData { format: TextureFormat::R8Uint, image_list: &[&[0; 64]] }), ..filled }));
	let choose_shadow = |stage: &Stage, device: &CheckDevice, sampler: SamplerDescriptor| {
		stage.open_pass(Some(stage.target));
		device.end_pass();
		device.set_texture_sampler(stage.depth_texture, &sampler);
		device.begin_pass(&create_pass(None, LoadAction::Clear));
		stage.choose(None);
		pipeline(stage, device, create_program(device, VERTEX_SOURCE, SHADOW_FRAGMENT_SOURCE), stage.vertex_input, STATE);
		device.set_texture(0, Some(stage.depth_texture), None);
	};
	check("깊이 견주기가 셰이더의 샘플러와 다르다", &|stage, device| { choose_shadow(stage, device, NEAREST); device.draw(&INDEXED_DRAW); });

	// 되먹임.
	check("그리는 색 판의 텍스처를 읽는다. (되먹임)", &|stage, device| { stage.draw_target(); device.set_texture(0, Some(stage.color_texture), None); device.draw(&INDEXED_DRAW); });
	check("그리는 색 판의 텍스처를 읽는다. (되먹임)", &|stage, device| {
		// 쓰지 않는 색 판이라도 읽지 못한다.
		stage.draw_target();
		device.set_pipeline(&stage.create_pipeline(stage.program, stage.vertex_input, Some(stage.target), RenderState { color_attachment_mask: 0, color_write: [false; 4], ..STATE })).unwrap();
		device.set_texture(0, Some(stage.color_texture), None);
		device.draw(&INDEXED_DRAW);
	});
	let open_depth_reader = |stage: &Stage, device: &CheckDevice, is_depth_written: bool| {
		// 깊이를 한 번 비운 뒤, 이어 여는 패스에서 그 깊이를 읽는다.
		device.begin_frame([SIZE, SIZE]).unwrap();
		stage.clear_target(stage.target);
		device.begin_pass(&create_pass(Some(stage.target), LoadAction::Load));
		stage.choose(Some(stage.target));
		let program = create_program(device, VERTEX_SOURCE, DEPTH_FRAGMENT_SOURCE);
		device.set_pipeline(&stage.create_pipeline(program, stage.vertex_input, Some(stage.target), RenderState { depth: Some((CompareFunction::LessEqual, is_depth_written)), ..STATE })).unwrap();
		device.set_texture(0, Some(stage.depth_texture), None);
		device.draw(&INDEXED_DRAW);
	};
	check("이 패스에서 읽은 깊이 텍스처에 쓴다. (되먹임)", &|stage, device| open_depth_reader(stage, device, true));
	check("이 패스가 쓴 깊이 판의 텍스처를 읽는다. (되먹임)|이 패스에서 읽은 깊이 텍스처에 쓴다. (되먹임)", &|stage, device| { open_depth_reader(stage, device, true); device.draw(&INDEXED_DRAW); });
	check("이 패스가 쓴 깊이 판의 텍스처를 읽는다. (되먹임)", &|stage, device| {
		// 깊이를 쓰지 않고 그려도, 비우며 연 패스에서는 읽지 못한다.
		stage.open_pass(Some(stage.target));
		stage.choose_state(create_program(device, VERTEX_SOURCE, DEPTH_FRAGMENT_SOURCE), Some(stage.target), RenderState { depth: Some((CompareFunction::LessEqual, false)), ..STATE });
		device.set_texture(0, Some(stage.depth_texture), None);
		device.draw(&INDEXED_DRAW);
	});
	check("clear_rect: 판 'Target': 이 패스에서 읽은 깊이 텍스처에 쓴다. (되먹임)", &|stage, device| { open_depth_reader(stage, device, false); device.clear_rect(FULL_RECT, &[], [true; 4], Some(1.0), None); });
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
}

//==============================================================================
/// 옮기기와 풀기와 읽기의 약속마다 하나씩.
//==============================================================================
#[test]
fn broken_copy_contracts_are_caught() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	let in_frame = |device: &CheckDevice| device.begin_frame([SIZE, SIZE]).unwrap();
	// 두 판을 비운 프레임. (원본은 Target, 대상은 다른 색 판)
	let prepared = |stage: &Stage, device: &CheckDevice, format: TextureFormat| {
		in_frame(device);
		stage.clear_target(stage.target);
		stage.clear_target(stage.multisample_target);
		stage.create_color_target(device.create_texture(&TextureDescriptor { format, ..COLOR }).unwrap())
	};
	let rgba = TextureFormat::Rgba8Unorm;

	// 옮기기.
	check(NO_FRAME, &|stage, device| { let other = prepared(stage, device, rgba); device.end_frame().unwrap(); device.blit(&create_blit(Some(stage.target), Some(other))); });
	check(IN_PASS, &|stage, device| { let other = prepared(stage, device, rgba); device.begin_pass(&create_pass(None, LoadAction::Clear)); device.blit(&create_blit(Some(stage.target), Some(other))); });
	check(DEAD, &|stage, device| { prepared(stage, device, rgba); device.blit(&create_blit(Some(stage.target), Some(Dead::new(stage, device).target))); });
	check("읽을 자리에 붙은 것이 없다", &|stage, device| { let other = prepared(stage, device, rgba); device.blit(&BlitDescriptor { source_attachment_index: 1, ..create_blit(Some(stage.target), Some(other)) }); });
	check("쓸 자리에 붙은 것이 없다", &|stage, device| { let other = prepared(stage, device, rgba); device.blit(&BlitDescriptor { target_attachment_index: 1, ..create_blit(Some(stage.target), Some(other)) }); });
	check("같은 이미지 안에서 옮긴다", &|stage, device| { prepared(stage, device, rgba); device.blit(&create_blit(Some(stage.target), Some(stage.target))); });
	check("멀티샘플 판으로 옮긴다", &|stage, device| { prepared(stage, device, rgba); device.blit(&create_blit(Some(stage.target), Some(stage.multisample_target))); });
	check("멀티샘플 판을 풀 때 두 네모나 형식이 다르거나 정수 형식이다", &|stage, device| { let other = prepared(stage, device, rgba); device.blit(&BlitDescriptor { target_rect: [0, 0, 4, 4], ..create_blit(Some(stage.multisample_target), Some(other)) }); });
	check("정수 색 판을 실수 색 판과 옮기거나 선형으로 거른다", &|stage, device| { let other = prepared(stage, device, TextureFormat::R8Uint); device.blit(&create_blit(Some(stage.target), Some(other))); });
	check("한쪽만 sRGB 인 색 판 사이에서 옮긴다", &|stage, device| { let other = prepared(stage, device, TextureFormat::Rgba8UnormSrgb); device.blit(&create_blit(Some(stage.target), Some(other))); });
	check("네모가 판 밖으로 나간다", &|stage, device| { let other = prepared(stage, device, rgba); device.blit(&BlitDescriptor { source_rect: [1, 0, 9, 8], ..create_blit(Some(stage.target), Some(other)) }); });
	let depth_target = |device: &CheckDevice, format: TextureFormat| {
		let depth = device.create_texture(&TextureDescriptor { format, ..DEPTH }).unwrap();
		device.create_render_target(&RenderTargetDescriptor { label: "Depth", colors: &[], depth_stencil: Some(RenderTargetAttachment::new_plane(depth)), resolve_source: None }).unwrap()
	};
	check("깊이와 스텐실을 다른 형식으로 옮기거나 선형으로 거른다", &|stage, device| { prepared(stage, device, rgba); let other = depth_target(device, TextureFormat::Depth24); device.blit(&BlitDescriptor::new_depth(Some(stage.target), FULL_RECT, Some(other), FULL_RECT, false)); });
	check("스텐실이 없는 판에서 스텐실을 옮긴다", &|stage, device| {
		prepared(stage, device, rgba);
		let [source, other] = [TextureFormat::Depth24; 2].map(|format| depth_target(device, format));
		device.begin_pass(&PassDescriptor { color_actions: [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT], stencil_actions: (LoadAction::Load, StoreAction::Store), ..create_pass(Some(source), LoadAction::Clear) });
		device.end_pass();
		device.blit(&BlitDescriptor::new_depth(Some(source), FULL_RECT, Some(other), FULL_RECT, true));
	});

	// 풀기.
	let resolve = |stage: &Stage, target: RenderTargetHandle| ResolveDescriptor::new_color(stage.multisample_target, Some(target), [SIZE, SIZE]);
	check(NO_FRAME, &|stage, device| { let other = prepared(stage, device, rgba); device.end_frame().unwrap(); device.resolve_target(&resolve(stage, other)); });
	check("다른 판의 패스가 열린 채로 푼다", &|stage, device| { let other = prepared(stage, device, rgba); device.begin_pass(&create_pass(None, LoadAction::Clear)); device.resolve_target(&resolve(stage, other)); });
	check("멀티샘플 판에서 멀티샘플이 아닌 판으로 푸는 것이 아니다", &|stage, device| { let other = prepared(stage, device, rgba); device.resolve_target(&ResolveDescriptor { source: stage.target, ..resolve(stage, other) }); });
	check("두 판의 크기가 받은 크기와 다르다", &|stage, device| { let other = prepared(stage, device, rgba); device.resolve_target(&ResolveDescriptor { size: [4, 4], ..resolve(stage, other) }); });
	check("두 판의 형식이 다르거나 풀 수 없는 형식이다", &|stage, device| { let other = prepared(stage, device, TextureFormat::Rgba16Float); device.resolve_target(&resolve(stage, other)); });
	check("연 패스가 읽은 텍스처에 그 패스를 닫으며 푼다", &|stage, device| {
		let read_texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: rgba, image_list: &[&[0; 256]] }), ..COLOR }).unwrap();
		let other = stage.create_color_target(read_texture);
		stage.open_pass(Some(stage.multisample_target));
		stage.choose(Some(stage.multisample_target));
		device.set_texture(0, Some(read_texture), None);
		device.draw(&INDEXED_DRAW);
		device.resolve_target(&resolve(stage, other));
	});

	// 텍스처로 옮기기.
	let copied = TextureDescriptor { usage: TextureUsage { is_sampled: true, is_copied: true, ..TextureUsage::default() }, ..TextureDescriptor::new_plane("Copied", rgba, [SIZE, SIZE], NEAREST) };
	let copy = |stage: &Stage, device: &CheckDevice, source: RenderTargetHandle, source_origin: [i32; 2], descriptor: TextureDescriptor| { prepared(stage, device, rgba); device.copy_target_to_texture(Some(source), source_origin, device.create_texture(&descriptor).unwrap(), &FULL_REGION); };
	check(NO_FRAME, &|stage, device| { prepared(stage, device, rgba); device.end_frame().unwrap(); device.copy_target_to_texture(Some(stage.target), [0, 0], device.create_texture(&copied).unwrap(), &FULL_REGION); });
	check(DEAD, &|stage, device| { prepared(stage, device, rgba); device.copy_target_to_texture(Some(stage.target), [0, 0], Dead::new(stage, device).texture, &FULL_REGION); });
	check("네모가 텍스처 밖으로 나간다", &|stage, device| copy(stage, device, stage.target, [0, 0], TextureDescriptor { size: [4, 8], ..copied }));
	check("복사하는 쓰임(is_copied)으로 짓지 않았다", &|stage, device| copy(stage, device, stage.target, [0, 0], TextureDescriptor { usage: TextureUsage { is_sampled: true, ..TextureUsage::default() }, ..copied }));
	check("멀티샘플 판에서 옮긴다", &|stage, device| copy(stage, device, stage.multisample_target, [0, 0], copied));
	check("네모가 판 밖으로 나간다", &|stage, device| copy(stage, device, stage.target, [1, 0], copied));
	check("한쪽만 sRGB 인 색 판과 텍스처 사이에서 옮긴다", &|stage, device| copy(stage, device, stage.target, [0, 0], TextureDescriptor { format: TextureFormat::Rgba8UnormSrgb, ..copied }));
	check("판의 채널이 텍스처의 채널을 다 갖지 않거나 정수와 실수로 갈린다", &|stage, device| copy(stage, device, stage.target, [0, 0], TextureDescriptor { format: TextureFormat::R8Uint, ..copied }));
	check("같은 이미지 안에서 옮긴다", &|stage, device| { prepared(stage, device, rgba); device.copy_target_to_texture(Some(stage.target), [0, 0], stage.color_texture, &FULL_REGION); });

	// 읽기.
	let read = |device: &CheckDevice, source: RenderTargetHandle, rect: [i32; 4], format: TextureFormat| device.read_target(Some(source), 0, rect, format, &mut [0; 1024]).unwrap();
	check(NO_FRAME, &|stage, device| { prepared(stage, device, rgba); device.end_frame().unwrap(); read(device, stage.target, FULL_RECT, rgba); });
	check("멀티샘플 판에서 읽는다", &|stage, device| { prepared(stage, device, rgba); read(device, stage.multisample_target, FULL_RECT, rgba); });
	check("네모가 판 밖으로 나간다", &|stage, device| { prepared(stage, device, rgba); read(device, stage.target, [0, -1, 4, 4], rgba); });
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
}

//==============================================================================
/// 주의마다 하나씩. (어긋남은 적히지 않는다)
//==============================================================================
#[test]
fn doubtful_calls_are_noted_as_warnings() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, false, expected, run);
	let in_frame = |device: &CheckDevice| device.begin_frame([SIZE, SIZE]).unwrap();
	let plain = TextureDescriptor::new_plane("Odd", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST);
	check("압축 텍스처의 크기가 블록의 배수가 아니다", &|_, device| { device.create_texture(&TextureDescriptor { format: TextureFormat::Compressed(CompressedTextureFormat::Bc1Rgb, ColorSpace::Gamma), size: [6, 8], ..plain }).unwrap(); });
	check("쓴 적이 없는 0 단계로 밉맵을 짓는다", &|_, device| { in_frame(device); device.generate_mipmap(device.create_texture(&TextureDescriptor { level_count: 2, ..plain }).unwrap()); });
	check("지은 종류와 다른 쓰임으로 건다", &|stage, device| device.set_index_buffer(stage.vertex_input, Some((stage.vertex_buffer, IndexFormat::Uint16))));
	check("지은 종류와 다른 쓰임으로 건다", &|stage, device| device.set_vertex_buffer(stage.vertex_input, 0, stage.uniform_buffer, 0));
	check("지은 종류와 다른 쓰임으로 건다", &|stage, device| { stage.open_pass(None); device.set_uniform_buffer(0, stage.vertex_buffer, None); });
	check("지은 종류와 다른 쓰임으로 건다", &|stage, device| { device.create_vertex_input(&VertexInputDescriptor { index: Some((stage.vertex_buffer, IndexFormat::Uint16)), ..VertexInputDescriptor::default() }).unwrap(); });
	check("read_buffer: 버퍼 'Odd': 쓴 적이 없는 바이트를 읽는다", &|_, device| { in_frame(device); let buffer = device.create_buffer(&BufferDescriptor::new_empty("Odd", BufferKind::Vertex, BufferUpdate::Rarely, 8)).unwrap(); device.write_buffer(buffer, 0, &[0; 4], false); device.read_buffer(buffer); });
	check("그리기가 쓴 적이 없는 바이트를 읽는다", &|stage, device| { let buffer = device.create_buffer(&BufferDescriptor::new_empty("Odd", BufferKind::Vertex, BufferUpdate::Rarely, 112)).unwrap(); device.write_buffer(buffer, 0, &[0; 100], false); device.set_vertex_buffer(stage.vertex_input, 0, buffer, 0); stage.draw_target(); });
	check("아직 도는 프레임이 읽을 수 있는 자리에 쓴다", &|stage, device| {
		let buffer = device.create_buffer(&BufferDescriptor::new_filled("Ring", BufferKind::Uniform, BufferUpdate::Cycled, &[0; 512])).unwrap();
		stage.open_pass(None);
		stage.choose(None);
		device.set_uniform_buffer(0, buffer, Some((0, 80)));
		device.draw(&INDEXED_DRAW);
		// 읽지 않은 자리와, 프레임이 충분히 지난 자리는 된다.
		device.write_buffer(buffer, 256, &[0; 80], false);
		device.end_pass();
		device.end_frame().unwrap();
		for _ in 0..CYCLED_FRAME_COUNT {
			in_frame(device);
			device.end_frame().unwrap();
		}
		device.write_buffer(buffer, 0, &[0; 80], false);
		assert_eq!(CHECK_LOG.with(|log| log.borrow().warning_table.len()), 0);
		stage.draw_target();
		device.set_uniform_buffer(0, buffer, Some((0, 80)));
		device.draw(&INDEXED_DRAW);
		device.write_buffer(buffer, 64, &[0; 16], false);
	});
	check("정해지지 않은 내용을 이어 그린다", &|_, device| { in_frame(device); device.begin_pass(&PassDescriptor { color_actions: [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT], ..create_pass(None, LoadAction::Clear) }); });
	check("화면의 색: 정해지지 않은 내용을 이어 그린다", &|stage, device| {
		// 앞 프레임에 그린 화면은 남지 않는다.
		stage.open_pass(None);
		device.end_pass();
		device.end_frame().unwrap();
		in_frame(device);
		device.begin_pass(&PassDescriptor { depth_actions: (LoadAction::Clear, StoreAction::Store), stencil_actions: (LoadAction::Clear, StoreAction::Store), ..create_pass(None, LoadAction::Load) });
	});
	check("정해지지 않은 스텐실을 이어 그린다", &|_, device| { in_frame(device); device.begin_pass(&PassDescriptor { stencil_actions: (LoadAction::Load, StoreAction::Store), ..create_pass(None, LoadAction::Clear) }); });
	check("표면 'Samples': 정해지지 않은 내용을 이어 그린다", &|stage, device| {
		// 버리며 닫은 색은 정해지지 않은 것이 된다.
		in_frame(device);
		let mut descriptor = create_pass(Some(stage.multisample_target), LoadAction::Clear);
		descriptor.color_actions[0].1 = StoreAction::Discard;
		device.begin_pass(&descriptor);
		device.end_pass();
		device.begin_pass(&create_pass(Some(stage.multisample_target), LoadAction::Load));
	});
	check("정해지지 않은 내용을 이어 그린다|정해지지 않은 스텐실을 이어 그린다", &|stage, device| {
		in_frame(device);
		device.begin_pass(&PassDescriptor { depth_actions: (LoadAction::Clear, StoreAction::Discard), stencil_actions: (LoadAction::Clear, StoreAction::Discard), ..create_pass(Some(stage.target), LoadAction::Clear) });
		device.end_pass();
		device.begin_pass(&create_pass(Some(stage.target), LoadAction::Load));
	});
	check("정해지지 않은 내용을 이어 그린다", &|stage, device| {
		// 풀면서 버린 색.
		in_frame(device);
		device.begin_pass(&create_pass(Some(stage.multisample_target), LoadAction::Clear));
		device.resolve_target(&ResolveDescriptor { is_source_discarded: true, ..ResolveDescriptor::new_color(stage.multisample_target, Some(stage.target), [SIZE, SIZE]) });
		device.begin_pass(&create_pass(Some(stage.multisample_target), LoadAction::Load));
	});
	check("정해지지 않은 내용을 읽는다", &|stage, device| {
		in_frame(device);
		let mut descriptor = create_pass(Some(stage.target), LoadAction::Clear);
		descriptor.color_actions[0].1 = StoreAction::Discard;
		device.begin_pass(&descriptor);
		device.end_pass();
		device.read_target(Some(stage.target), 0, FULL_RECT, TextureFormat::Rgba8Unorm, &mut [0; 256]).unwrap();
	});
	check("조각 셰이더의 출력이 없는 색 판에 그린다", &|stage, device| {
		let second = device.create_texture(&COLOR).unwrap();
		let target = device.create_render_target(&RenderTargetDescriptor { label: "Two", colors: &[Some(RenderTargetAttachment::new_plane(stage.color_texture)), Some(RenderTargetAttachment::new_plane(second))], depth_stencil: None, resolve_source: None }).unwrap();
		in_frame(device);
		let mut descriptor = create_color_pass(target);
		descriptor.color_actions[1].0 = LoadAction::Clear;
		device.begin_pass(&descriptor);
		device.set_pipeline(&stage.create_pipeline(stage.program, stage.vertex_input, Some(target), RenderState { color_attachment_mask: 3, depth: None, ..STATE })).unwrap();
	});
	check("어느 기기에서나 되는 읽기의 형식이 아니다", &|stage, device| { in_frame(device); stage.clear_target(stage.target); device.read_target(Some(stage.target), 0, FULL_RECT, TextureFormat::Rgba32Float, &mut [0; 1024]).unwrap(); });
	check("빈 유닛을 읽는다", &|stage, device| { stage.open_pass(None); stage.choose(None); device.set_texture(2, None, None); device.draw(&INDEXED_DRAW); });
	check("쓴 적이 없는 텍스처를 읽는다", &|stage, device| { let texture = device.create_texture(&plain).unwrap(); stage.open_pass(None); stage.choose(None); device.set_texture(0, Some(texture), None); device.draw(&INDEXED_DRAW); });
	check("쓴 적이 없는 텍스처를 읽는다", &|stage, device| {
		// 0 단계만 쓴 텍스처를 밉맵까지 읽는다.
		let texture = device.create_texture(&TextureDescriptor { level_count: 2, sampler: SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat), initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 256]] }), ..plain }).unwrap();
		stage.open_pass(None);
		stage.choose(None);
		device.set_texture(0, Some(texture), None);
		device.draw(&INDEXED_DRAW);
	});
	check("글의 선언을 읽지 못해 셰이더에 기대는 검사를 넘어간다", &|stage, device| { stage.lie.set(Lie::Program); create_program(device, "#version 300 es\n#if\nvoid main() {\n}\n", FRAGMENT_SOURCE); });
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
}

//==============================================================================
/// 자원의 번호를 다시 쓰는 장치에서도 지운 것과 새것을 가른다. (OpenGL 은 지운 이름을 바로 다시 준다)
//==============================================================================
#[test]
fn reused_handles_are_new_resources() {
	let mut failure_list = Vec::new();
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	let filled = TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 256]] }), ..COLOR };
	// 같은 번호의 텍스처를 짓고, 지우고 다시 짓는다.
	let create_texture = |stage: &Stage, device: &CheckDevice| {
		stage.lie.set(Lie::Handle);
		let texture = device.create_texture(&filled).unwrap();
		stage.lie.set(Lie::None);
		texture
	};
	let replace_texture = |stage: &Stage, device: &CheckDevice, texture: TextureHandle| {
		device.delete_texture(texture);
		assert_eq!(create_texture(stage, device), texture);
	};
	check("지운 텍스처나 표면이 붙어 있다", &|stage, device| {
		let texture = create_texture(stage, device);
		let target = stage.create_color_target(texture);
		replace_texture(stage, device, texture);
		device.begin_frame([SIZE, SIZE]).unwrap();
		device.begin_pass(&create_color_pass(target));
	});
	check("그리기가 지운 텍스처를 읽는다", &|stage, device| {
		let texture = create_texture(stage, device);
		stage.open_pass(None);
		stage.choose(None);
		device.set_texture(0, Some(texture), None);
		replace_texture(stage, device, texture);
		device.draw(&INDEXED_DRAW);
	});
	check("그리기가 지운 버퍼를 읽는다", &|stage, device| {
		let create_buffer = || {
			stage.lie.set(Lie::Handle);
			let buffer = device.create_buffer(&BufferDescriptor::new_filled("Again", BufferKind::Vertex, BufferUpdate::Rarely, &[0; 4 * 28])).unwrap();
			stage.lie.set(Lie::None);
			buffer
		};
		let buffer = create_buffer();
		device.set_vertex_buffer(stage.vertex_input, 0, buffer, 0);
		device.delete_buffer(buffer);
		assert_eq!(create_buffer(), buffer);
		stage.draw_target();
	});
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));
	// 패스가 읽은 뒤 지우고 다시 지은 텍스처는 읽지 않은 것이다.
	take_check_log();
	let stage = Stage::new();
	let texture = create_texture(&stage, &stage.device);
	stage.open_pass(None);
	stage.choose(None);
	stage.device.set_texture(0, Some(texture), None);
	stage.device.draw(&INDEXED_DRAW);
	replace_texture(&stage, &stage.device, texture);
	stage.device.write_texture(texture, &FULL_REGION, TextureFormat::Rgba8Unorm, &[0; 256], 32);
	assert_eq!(take_check_log(), (Vec::new(), Vec::new()));
}

//==============================================================================
/// 고친 것을 따라간다. (버퍼의 내용과 크기, 더한 속성, 인스턴스의 끝, 밉 단계마다의 되먹임과 내용, 버린 판에 그린 것)
//==============================================================================
#[test]
fn edits_are_followed() {
	let mut failure_list = Vec::new();
	let out_of_buffer = "그리기가 버퍼 밖을 읽는다";
	let wide_indices = |stage: &Stage, device: &CheckDevice, last_index: u32| {
		let bytes: Vec<u8> = [0u32, 1, 2, 2, 1, last_index].iter().flat_map(|index| index.to_ne_bytes()).collect();
		device.write_buffer(stage.index_buffer, 0, &bytes, true);
		device.set_index_buffer(stage.vertex_input, Some((stage.index_buffer, IndexFormat::Uint32)));
	};
	let create_instances = |device: &CheckDevice, stage: &Stage| {
		let buffer = device.create_buffer(&BufferDescriptor::new_filled("Instances", BufferKind::Vertex, BufferUpdate::Rarely, &[0; 3 * 16])).unwrap();
		device.create_vertex_input(&VertexInputDescriptor { attributes: &[ATTRIBUTES[0], VertexAttribute { buffer_slot: 1, offset: 0, ..ATTRIBUTES[1] }], layouts: &[LAYOUTS[0], VertexBufferLayout { stride: 16, is_per_instance: true }], buffers: &[(stage.vertex_buffer, 0), (buffer, 0)], index: None }).unwrap()
	};
	let draw_instances = |stage: &Stage, device: &CheckDevice, instance_count: u32| {
		let vertex_input = create_instances(device, stage);
		stage.open_pass(None);
		stage.choose(None);
		device.set_pipeline(&stage.create_pipeline(stage.program, vertex_input, None, STATE)).unwrap();
		device.set_vertex_input(Some(vertex_input));
		device.draw(&DrawCall { instance_count, ..PLAIN_DRAW });
	};
	// 밉 단계 1 에 그리며 0 단계를 읽는다.
	let draw_level = |stage: &Stage, device: &CheckDevice, level_range: [u8; 2]| {
		let texture = device.create_texture(&TextureDescriptor { level_count: 2, sampler: SamplerDescriptor { level_range, ..SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat) }, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 256], &[0; 64]] }), ..COLOR }).unwrap();
		let target = device.create_render_target(&RenderTargetDescriptor { label: "Level", colors: &[Some(RenderTargetAttachment::Texture(TextureView { texture, level: 1, layer: 0 }))], depth_stencil: None, resolve_source: None }).unwrap();
		device.begin_frame([SIZE, SIZE]).unwrap();
		device.begin_pass(&create_color_pass(target));
		stage.choose_state(stage.program, Some(target), RenderState { depth: None, ..STATE });
		device.set_texture(0, Some(texture), None);
		device.draw(&INDEXED_DRAW);
	};
	let mut check = |expected: &str, run: &dyn Fn(&Stage, &CheckDevice)| check_case(&mut failure_list, true, expected, run);
	check(out_of_buffer, &|stage, device| { wide_indices(stage, device, 4); stage.draw_target(); });
	check(out_of_buffer, &|stage, device| { stage.draw_target(); device.write_buffer(stage.index_buffer, 10, &4u16.to_ne_bytes(), false); device.draw(&INDEXED_DRAW); });
	check(out_of_buffer, &|stage, device| { device.write_buffer(stage.vertex_buffer, 0, &[0; 3 * 28], true); stage.draw_target(); });
	check(out_of_buffer, &|stage, device| draw_instances(stage, device, 4));
	check("고른 뒤에 고친 정점 묶음을 다시 고르지 않았다|파이프라인의 정점 꼴이 고른 정점 묶음과 다르다", &|stage, device| {
		stage.draw_target();
		device.add_vertex_attributes(stage.vertex_input, &VertexInputDescriptor { attributes: &[VertexAttribute { location: 5, ..ATTRIBUTES[0] }], layouts: &LAYOUTS, buffers: &[(stage.vertex_buffer, 0)], index: None });
		device.draw(&INDEXED_DRAW);
	});
	check("그리는 색 판의 텍스처를 읽는다. (되먹임)", &|stage, device| draw_level(stage, device, [0, 1]));
	assert!(failure_list.is_empty(), "{}", failure_list.join("\n"));

	// 어기지 않은 쪽.
	take_check_log();
	let check_silent = |name: &str, run: &dyn Fn(&Stage, &CheckDevice)| {
		let stage = Stage::new();
		run(&stage, &stage.device);
		assert_eq!(take_check_log(), (Vec::new(), Vec::new()), "{}", name);
	};
	check_silent("고쳐 쓴 색인", &|stage, device| {
		wide_indices(stage, device, 3);
		stage.draw_target();
		device.write_buffer(stage.index_buffer, 20, &2u32.to_ne_bytes(), false);
		device.draw(&INDEXED_DRAW);
	});
	check_silent("인스턴스 셋", &|stage, device| draw_instances(stage, device, 3));
	check_silent("읽을 단계를 좁힌 밉", &|stage, device| draw_level(stage, device, [0, 0]));
	check_silent("지은 밉맵과 밉을 읽지 않는 거르기", &|stage, device| {
		let descriptor = TextureDescriptor { level_count: 3, sampler: SamplerDescriptor::new(true, MipmapFilter::Linear, WrapMode::Repeat), initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 256]] }), ..TextureDescriptor::new_plane("Levels", TextureFormat::Rgba8Unorm, [SIZE, SIZE], NEAREST) };
		let mipmapped = device.create_texture(&descriptor).unwrap();
		let plain = device.create_texture(&TextureDescriptor { sampler: NEAREST, ..descriptor }).unwrap();
		device.begin_frame([SIZE, SIZE]).unwrap();
		device.generate_mipmap(mipmapped);
		device.begin_pass(&create_pass(None, LoadAction::Clear));
		stage.choose(None);
		device.set_texture(0, Some(mipmapped), None);
		device.set_texture(2, Some(plain), None);
		device.draw(&INDEXED_DRAW);
	});
	check_silent("버리며 연 판에 그린 것", &|stage, device| {
		device.begin_frame([SIZE, SIZE]).unwrap();
		device.begin_pass(&PassDescriptor { stencil_actions: (LoadAction::Clear, StoreAction::Store), ..create_pass(Some(stage.target), LoadAction::Discard) });
		stage.choose(Some(stage.target));
		device.draw(&INDEXED_DRAW);
		device.end_pass();
		device.begin_pass(&create_pass(Some(stage.target), LoadAction::Load));
	});
}

//==============================================================================
/// 시험에 쓰는 검사 장치는 어긋난 부름에서 바로 멈추고, 무엇을 어겼는지와 자원의 이름과 함수를 말한다. 주의에서는 멈추지 않는다.
//==============================================================================
#[test]
fn stopping_device_names_the_broken_contract() {
	take_check_log();
	let device = CheckDevice::new(Box::new(NullDevice::new(1)));
	let program = create_program(&device, VERTEX_SOURCE, FRAGMENT_SOURCE);
	device.begin_frame([SIZE, SIZE]).unwrap();
	device.begin_pass(&PassDescriptor { depth_actions: (LoadAction::Load, StoreAction::Store), ..create_pass(None, LoadAction::Clear) });
	assert_eq!(take_check_log().1.len(), 1);
	let state = PipelineDescriptor { program, vertex_layout: 1, state: STATE, target: TargetSignature::EMPTY };
	let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| device.set_pipeline(&state))).unwrap_err();
	let text = error.downcast_ref::<String>().unwrap();
	let hash_text = write_pair_file_name(&read_sha256(VERTEX_SOURCE.as_bytes()), &read_sha256(FRAGMENT_SOURCE.as_bytes()));
	assert!(text.starts_with(&format!("[그래픽 장치 검사] 어긋남: set_pipeline: 프로그램 'Program' ({}): 파이프라인의 판의 꼴이 연 판과 다르다. (화면: ", hash_text)), "{}", text);
}

//==============================================================================
/// 쓴 바이트의 구간은 겹치거나 닿으면 하나로 모인다.
//==============================================================================
#[test]
fn written_ranges_are_merged() {
	let mut range_set = ByteRangeSet::default();
	range_set.add(10, 20);
	range_set.add(30, 40);
	range_set.add(5, 5);
	assert!(range_set.covers(10, 20) && range_set.covers(32, 38) && range_set.covers(25, 25));
	assert!(!range_set.covers(10, 21) && !range_set.covers(20, 30) && !range_set.covers(5, 12));
	range_set.add(20, 30);
	assert!(range_set.covers(10, 40));
	range_set.add(50, 60);
	range_set.add(0, 100);
	assert!(range_set.covers(0, 100) && !range_set.covers(0, 101));
}
