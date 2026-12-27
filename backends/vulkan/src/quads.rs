//==============================================================================
//! 장치가 스스로 그리는 네모. (크기나 형식이 다른 판 사이의 옮기기, 밉맵, 깊이와 스텐실 풀기, 마스크가 있는 비우기)
//! - 셰이더는 shaders/quads.vert 와 quads.frag 를 미리 지은 SPIR-V 다. (shaders/build.sh)
//! - 자리는 판의 행으로 센다. 첫 행이 GL 의 아래라, 네모의 자리를 뒤집지 않고 그대로 쓴다.
//! - 스텐실은 비트마다 한 번씩 그려 옮긴다. 조각 셰이더가 스텐실의 값을 정하는 확장(VK_EXT_shader_stencil_export)이 없는 GPU 가 있기 때문이다. 대상의 네모를 0 으로 비운 뒤, 비트가 꺼진 화소를 버리며 그 비트만 쓰는 마스크로 그린다.
//! - 렌더 패스는 부르는 쪽이 연다. 그린 뒤에는 명령 버퍼에 걸린 파이프라인과 집합과 뷰포트가 바뀌어 있다.
//==============================================================================
use crate::builder::{BuildSlot, VulkanShaders, WorkerPool};
use crate::commands::CommandStream;
use crate::descriptors::{read_texture_set, DescriptorTables, LayoutKey, LayoutObject, TextureChoice};
use crate::gpu::Gpu;
use crate::monitor::add_count;
use crate::pipeline::{create_plain_blend, create_state, PipelineObject, StateParts};
use crate::renderpass::{count_color_attachments, RenderPassTable};
use crate::texture::{ImageView, Sampler};
use ash::vk;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::FRAGMENT_STAGE;
use vanilla::graphicsdevice::TargetSignature;
use vanilla_backendshared::{log_build, BuildPriority, QuickTable};

const QUAD_VERTEX_CODE: &[u8] = include_bytes!("../shaders/quadVertex.spv");
const COPY_FLOAT_CODE: &[u8] = include_bytes!("../shaders/copyFloat.spv");
const COPY_VOLUME_CODE: &[u8] = include_bytes!("../shaders/copyVolume.spv");
const COPY_INTEGER_CODE: &[u8] = include_bytes!("../shaders/copyInteger.spv");
const COPY_DEPTH_CODE: &[u8] = include_bytes!("../shaders/copyDepth.spv");
const RESOLVE_DEPTH_CODE: &[u8] = include_bytes!("../shaders/resolveDepth.spv");
const COPY_STENCIL_BIT_CODE: &[u8] = include_bytes!("../shaders/copyStencilBit.spv");
const RESOLVE_STENCIL_BIT_CODE: &[u8] = include_bytes!("../shaders/resolveStencilBit.spv");
const CLEAR_FLOAT_CODE: &[u8] = include_bytes!("../shaders/clearFloat.spv");
const CLEAR_INTEGER_CODE: &[u8] = include_bytes!("../shaders/clearInteger.spv");

/// 셰이더가 읽는 값. (quads.vert 의 QuadValues 와 같은 배치)
#[repr(C)]
#[derive(Clone, Copy)]
struct QuadValues {
	target_rect: [f32; 4],
	source_rect: [f32; 4],
	target_size: [f32; 2],
	depth: f32,
	choice: u32,
	clear_color: [f32; 4],
}

/// 푸시 상수의 바이트. (모든 GPU 가 받는 128 안이다)
const CONSTANT_BYTE_COUNT: usize = std::mem::size_of::<QuadValues>();

/// 그리는 갈래.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum QuadKind {
	/// 실수와 0 ~ 1 색.
	Float,
	/// 3D 텍스처의 두 깊이 사이. (밉맵)
	Volume,
	/// 정수 색.
	Integer,
	/// 깊이.
	Depth,
	/// 멀티샘플 깊이의 첫 표본.
	MultisampleDepth,
	/// 스텐실의 한 비트.
	StencilBit,
	/// 멀티샘플 스텐실의 첫 표본의 한 비트.
	MultisampleStencilBit,
	/// 색 채우기.
	ClearFloat,
	/// 정수 색 채우기.
	ClearInteger,
	/// 스텐실 채우기.
	ClearStencil,
}

/// 네모 하나.
#[derive(Clone, Copy)]
pub(crate) struct Quad {
	pub(crate) kind: QuadKind,
	/// 걸어 둔 판의 꼴. (색 판은 첫째만)
	pub(crate) target: TargetSignature,
	/// 판의 가로와 세로.
	pub(crate) size: [u32; 2],
	/// 대상의 네모. (왼쪽, 아래, 오른쪽, 위, 뒤집혀도 되고 판 밖은 잘린다)
	pub(crate) target_rect: [f32; 4],
	/// 원본의 네모. (텍셀)
	pub(crate) source_rect: [f32; 4],
	/// 3D 의 밉맵이 읽을 깊이의 자리. (0 ~ 1)
	pub(crate) depth: f32,
	/// 스텐실에서 옮길 비트.
	pub(crate) choice: u32,
	pub(crate) clear_color: [f32; 4],
	pub(crate) color_write: [bool; 4],
	pub(crate) stencil_reference: u8,
	pub(crate) stencil_write_mask: u8,
	/// 창의 버퍼에 그리는 것이면 그 형식. (버퍼의 앞 내용은 버린다)
	pub(crate) window_format: Option<vk::Format>,
}

impl Quad {
	//==============================================================================
	/// 판 전체를 덮는 네모. (나머지 칸은 구조체 갱신 문법으로 바꾼다)
	//==============================================================================
	pub(crate) fn new(kind: QuadKind, target: TargetSignature, size: [u32; 2]) -> Quad {
		let rect = [0.0, 0.0, size[0] as f32, size[1] as f32];
		Quad { kind, target, size, target_rect: rect, source_rect: rect, depth: 0.0, choice: 0, clear_color: [0.0; 4], color_write: [true; 4], stencil_reference: 0, stencil_write_mask: 0, window_format: None }
	}
}

/// 파이프라인의 열쇠.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct QuadKey {
	kind: QuadKind,
	target: TargetSignature,
	color_write: [bool; 4],
	stencil_write_mask: u8,
	window_format: Option<vk::Format>,
}

/// 네모를 그리는 것.
pub(crate) struct QuadRenderer {
	gpu: Arc<Gpu>,
	render_passes: Arc<RenderPassTable>,
	layout: Arc<LayoutObject>,
	pipeline_table: QuickTable<QuadKey, Arc<BuildSlot<Arc<PipelineObject>>>>,
}

impl QuadRenderer {
	//==============================================================================
	/// 생성. (파이프라인은 처음 쓸 때 짓는다)
	//==============================================================================
	pub(crate) fn new(gpu: Arc<Gpu>, shaders: &VulkanShaders) -> Result<QuadRenderer, String> {
		let layout = shaders.find_layout(LayoutKey::new_for_quads(CONSTANT_BYTE_COUNT as u32))?;
		Ok(QuadRenderer { gpu, render_passes: shaders.render_passes.clone(), layout, pipeline_table: QuickTable::default() })
	}

	//==============================================================================
	/// 미리 짓기. (일꾼에게 맡기고 돌아온다)
	//==============================================================================
	pub(crate) fn prepare(&mut self, quad: &Quad, workers: &WorkerPool) {
		workers.add(self.open_pipeline(quad), BuildPriority::Requested);
	}

	//==============================================================================
	/// 파이프라인의 자리. (처음 보는 꼴이면 더한다, 짓기는 자리를 기다리거나 일꾼에게 맡길 때 시작한다)
	//==============================================================================
	fn open_pipeline(&mut self, quad: &Quad) -> Arc<BuildSlot<Arc<PipelineObject>>> {
		let key = QuadKey { kind: quad.kind, target: quad.target, color_write: quad.color_write, stencil_write_mask: quad.stencil_write_mask, window_format: quad.window_format };
		self.pipeline_table.entry(key).or_insert_with(|| {
			let (gpu, render_passes, layout) = (self.gpu.clone(), self.render_passes.clone(), self.layout.clone());
			BuildSlot::new(move || QuadRenderer::build_pipeline(&gpu, &render_passes, layout.layout, &key))
		}).clone()
	}

	//==============================================================================
	/// 파이프라인 짓기. (어느 스레드에서나)
	//==============================================================================
	fn build_pipeline(gpu: &Arc<Gpu>, render_passes: &RenderPassTable, layout: vk::PipelineLayout, quad: &QuadKey) -> Result<Arc<PipelineObject>, String> {
		let (label, fragment_code) = match quad.kind {
			QuadKind::Float => ("copyFloat", COPY_FLOAT_CODE),
			QuadKind::Volume => ("copyVolume", COPY_VOLUME_CODE),
			QuadKind::Integer => ("copyInteger", COPY_INTEGER_CODE),
			QuadKind::Depth => ("copyDepth", COPY_DEPTH_CODE),
			QuadKind::MultisampleDepth => ("resolveDepth", RESOLVE_DEPTH_CODE),
			QuadKind::StencilBit => ("copyStencilBit", COPY_STENCIL_BIT_CODE),
			QuadKind::MultisampleStencilBit => ("resolveStencilBit", RESOLVE_STENCIL_BIT_CODE),
			QuadKind::ClearFloat => ("clearFloat", CLEAR_FLOAT_CODE),
			QuadKind::ClearInteger => ("clearInteger", CLEAR_INTEGER_CODE),
			QuadKind::ClearStencil => ("clearStencil", &[][..]),
		};
		let writes_depth = matches!(quad.kind, QuadKind::Depth | QuadKind::MultisampleDepth);
		let writes_stencil = matches!(quad.kind, QuadKind::StencilBit | QuadKind::MultisampleStencilBit | QuadKind::ClearStencil);
		let face = vk::StencilOpState { fail_op: vk::StencilOp::REPLACE, pass_op: vk::StencilOp::REPLACE, depth_fail_op: vk::StencilOp::REPLACE, compare_op: vk::CompareOp::ALWAYS, compare_mask: u32::from(u8::MAX), write_mask: u32::from(quad.stencil_write_mask), reference: 0 };
		create_state(gpu, render_passes, &StateParts {
			label,
			layout,
			vertex_code: QUAD_VERTEX_CODE,
			fragment_code,
			binding_list: &[],
			attribute_list: &[],
			topology: vk::PrimitiveTopology::TRIANGLE_STRIP,
			rasterizer: vk::PipelineRasterizationStateCreateInfo::default().polygon_mode(vk::PolygonMode::FILL).cull_mode(vk::CullModeFlags::NONE).line_width(1.0),
			depth_stencil: vk::PipelineDepthStencilStateCreateInfo::default().depth_test_enable(writes_depth).depth_write_enable(writes_depth).depth_compare_op(vk::CompareOp::ALWAYS).stencil_test_enable(writes_stencil).front(face).back(face),
			blend_list: &vec![create_plain_blend(quad.color_write); count_color_attachments(&quad.target)],
			is_alpha_to_coverage: false,
			target: &quad.target,
			window_format: quad.window_format,
		})
	}

	//==============================================================================
	/// 네모 그리기. (판의 렌더 패스가 열려 있을 때)
	///
	/// # 인자
	/// - `commands`: 명령의 흐름.
	/// - `tables`: 원본의 집합을 적을 곳.
	/// - `quad`: 네모.
	/// - `source`: 원본의 보기와 샘플러와 깊이인지. (비우기면 None)
	//==============================================================================
	pub(crate) fn draw(&mut self, commands: &mut CommandStream, tables: &mut DescriptorTables, quad: &Quad, source: Option<(&Rc<ImageView>, &Sampler, bool)>) -> Result<(), String> {
		let slot = self.open_pipeline(quad);
		let start_instant = Instant::now();
		let is_ready = slot.is_finished();
		let pipeline = slot.wait()?;
		if !is_ready {
			log_build::<VulkanShaders>("네모", &format!("{:?}", quad.kind), start_instant);
		}
		let set = match source {
			Some((view, sampler, is_depth)) => {
				let choice = TextureChoice { view: view.view, view_number: view.number, sampler: sampler.sampler, sampler_number: sampler.number, is_depth };
				Some(tables.find_texture_set(&self.layout, FRAGMENT_STAGE, &[choice], commands.get_serial())?)
			}
			None => {
				None
			}
		};
		let values = QuadValues { target_rect: quad.target_rect, source_rect: quad.source_rect, target_size: quad.size.map(|length| length as f32), depth: quad.depth, choice: quad.choice, clear_color: quad.clear_color };
		let buffer = commands.open_main();
		let device = &self.gpu.device;
		// SAFETY: 상수의 크기와 집합의 번호는 이 배치의 것이고, 렌더 패스는 부르는 쪽이 열었다.
		unsafe {
			device.cmd_bind_pipeline(buffer, vk::PipelineBindPoint::GRAPHICS, pipeline.pipeline);
			device.cmd_push_constants(buffer, self.layout.layout, vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT, 0, std::slice::from_raw_parts((&raw const values).cast(), CONSTANT_BYTE_COUNT));
			if let Some(set) = set {
				device.cmd_bind_descriptor_sets(buffer, vk::PipelineBindPoint::GRAPHICS, self.layout.layout, read_texture_set(FRAGMENT_STAGE) as u32, &[set], &[]);
			}
			device.cmd_set_viewport(buffer, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: quad.size[0] as f32, height: quad.size[1] as f32, min_depth: 0.0, max_depth: 1.0 }]);
			device.cmd_set_scissor(buffer, 0, &[vk::Rect2D { offset: vk::Offset2D::default(), extent: vk::Extent2D { width: quad.size[0], height: quad.size[1] } }]);
			device.cmd_set_stencil_reference(buffer, vk::StencilFaceFlags::FRONT_AND_BACK, u32::from(quad.stencil_reference));
			device.cmd_set_blend_constants(buffer, &[0.0; 4]);
			device.cmd_draw(buffer, 4, 1, 0, 0);
		}
		add_count(&commands.monitor.command_count, 7);
		add_count(&commands.monitor.draw_count, 1);
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use vanilla::graphicsdevice::shaderpack::{read_sha256, write_hash_text};

	//==============================================================================
	/// 품은 SPIR-V 가 지금의 GLSL 로 지은 것이다. (글을 고치고 build.sh 를 돌리지 않으면 걸린다)
	//==============================================================================
	#[test]
	fn baked_shaders_match_the_source() {
		let source_bytes = [&include_bytes!("../shaders/quads.vert")[..], &include_bytes!("../shaders/quads.frag")[..]].concat();
		assert_eq!(write_hash_text(&read_sha256(&source_bytes)), include_str!("../shaders/quads.sha256"));
	}
}
