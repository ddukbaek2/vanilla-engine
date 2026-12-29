//==============================================================================
//! 장치의 말로 그리는 짧은 길. (시험의 장면이 쓴다)
//! - 정점은 자리 셋과 색 넷이다. 텍스처 좌표는 자리에서 짓는다. (-1 ~ 1 이 0 ~ 1)
//==============================================================================
use crate::{create_program, create_state, select_pipeline, to_bytes};
use std::cell::RefCell;
use std::collections::HashMap;
use vanilla::graphicsdevice::*;

/// 정점 셰이더. (transform 은 배율 둘과 옮김 둘)
pub const VERTEX_SOURCE: &str = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec4 vertexColor;
uniform vec4 transform;
out vec4 color;
out vec3 coordinate;
void main() {
	color = vertexColor;
	coordinate = vertexPosition * 0.5 + 0.5;
	gl_Position = vec4(vertexPosition.xy * transform.xy + transform.zw, vertexPosition.z, 1.0);
}
";

/// 정점의 색 그대로.
pub const COLOR_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
out vec4 outputColor;
void main() {
	outputColor = color;
}
";

/// 유닛 0 의 2D 텍스처.
pub const PLANE_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 color;
in vec3 coordinate;
uniform sampler2D image;
uniform vec4 coordinateTransform;
out vec4 outputColor;
void main() {
	outputColor = texture(image, coordinate.xy * coordinateTransform.xy + coordinateTransform.zw) * color;
}
";

//==============================================================================
/// 판을 덮는 두 삼각형.
//==============================================================================
pub fn create_quad(depth: f32, color: [f32; 4]) -> Vec<f32> {
	[[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].iter().flat_map(|[x, y]: &[f32; 2]| [*x, *y, depth, color[0], color[1], color[2], color[3]]).collect()
}

/// 그리기 하나.
pub struct Paint<'a> {
	pub target: RenderTargetHandle,
	pub load_action: LoadAction,
	pub clear_color: [f32; 4],
	pub vertex_source: &'a str,
	pub fragment_source: &'a str,
	pub state: RenderState,
	pub vertex_list: Vec<f32>,
	/// 샘플러의 이름과 텍스처와 따로 거는 샘플러. (유닛은 차례대로)
	pub texture_list: Vec<(&'a str, Option<TextureHandle>, Option<SamplerHandle>)>,
	/// 유니폼의 이름과 값. (vec4)
	pub uniform_list: Vec<(&'a str, [f32; 4])>,
	pub viewport: [i32; 4],
	pub scissor: Option<[i32; 4]>,
	pub stencil_reference: u8,
	pub blend_color: [f32; 4],
}

/// 장치 하나로 그리는 것.
pub struct Painter<'a> {
	pub device: &'a dyn GraphicsDevice,
	program_table: RefCell<HashMap<(String, String), ProgramHandle>>,
}

impl<'a> Painter<'a> {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub fn new(device: &'a dyn GraphicsDevice) -> Painter<'a> {
		Painter { device, program_table: RefCell::new(HashMap::new()) }
	}

	//==============================================================================
	/// 판 짓기. (색 판의 형식마다 텍스처 하나, 깊이는 표면)
	//==============================================================================
	pub fn create_target(&self, size: [u32; 2], format_list: &[TextureFormat], depth_format: Option<TextureFormat>) -> (RenderTargetHandle, Vec<TextureHandle>) {
		let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
		let texture_list: Vec<TextureHandle> = format_list.iter().map(|format| self.device.create_texture(&TextureDescriptor { usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: true, is_mipmap_generated: false }, ..TextureDescriptor::new_target_plane("시험의 판", *format, size, sampler) }).expect("텍스처")).collect();
		let depth_stencil = depth_format.map(|format| RenderTargetAttachment::Surface(self.device.create_surface(&SurfaceDescriptor { label: "시험의 깊이", format, size, sample_count: 1 }).expect("표면")));
		let colors: Vec<Option<RenderTargetAttachment>> = texture_list.iter().map(|texture| Some(RenderTargetAttachment::new_plane(*texture))).collect();
		let target = self.device.create_render_target(&RenderTargetDescriptor { label: "시험의 판", colors: &colors, depth_stencil, resolve_source: None }).expect("판");
		self.device.check_render_target(target).expect("그릴 수 있는 판");
		(target, texture_list)
	}

	//==============================================================================
	/// 프로그램. (같은 글이면 다시 쓴다)
	//==============================================================================
	pub fn open_program(&self, vertex_source: &str, fragment_source: &str) -> ProgramHandle {
		let key = (String::from(vertex_source), String::from(fragment_source));
		if let Some(program) = self.program_table.borrow().get(&key) {
			return *program;
		}
		let program = create_program(self.device, &ProgramDescriptor { label: "시험", vertex_source, fragment_source, attribute_locations: &[], uniform_blocks: &[], is_deferred: false }).expect("프로그램");
		self.program_table.borrow_mut().insert(key, program);
		program
	}

	//==============================================================================
	/// 판 전체에 그리는 그리기. (칸은 구조체 갱신 문법으로 바꾼다)
	//==============================================================================
	pub fn describe(&self, target: RenderTargetHandle, size: [u32; 2]) -> Paint<'static> {
		Paint {
			target,
			load_action: LoadAction::Clear,
			clear_color: [0.0; 4],
			vertex_source: VERTEX_SOURCE,
			fragment_source: COLOR_SOURCE,
			state: create_state(),
			vertex_list: create_quad(0.0, [1.0; 4]),
			texture_list: Vec::new(),
			uniform_list: Vec::new(),
			viewport: [0, 0, size[0] as i32, size[1] as i32],
			scissor: None,
			stencil_reference: 0,
			blend_color: [0.0; 4],
		}
	}

	//==============================================================================
	/// 정점 버퍼와 묶음. (자리 셋과 색 넷)
	//==============================================================================
	pub fn create_vertex_input(&self, vertex_list: &[f32]) -> VertexInputHandle {
		let bytes = to_bytes(vertex_list);
		let buffer = self.device.create_buffer(&BufferDescriptor::new_filled("시험의 정점", BufferKind::Vertex, BufferUpdate::Rarely, &bytes)).expect("버퍼");
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
		self.device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
	}

	//==============================================================================
	/// 패스 열기. (모든 색 판을 같은 색으로, 깊이는 1, 스텐실은 0)
	//==============================================================================
	pub fn begin_pass(&self, target: Option<RenderTargetHandle>, load_action: LoadAction, clear_color: [f32; 4]) {
		// 붙은 것이 있는 자리만 청한다. (없는 자리는 아무 일도 청하지 않는 것이 약속이다)
		let signature = self.device.read_target_signature(target);
		let read_actions = |is_attached: bool| (if is_attached { load_action } else { LoadAction::Load }, StoreAction::Store);
		self.device.begin_pass(&PassDescriptor {
			label: "시험의 패스",
			target,
			color_actions: signature.colors.map(|format| read_actions(format.is_some())),
			clear_colors: [clear_color; MAXIMUM_COLOR_ATTACHMENT_COUNT],
			depth_actions: read_actions(signature.depth_stencil.is_some()),
			stencil_actions: read_actions(signature.depth_stencil.is_some_and(TextureFormat::has_stencil)),
			clear_depth: 1.0,
			clear_stencil: 0,
		});
	}

	//==============================================================================
	/// 연 패스에서 하나 그리기.
	//==============================================================================
	pub fn paint_in_pass(&self, paint: &Paint) {
		let device = self.device;
		let program = self.open_program(paint.vertex_source, paint.fragment_source);
		let vertex_input = self.create_vertex_input(&paint.vertex_list);
		select_pipeline(device, program, vertex_input, paint.state, Some(paint.target));
		device.set_vertex_input(Some(vertex_input));
		device.set_viewport(paint.viewport);
		device.set_scissor(paint.scissor);
		device.set_stencil_reference(paint.stencil_reference);
		device.set_blend_color(paint.blend_color);
		for (name, value) in std::iter::once(&("transform", [1.0, 1.0, 0.0, 0.0])).chain(std::iter::once(&("coordinateTransform", [1.0, 1.0, 0.0, 0.0]))).chain(&paint.uniform_list) {
			if let Some(location) = device.find_uniform(program, name) {
				device.write_uniform(program, &location, UniformValue::Float(4, value));
			}
		}
		for (unit, (name, texture, sampler)) in paint.texture_list.iter().enumerate() {
			device.set_texture(unit as u32, *texture, *sampler);
			if let Some(location) = device.find_uniform(program, name) {
				device.write_uniform(program, &location, UniformValue::Int(1, &[unit as i32]));
			}
		}
		device.draw(&DrawCall { is_indexed: false, first: 0, count: paint.vertex_list.len() as u32 / 7, instance_count: 1 });
	}

	//==============================================================================
	/// 패스 하나로 그리기.
	//==============================================================================
	pub fn paint(&self, paint: &Paint) {
		self.begin_pass(Some(paint.target), paint.load_action, paint.clear_color);
		self.paint_in_pass(paint);
		self.device.end_pass();
	}
}
