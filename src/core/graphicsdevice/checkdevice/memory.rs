//==============================================================================
//! 검사 장치의 기억. (살아 있는 자원의 꼴과 쓰임과 내용이 정해졌는지, 연 패스에서 고른 것)
//! - 자원을 쥐는 자리(판에 붙은 텍스처, 정점 묶음의 버퍼, 패스에서 고른 것)는 손잡이와 함께 일련번호를 적는다. 장치가 지운 번호를 새 자원에 다시 줄 수 있어 손잡이만으로는 지운 것인지 모른다.
//! - 내용은 장마다(밉 단계와 면이나 층) 쓴 적이 있는지만 본다. 한 장의 일부만 쓴 것은 쓴 것으로 친다. 버퍼는 쓴 바이트의 구간을 든다.
//==============================================================================
use crate::core::graphicsdevice::shaderpack::{ShaderComponent, ShaderReflection, ShaderUniformLocation, ShaderValueType};
use crate::core::graphicsdevice::types::*;
use std::collections::{HashMap, HashSet};

//==============================================================================
/// 장마다 쓴 적이 있는지.
//==============================================================================
pub(super) struct WrittenImages {
	written_list: Vec<bool>,
	unwritten_count: usize,
}

impl WrittenImages {
	//==============================================================================
	/// 짓기. (아무 장도 쓰지 않았다)
	//==============================================================================
	pub(super) fn new(image_count: usize) -> WrittenImages {
		WrittenImages { written_list: vec![false; image_count], unwritten_count: image_count }
	}

	//==============================================================================
	/// 한 장을 쓴 것이나 버린 것으로 두기.
	//==============================================================================
	pub(super) fn set(&mut self, image_index: usize, is_written: bool) {
		let Some(slot) = self.written_list.get_mut(image_index) else {
			return;
		};
		if *slot != is_written {
			*slot = is_written;
			if is_written {
				self.unwritten_count -= 1;
			}
			else {
				self.unwritten_count += 1;
			}
		}
	}

	//==============================================================================
	/// 그 장을 쓴 적이 있는지.
	//==============================================================================
	pub(super) fn is_written(&self, image_index: usize) -> bool {
		self.unwritten_count == 0 || self.written_list.get(image_index).copied().unwrap_or(true)
	}

	//==============================================================================
	/// 모든 장을 쓴 적이 있는지.
	//==============================================================================
	pub(super) fn is_all_written(&self) -> bool {
		self.unwritten_count == 0
	}
}

//==============================================================================
/// 이미지의 내용. (색이나 깊이, 그리고 스텐실)
//==============================================================================
pub(super) struct ImageContent {
	pub(super) main: WrittenImages,
	pub(super) stencil: WrittenImages,
}

impl ImageContent {
	//==============================================================================
	/// 짓기.
	//==============================================================================
	pub(super) fn new(format: TextureFormat, image_count: usize) -> ImageContent {
		ImageContent { main: WrittenImages::new(image_count), stencil: WrittenImages::new(if format.has_stencil() { image_count } else { 0 }) }
	}

	//==============================================================================
	/// 색이나 깊이와 스텐실을 모두 쓴 것으로 두기.
	//==============================================================================
	pub(super) fn write_all_aspects(&mut self, image_index: usize) {
		self.main.set(image_index, true);
		self.stencil.set(image_index, true);
	}
}

//==============================================================================
/// 쓴 바이트의 구간들. (겹치거나 닿은 것은 하나로 모으고 차례대로 둔다)
//==============================================================================
#[derive(Default)]
pub(super) struct ByteRangeSet(Vec<(usize, usize)>);

impl ByteRangeSet {
	//==============================================================================
	/// 구간 더하기.
	//==============================================================================
	pub(super) fn add(&mut self, mut start: usize, mut end: usize) {
		if start >= end {
			return;
		}
		let first = self.0.partition_point(|range| range.1 < start);
		let last = self.0.partition_point(|range| range.0 <= end);
		if first < last {
			start = start.min(self.0[first].0);
			end = end.max(self.0[last - 1].1);
		}
		self.0.splice(first..last, [(start, end)]);
	}

	//==============================================================================
	/// 구간을 다 덮는지.
	//==============================================================================
	pub(super) fn covers(&self, start: usize, end: usize) -> bool {
		start >= end || self.0.get(self.0.partition_point(|range| range.1 < end)).is_some_and(|range| range.0 <= start)
	}
}

//==============================================================================
/// 텍스처 하나.
//==============================================================================
pub(super) struct TextureMemory {
	pub(super) serial: u64,
	pub(super) label: String,
	pub(super) shape: TextureShape,
	pub(super) format: TextureFormat,
	pub(super) size: [u32; 2],
	pub(super) level_count: u32,
	pub(super) usage: TextureUsage,
	pub(super) sampler: SamplerDescriptor,
	/// 붙은 샘플러를 바꾼 수. (유닛에 고른 뒤 바뀌었는지 본다)
	pub(super) sampler_revision: u64,
	pub(super) content: ImageContent,
}

impl TextureMemory {
	//==============================================================================
	/// 그 단계의 가로와 세로.
	//==============================================================================
	pub(super) fn read_level_size(&self, level: u32) -> [u32; 2] {
		self.size.map(|size| size.checked_shr(level).unwrap_or(0).max(1))
	}

	//==============================================================================
	/// 그 단계의 면이나 층의 수.
	//==============================================================================
	pub(super) fn read_layer_count(&self, level: u32) -> u32 {
		read_layer_count(self.shape, level)
	}

	//==============================================================================
	/// 장의 번호. (단계의 차례로, 단계 안에서는 면이나 층의 차례)
	//==============================================================================
	pub(super) fn read_image_index(&self, level: u32, layer: u32) -> usize {
		((0..level).map(|previous_level| self.read_layer_count(previous_level)).sum::<u32>() + layer) as usize
	}
}

//==============================================================================
/// 그 꼴의 한 단계에 있는 면이나 층의 수.
//==============================================================================
pub(super) fn read_layer_count(shape: TextureShape, level: u32) -> u32 {
	match shape {
		TextureShape::Flat => 1,
		TextureShape::Cube => 6,
		TextureShape::Array(layer_count) => layer_count,
		TextureShape::Volume(depth) => depth.checked_shr(level).unwrap_or(0).max(1),
	}
}

//==============================================================================
/// 표면 하나.
//==============================================================================
pub(super) struct SurfaceMemory {
	pub(super) serial: u64,
	pub(super) label: String,
	pub(super) format: TextureFormat,
	pub(super) size: [u32; 2],
	pub(super) sample_count: u32,
	pub(super) content: ImageContent,
}

//==============================================================================
/// 버퍼 하나.
//==============================================================================
pub(super) struct BufferMemory {
	pub(super) serial: u64,
	pub(super) label: String,
	pub(super) kind: BufferKind,
	pub(super) update: BufferUpdate,
	pub(super) byte_count: usize,
	pub(super) written: ByteRangeSet,
	/// 색인 버퍼로 지은 것의 내용. (가장 큰 색인을 셈할 때, 다른 종류는 비어 있다)
	pub(super) index_bytes: Vec<u8>,
	/// 구간(첫 색인, 수, 바이트 폭)마다의 가장 큰 색인. (내용이 바뀌면 비운다)
	pub(super) maximum_index_table: HashMap<(u32, u32, usize), u32>,
	/// 돌려 쓰는 버퍼(BufferUpdate::Cycled)의 읽은 구간과 읽은 프레임.
	pub(super) read_range_list: Vec<(usize, usize, u64)>,
}

//==============================================================================
/// 정점 묶음이 쥔 버퍼 하나.
//==============================================================================
#[derive(Clone, Copy)]
pub(super) struct HeldBuffer {
	pub(super) buffer: BufferHandle,
	pub(super) serial: u64,
	pub(super) byte_offset: usize,
}

//==============================================================================
/// 정점 묶음 하나.
//==============================================================================
#[derive(Clone, Default)]
pub(super) struct VertexInputMemory {
	pub(super) attribute_list: Vec<VertexAttribute>,
	pub(super) layout_list: Vec<VertexBufferLayout>,
	pub(super) buffer_list: Vec<HeldBuffer>,
	pub(super) index: Option<(HeldBuffer, IndexFormat)>,
	/// 고친 수. (고른 뒤 바뀌었는지 본다)
	pub(super) revision: u64,
}

//==============================================================================
/// 프로그램이 정말 읽는 샘플러 하나.
//==============================================================================
pub(super) struct SamplerUse {
	pub(super) name: String,
	pub(super) shape: TextureShape,
	pub(super) component: ShaderComponent,
	pub(super) is_compare: bool,
	pub(super) count: u32,
	/// 되비추기 자료의 샘플러 번호. (쓴 유닛 번호를 찾을 때)
	pub(super) index: u32,
}

//==============================================================================
/// 장치에 물어 거른 프로그램의 쓰임. (글에 있어도 장치가 줄인 것은 뺀다)
//==============================================================================
pub(super) struct ProgramUse {
	pub(super) sampler_list: Vec<SamplerUse>,
	/// 속성의 이름, 자리, 타입.
	pub(super) attribute_list: Vec<(String, u32, ShaderValueType)>,
}

//==============================================================================
/// 프로그램 하나.
//==============================================================================
pub(super) struct ProgramMemory {
	pub(super) label: String,
	/// 두 글의 해시 앞자리. (구운 꾸러미의 파일 이름과 같다)
	pub(super) hash_text: String,
	/// 맡기고 아직 끝내지 않았는지.
	pub(super) is_pending: bool,
	/// 글에서 읽은 자료. (읽지 못하는 글이면 None 이고 셰이더에 기대는 검사를 넘어간다)
	pub(super) reflection: Option<ShaderReflection>,
	/// 유니폼 블록의 이름마다 묶는 번호. (잇지 않은 블록은 GL 처럼 0 이다)
	pub(super) block_binding_table: HashMap<String, u32>,
	/// 장치가 준 자리의 번호마다의 유니폼.
	pub(super) location_table: HashMap<u32, ShaderUniformLocation>,
	/// 샘플러 원소마다 쓴 텍스처 유닛. (쓰지 않은 것은 0 이다)
	pub(super) unit_table: HashMap<(u32, u32), u32>,
	/// 처음 그릴 때 장치에 물어 채운다.
	pub(super) program_use: Option<ProgramUse>,
}

//==============================================================================
/// 판에 붙은 이미지 하나.
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ImageKey {
	ScreenColor,
	ScreenDepth,
	/// 붙인 것과 그 자원의 일련번호.
	Attachment(RenderTargetAttachment, u64),
}

//==============================================================================
/// 이미지 하나의 꼴.
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ImageForm {
	pub(super) format: TextureFormat,
	pub(super) size: [u32; 2],
	pub(super) sample_count: u32,
	/// 화면인지. (멀티샘플이어도 백엔드가 먼저 풀어 읽고 옮긴다)
	pub(super) is_screen: bool,
}

//==============================================================================
/// 렌더 판 하나.
//==============================================================================
#[derive(Clone)]
pub(super) struct TargetMemory {
	pub(super) label: String,
	pub(super) color_list: Vec<Option<ImageKey>>,
	pub(super) depth_stencil: Option<ImageKey>,
}

//==============================================================================
/// 유닛 하나에 고른 것. (텍스처와 그 일련번호와 샘플러를 바꾼 수, 따로 고른 샘플러)
//==============================================================================
#[derive(Clone, Copy)]
pub(super) struct UnitChoice {
	pub(super) texture: Option<(TextureHandle, u64, u64)>,
	pub(super) sampler: Option<SamplerHandle>,
}

//==============================================================================
/// 유니폼 블록 하나에 고른 것. (버퍼와 그 일련번호, 구간)
//==============================================================================
#[derive(Clone, Copy)]
pub(super) struct BlockChoice {
	pub(super) buffer: BufferHandle,
	pub(super) serial: u64,
	pub(super) byte_range: Option<(usize, usize)>,
}

//==============================================================================
/// 연 패스.
//==============================================================================
pub(super) struct PassMemory {
	pub(super) target: Option<RenderTargetHandle>,
	pub(super) view: TargetMemory,
	pub(super) signature: TargetSignature,
	pub(super) color_store_list: [StoreAction; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	pub(super) depth_store: StoreAction,
	pub(super) stencil_store: StoreAction,
	pub(super) pipeline: Option<PipelineDescriptor>,
	/// 고른 정점 묶음과 그때까지 고친 수.
	pub(super) vertex_input: Option<(VertexInputHandle, u64)>,
	pub(super) unit_table: HashMap<u32, UnitChoice>,
	pub(super) block_table: HashMap<u32, BlockChoice>,
	pub(super) constant_attribute_set: HashSet<u32>,
	pub(super) has_viewport: bool,
	/// 이 패스의 그리기가 읽은 텍스처.
	pub(super) read_texture_set: HashSet<TextureHandle>,
	/// 이 패스에서 깊이나 스텐실을 썼는지. (비우며 연 것 포함)
	pub(super) is_depth_written: bool,
	/// 그리는 깊이 텍스처를 이 패스의 그리기가 읽었는지.
	pub(super) is_depth_read: bool,
}

//==============================================================================
/// 검사 장치의 기억 모두.
//==============================================================================
#[derive(Default)]
pub(super) struct CheckMemory {
	/// 지금까지 준 일련번호의 수.
	serial_count: u64,
	pub(super) texture_table: HashMap<TextureHandle, TextureMemory>,
	pub(super) sampler_table: HashMap<SamplerHandle, SamplerDescriptor>,
	pub(super) buffer_table: HashMap<BufferHandle, BufferMemory>,
	pub(super) vertex_input_table: HashMap<VertexInputHandle, VertexInputMemory>,
	pub(super) surface_table: HashMap<SurfaceHandle, SurfaceMemory>,
	pub(super) target_table: HashMap<RenderTargetHandle, TargetMemory>,
	pub(super) program_table: HashMap<ProgramHandle, ProgramMemory>,
	/// 재기와 닫았는지.
	pub(super) timer_table: HashMap<TimerHandle, bool>,
	pub(super) open_timer: Option<TimerHandle>,
	pub(super) format_support_table: HashMap<TextureFormat, FormatSupport>,
	/// 꼴의 번호마다의 꼴. (장치의 답이 맞는지 볼 때)
	pub(super) layout_table: HashMap<u32, (Vec<VertexAttribute>, Vec<VertexBufferLayout>)>,
	pub(super) is_frame_open: bool,
	/// 지금까지 연 프레임의 수.
	pub(super) frame_number: u64,
	pub(super) screen_size: [u32; 2],
	pub(super) screen_signature: Option<TargetSignature>,
	/// 화면의 색과 깊이의 내용. (프레임을 열면 정해지지 않은 것이 된다)
	pub(super) screen_content: Option<[ImageContent; 2]>,
	pub(super) pass: Option<PassMemory>,
	/// 앞선 패스까지 텍스처를 고른 적이 있는 유닛.
	pub(super) used_unit_set: HashSet<u32>,
	/// 앞선 패스까지 고른 적이 있는 고정 정점 속성의 자리.
	pub(super) used_attribute_set: HashSet<u32>,
}

impl CheckMemory {
	//==============================================================================
	/// 새 일련번호.
	//==============================================================================
	pub(super) fn create_serial(&mut self) -> u64 {
		self.serial_count += 1;
		self.serial_count
	}

	//==============================================================================
	/// 텍스처의 이름. (글에 쓴다)
	//==============================================================================
	pub(super) fn describe_texture(&self, texture: TextureHandle) -> String {
		self.texture_table.get(&texture).map_or_else(|| format!("텍스처 {:?}", texture), |record| format!("텍스처 '{}'", record.label))
	}

	//==============================================================================
	/// 버퍼의 이름.
	//==============================================================================
	pub(super) fn describe_buffer(&self, buffer: BufferHandle) -> String {
		self.buffer_table.get(&buffer).map_or_else(|| format!("버퍼 {:?}", buffer), |record| format!("버퍼 '{}'", record.label))
	}

	//==============================================================================
	/// 정점 묶음의 이름. (이름이 없는 자원이라 쥔 버퍼로 말한다)
	//==============================================================================
	pub(super) fn describe_vertex_input(&self, vertex_input: VertexInputHandle) -> String {
		let Some(record) = self.vertex_input_table.get(&vertex_input) else {
			return format!("정점 묶음 {:?}", vertex_input);
		};
		let label_list: Vec<&str> = record.buffer_list.iter().filter_map(|held| self.buffer_table.get(&held.buffer)).map(|buffer| buffer.label.as_str()).collect();
		format!("정점 묶음 ({})", if label_list.is_empty() { String::from("버퍼 없음") } else { label_list.join(", ") })
	}

	//==============================================================================
	/// 표면의 이름.
	//==============================================================================
	pub(super) fn describe_surface(&self, surface: SurfaceHandle) -> String {
		self.surface_table.get(&surface).map_or_else(|| format!("표면 {:?}", surface), |record| format!("표면 '{}'", record.label))
	}

	//==============================================================================
	/// 판의 이름.
	//==============================================================================
	pub(super) fn describe_target(&self, target: Option<RenderTargetHandle>) -> String {
		match target {
			None => String::from("화면"),
			Some(target) => self.target_table.get(&target).map_or_else(|| format!("판 {:?}", target), |record| format!("판 '{}'", record.label)),
		}
	}

	//==============================================================================
	/// 프로그램의 이름과 글의 해시.
	//==============================================================================
	pub(super) fn describe_program(&self, program: ProgramHandle) -> String {
		self.program_table.get(&program).map_or_else(|| format!("프로그램 {:?}", program), |record| format!("프로그램 '{}' ({})", record.label, record.hash_text))
	}

	//==============================================================================
	/// 이미지의 이름.
	//==============================================================================
	pub(super) fn describe_image(&self, image: ImageKey) -> String {
		match image {
			ImageKey::ScreenColor => String::from("화면의 색"),
			ImageKey::ScreenDepth => String::from("화면의 깊이"),
			ImageKey::Attachment(RenderTargetAttachment::Texture(view), _) => format!("{} 의 {} 단계 {} 층", self.describe_texture(view.texture), view.level, view.layer),
			ImageKey::Attachment(RenderTargetAttachment::Surface(surface), _) => self.describe_surface(surface),
		}
	}

	//==============================================================================
	/// 내용을 말할 때의 이미지의 이름. (단계와 층마다 글이 갈리지 않게 텍스처의 이름만)
	//==============================================================================
	pub(super) fn describe_content(&self, image: ImageKey) -> String {
		match image {
			ImageKey::Attachment(RenderTargetAttachment::Texture(view), _) => self.describe_texture(view.texture),
			_ => self.describe_image(image),
		}
	}

	//==============================================================================
	/// 붙일 것의 열쇠. (죽은 자원이면 None)
	//==============================================================================
	pub(super) fn find_attachment_key(&self, attachment: &RenderTargetAttachment) -> Option<ImageKey> {
		let serial = match attachment {
			RenderTargetAttachment::Texture(view) => self.texture_table.get(&view.texture)?.serial,
			RenderTargetAttachment::Surface(surface) => self.surface_table.get(surface)?.serial,
		};
		Some(ImageKey::Attachment(*attachment, serial))
	}

	//==============================================================================
	/// 이미지의 꼴. (붙은 자원이 죽었으면 None)
	//==============================================================================
	pub(super) fn find_image_form(&self, image: ImageKey) -> Option<ImageForm> {
		match image {
			ImageKey::ScreenColor => {
				let signature = self.screen_signature.as_ref()?;
				Some(ImageForm { format: signature.colors[0]?, size: self.screen_size, sample_count: u32::from(signature.sample_count), is_screen: true })
			}
			ImageKey::ScreenDepth => {
				let signature = self.screen_signature.as_ref()?;
				Some(ImageForm { format: signature.depth_stencil?, size: self.screen_size, sample_count: u32::from(signature.sample_count), is_screen: true })
			}
			ImageKey::Attachment(RenderTargetAttachment::Texture(view), serial) => {
				let record = self.texture_table.get(&view.texture).filter(|record| record.serial == serial)?;
				Some(ImageForm { format: record.format, size: record.read_level_size(view.level), sample_count: 1, is_screen: false })
			}
			ImageKey::Attachment(RenderTargetAttachment::Surface(surface), serial) => {
				let record = self.surface_table.get(&surface).filter(|record| record.serial == serial)?;
				Some(ImageForm { format: record.format, size: record.size, sample_count: record.sample_count.max(1), is_screen: false })
			}
		}
	}

	//==============================================================================
	/// 이미지의 내용과 그 안의 장 번호. (붙은 자원이 죽었으면 None)
	//==============================================================================
	pub(super) fn find_image_content(&mut self, image: ImageKey) -> Option<(&mut ImageContent, usize)> {
		match image {
			ImageKey::ScreenColor => self.screen_content.as_mut().map(|content| (&mut content[0], 0)),
			ImageKey::ScreenDepth => self.screen_content.as_mut().map(|content| (&mut content[1], 0)),
			ImageKey::Attachment(RenderTargetAttachment::Texture(view), serial) => {
				let record = self.texture_table.get_mut(&view.texture).filter(|record| record.serial == serial)?;
				let image_index = record.read_image_index(view.level, view.layer);
				Some((&mut record.content, image_index))
			}
			ImageKey::Attachment(RenderTargetAttachment::Surface(surface), serial) => self.surface_table.get_mut(&surface).filter(|record| record.serial == serial).map(|record| (&mut record.content, 0)),
		}
	}

	//==============================================================================
	/// 색이나 깊이를 쓴 적이 있는지. (모르면 참)
	//==============================================================================
	pub(super) fn is_image_written(&mut self, image: ImageKey) -> bool {
		self.find_image_content(image).is_none_or(|(content, image_index)| content.main.is_written(image_index))
	}

	//==============================================================================
	/// 판에 붙은 것. (화면이면 색 하나와 깊이, 모르는 판이면 None)
	//==============================================================================
	pub(super) fn find_target_view(&self, target: Option<RenderTargetHandle>) -> Option<TargetMemory> {
		match target {
			Some(target) => self.target_table.get(&target).cloned(),
			None => {
				let signature = self.screen_signature.unwrap_or(TargetSignature::EMPTY);
				Some(TargetMemory { label: String::from("Screen"), color_list: vec![signature.colors[0].map(|_| ImageKey::ScreenColor)], depth_stencil: signature.depth_stencil.map(|_| ImageKey::ScreenDepth) })
			}
		}
	}

	//==============================================================================
	/// 연 패스의 판에 맞는 이미지가 붙어 있는지.
	//==============================================================================
	pub(super) fn is_attached_to_open_pass(&self, is_matched: impl Fn(&RenderTargetAttachment) -> bool) -> bool {
		let is_matched_image = |image: &ImageKey| matches!(image, ImageKey::Attachment(attachment, _) if is_matched(attachment));
		self.pass.as_ref().is_some_and(|pass| pass.view.color_list.iter().chain([&pass.view.depth_stencil]).flatten().any(is_matched_image))
	}
}
