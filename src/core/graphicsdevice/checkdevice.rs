//==============================================================================
//! 검사 장치. (아무 그래픽 장치나 감싸, 넘기기 앞에 트레이트의 약속을 본다, 네이티브만)
//! - OpenGL 은 약속을 어겨도 봐주는 것이 많다. 그림이 같은 것만으로는 앞단이 약속을 지키는지 모르므로, Metal 과 DirectX 12 가 요구하는 만큼 여기서 엄하게 본다. 기준은 mod.rs 와 types.rs 의 설명이다.
//! - 환경 변수 VANILLA_GRAPHICS_DEVICE_CHECK=1 로 켠다. 끼운 장치에만 걸린다. (install_graphics_device 와 PlatformGraphicSource::Device 로 끼운 것, VANILLA_GRAPHICS_DEVICE 의 opengl-explicit 과 null) 켜지 않으면 감싸지 않으므로 드는 값이 없다.
//! - 새 백엔드는 두 가지로 쓴다. 제 시험에서는 CheckDevice::new 로 감싸 엔진 없이 부르는 차례를 짜고, 게임을 돌릴 때는 환경 변수로 켠다.
//! - 본 것은 둘로 가른다.
//!   - 어긋남: 약속을 어긴 부름. 시험(CheckDevice::new)에서는 그 자리에서 멈추고, 예제를 돌릴 때(CheckDevice::new_reporting)는 같은 글을 한 번만 표준 오류에 적고 센다. 어긋난 부름도 장치에 그대로 넘긴다.
//!   - 주의: 약속을 어긴 것은 아니지만 백엔드가 알아야 하거나 백엔드마다 결과가 갈릴 수 있는 것. 정해지지 않은 내용을 읽거나 이어 그리는 것, 조각 셰이더의 출력이 없는 색 판, 빈 유닛을 읽는 것, 지은 종류와 다른 쓰임으로 거는 버퍼, 아직 도는 프레임이 읽는 돌려 쓰는 버퍼, 블록에 맞지 않는 압축 텍스처의 크기, 못 하는 기기가 있는 읽기의 형식이다. 멈추지 않고 적고 센다.
//! - 셰이더에 기대는 검사(샘플러, 속성, 유니폼 블록, 유니폼의 타입, 조각 출력)는 글의 선언(shadertext.rs)과 장치의 답을 함께 본다. 장치가 줄인 유니폼은 읽지 않는 것으로 친다.
//! - 장치의 답도 본다. (판의 꼴, 정점 꼴의 번호, 새 손잡이) 새 백엔드를 지을 때 먼저 걸리는 것들이다.
//!
//! 되먹임의 약속
//! - 패스가 그리는 색 판의 장은 그 패스의 그리기가 읽지 못한다. 쓰지 않는 색 판도 같다. (DirectX 12 는 자원의 상태가 하나다) 같은 텍스처의 다른 밉 단계는 읽을 단계(level_range)를 좁혀 두면 된다.
//! - 깊이 판의 텍스처는 그 패스가 깊이와 스텐실을 처음부터 끝까지 쓰지 않으면 읽어도 된다. 비우며 여는 것과 clear_rect 도 쓰는 것이다. 깊이를 견주기만 하며 읽는 것은 된다.
//==============================================================================
use crate::core::graphic::GlUniformLocation;
use crate::core::graphicsdevice::shaderpack::{read_sha256, write_pair_file_name, ShaderComponent, ShaderUniformLocation};
use crate::core::graphicsdevice::shadertext;
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use std::cell::{RefCell, RefMut};
use std::collections::{BTreeMap, HashMap, HashSet};

mod memory;
#[cfg(test)]
mod tests;

use memory::*;

/// 돌려 쓰는 버퍼(BufferUpdate::Cycled)의 읽은 자리에 이만큼의 프레임 안에 다시 쓰면 알린다. (GPU 와 겹쳐 도는 프레임의 흔한 끝)
const CYCLED_FRAME_COUNT: u64 = 3;

/// 정점과 속성의 시작 자리와 걸음이 맞춰야 하는 배수. (바이트)
const VERTEX_ALIGNMENT: usize = 4;

//==============================================================================
/// 검사의 기록. (스레드마다 하나, 장치를 여럿 지어도 모은다)
//==============================================================================
#[derive(Default)]
struct CheckLog {
	/// 검사 장치를 지은 적이 있는지.
	is_used: bool,
	/// 본 그리기의 수.
	draw_count: u64,
	/// 어긋남의 글마다의 수.
	violation_table: BTreeMap<String, u64>,
	/// 주의의 글마다의 수.
	warning_table: BTreeMap<String, u64>,
}

thread_local! {
	static CHECK_LOG: RefCell<CheckLog> = RefCell::new(CheckLog::default());
}

//==============================================================================
/// 지금까지 본 것의 한 줄. (검사 장치를 짓지 않았으면 None)
//==============================================================================
pub(crate) fn read_check_summary() -> Option<String> {
	CHECK_LOG.with(|log| {
		let log = log.borrow();
		let count = |table: &BTreeMap<String, u64>| (table.values().sum::<u64>(), table.len());
		let ((violation_count, violation_kind_count), (warning_count, warning_kind_count)) = (count(&log.violation_table), count(&log.warning_table));
		log.is_used.then(|| format!("그리기 {} 번 봄, 어긋남 {} (갈래 {}), 주의 {} (갈래 {})", log.draw_count, violation_count, violation_kind_count, warning_count, warning_kind_count))
	})
}

//==============================================================================
/// 모은 어긋남과 주의의 글을 꺼내고 비우기. (시험이 쓴다)
//==============================================================================
#[cfg(test)]
pub(crate) fn take_check_log() -> (Vec<String>, Vec<String>) {
	CHECK_LOG.with(|log| {
		let log = std::mem::take(&mut *log.borrow_mut());
		(log.violation_table.into_keys().collect(), log.warning_table.into_keys().collect())
	})
}

/// 어긋난 것 하나의 설명. (자원의 이름, 어긴 약속, 그때의 값)
type Finding = (String, &'static str, String);

//==============================================================================
/// 검사 장치. (아무 장치나 감싸, 넘기기 앞에 GraphicsDevice 의 약속을 본다)
/// - 어긋남은 약속을 어긴 부름이고, 주의는 백엔드마다 결과가 갈릴 수 있어 알리기만 하는 것이다. 느리니 검증할 때만 쓴다.
///
/// # 예제
/// 패스를 열지 않고 그리는 실수 잡기
/// ```rust
/// use vanilla::graphicsdevice::{CheckDevice, DrawCall, GraphicsDevice, NullDevice};
///
/// let device = CheckDevice::new(Box::new(NullDevice::new(1)));
/// let draw_call = DrawCall { is_indexed: false, first: 0, count: 3, instance_count: 1 };
/// let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| device.draw(&draw_call)));
/// assert!(result.is_err());
/// ```
//==============================================================================
pub struct CheckDevice {
	inner: Box<dyn GraphicsDevice>,
	memory: RefCell<CheckMemory>,
	/// 어긋나면 바로 멈추는지.
	is_stopping: bool,
}

impl CheckDevice {
	//==============================================================================
	/// 어긋나면 바로 멈추는 검사 장치 짓기. (시험)
	///
	/// # 인자
	/// - `inner`: 감쌀 장치.
	///
	/// # 돌려줌
	/// 검사 장치. (어긋난 부름에서 약속과 자원의 이름을 담아 멈춘다)
	//==============================================================================
	pub fn new(inner: Box<dyn GraphicsDevice>) -> CheckDevice {
		CheckDevice::new_with_mode(inner, true)
	}

	//==============================================================================
	/// 어긋난 것을 적고 세기만 하는 검사 장치 짓기. (예제와 게임을 돌릴 때)
	///
	/// # 인자
	/// - `inner`: 감쌀 장치.
	///
	/// # 돌려줌
	/// 검사 장치. (어긋난 것을 표준 오류에 적고 그대로 넘기며, 버릴 때 끝까지 본 수를 적는다)
	//==============================================================================
	pub fn new_reporting(inner: Box<dyn GraphicsDevice>) -> CheckDevice {
		CheckDevice::new_with_mode(inner, false)
	}

	//==============================================================================
	/// 짓기.
	//==============================================================================
	fn new_with_mode(inner: Box<dyn GraphicsDevice>, is_stopping: bool) -> CheckDevice {
		CHECK_LOG.with(|log| log.borrow_mut().is_used = true);
		CheckDevice { inner, memory: RefCell::new(CheckMemory::default()), is_stopping }
	}

	//==============================================================================
	/// 기억 빌리기.
	//==============================================================================
	fn borrow_memory(&self) -> RefMut<'_, CheckMemory> {
		self.memory.borrow_mut()
	}

	//==============================================================================
	/// 본 것 하나 적기. (같은 부름, 자원, 약속이면 한 번만 표준 오류에 적고 수만 센다)
	//==============================================================================
	fn note(&self, is_violation: bool, function_name: &str, (resource, rule, detail): Finding) {
		let text = format!("{}: {}: {}", function_name, resource, rule);
		let full_text = format!("[그래픽 장치 검사] {}: {}{}", if is_violation { "어긋남" } else { "주의" }, text, if detail.is_empty() { detail } else { format!(" ({})", detail) });
		let is_first = CHECK_LOG.with(|log| {
			let mut log = log.borrow_mut();
			let table = if is_violation { &mut log.violation_table } else { &mut log.warning_table };
			let count = table.entry(text).or_insert(0);
			*count += 1;
			*count == 1
		});
		if is_violation && self.is_stopping {
			panic!("{}", full_text);
		}
		if is_first && !self.is_stopping {
			eprintln!("{}", full_text);
		}
	}

	//==============================================================================
	/// 약속 하나 보기.
	///
	/// # 인자
	/// - `is_kept`: 지켰는지.
	/// - `function_name`: 부른 함수.
	/// - `describe`: 어겼을 때의 설명. (지켰으면 부르지 않는다)
	///
	/// # 돌려줌
	/// 받은 is_kept.
	//==============================================================================
	fn expect(&self, is_kept: bool, function_name: &str, describe: impl FnOnce() -> Finding) -> bool {
		if !is_kept {
			self.note(true, function_name, describe());
		}
		is_kept
	}

	//==============================================================================
	/// 주의할 것 하나 보기. (인자는 expect 와 같다)
	//==============================================================================
	fn advise(&self, is_kept: bool, function_name: &str, describe: impl FnOnce() -> Finding) {
		if !is_kept {
			self.note(false, function_name, describe());
		}
	}

	//==============================================================================
	/// 살아 있는 자원인지 보기.
	//==============================================================================
	fn expect_alive(&self, is_alive: bool, function_name: &str, describe_resource: impl FnOnce() -> String) -> bool {
		self.expect(is_alive, function_name, || (describe_resource(), "살아 있는 자원이 아니다. (지웠거나 이 장치가 짓지 않았다)", String::new()))
	}

	//==============================================================================
	/// 새로 받은 손잡이가 살아 있는 것과 겹치지 않는지 보기. (장치의 답)
	//==============================================================================
	fn expect_new_handle(&self, is_new: bool, function_name: &str, label: &str) {
		self.expect(is_new, function_name, || (format!("'{}'", label), "장치가 살아 있는 자원의 번호를 다시 주었다.", String::new()));
	}

	//==============================================================================
	/// 패스 밖인지 보기.
	//==============================================================================
	fn expect_no_pass(&self, memory: &CheckMemory, function_name: &str) {
		self.expect(memory.pass.is_none(), function_name, || (memory.describe_target(memory.pass.as_ref().and_then(|pass| pass.target)), "패스를 닫지 않고 패스 밖의 일을 불렀다.", String::new()));
	}

	//==============================================================================
	/// 프레임 안이고 패스 밖인지 보기.
	//==============================================================================
	fn expect_command(&self, memory: &CheckMemory, function_name: &str) {
		self.expect_no_pass(memory, function_name);
		self.expect(memory.is_frame_open, function_name, || (String::from("프레임"), "프레임을 열지 않고 불렀다.", String::new()));
	}

	//==============================================================================
	/// 연 패스를 고치기. (패스가 없으면 어긋남이다)
	//==============================================================================
	fn edit_pass(&self, memory: &mut CheckMemory, function_name: &str, edit: impl FnOnce(&mut PassMemory)) {
		if self.expect(memory.pass.is_some(), function_name, || (String::from("패스"), "연 패스가 없다.", String::new())) {
			edit(memory.pass.as_mut().expect("바로 앞에서 보았다"));
		}
	}

	//==============================================================================
	/// 형식 하나로 할 수 있는 일. (한 번 묻고 기억한다)
	//==============================================================================
	fn read_support(&self, memory: &mut CheckMemory, format: TextureFormat) -> FormatSupport {
		memory.format_support_table.entry(format).or_insert_with(|| self.inner.read_format_support(format)).clone()
	}

	//==============================================================================
	/// 화면의 꼴을 기억해 두기. (화면을 만지는 부름 앞에)
	//==============================================================================
	fn remember_screen(&self, memory: &mut CheckMemory) {
		if memory.screen_signature.is_none() {
			let signature = self.inner.read_target_signature(None);
			memory.screen_signature = Some(signature);
			memory.screen_content = Some([ImageContent::new(TextureFormat::Rgba8Unorm, 1), ImageContent::new(signature.depth_stencil.unwrap_or(TextureFormat::Depth24), 1)]);
		}
	}
}

impl Drop for CheckDevice {
	//==============================================================================
	/// 버리기. (적고 세기만 하는 장치면 끝까지 본 수를 남긴다)
	//==============================================================================
	fn drop(&mut self) {
		if let (false, Some(check_summary)) = (self.is_stopping, read_check_summary()) {
			eprintln!("그래픽 장치 검사: 끝까지 {}", check_summary);
		}
	}
}

//==============================================================================
/// 받은 바이트의 형식을 그 텍스처에 올릴 수 있는지. (TextureData::format 의 약속)
//==============================================================================
fn is_upload_format_accepted(texture_format: TextureFormat, data_format: TextureFormat) -> bool {
	texture_format == data_format || matches!((texture_format, data_format), (TextureFormat::Rgba16Float, TextureFormat::Rgba32Float) | (TextureFormat::Rgb16Float, TextureFormat::Rgb32Float))
}

//==============================================================================
/// 판의 채널 수. (판을 텍스처로 옮길 때 견준다, 깊이와 압축 형식은 0)
//==============================================================================
fn read_channel_count(format: TextureFormat) -> u32 {
	match format {
		TextureFormat::R8Unorm | TextureFormat::R8Uint => 1,
		TextureFormat::Rg16Uint => 2,
		TextureFormat::Rgb8Unorm | TextureFormat::Rgb16Float | TextureFormat::Rgb32Float => 3,
		TextureFormat::Rgba16Uint | TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgb10A2Unorm | TextureFormat::Rgba16Float | TextureFormat::Rgba32Float => 4,
		TextureFormat::Depth16 | TextureFormat::Depth24 | TextureFormat::Depth24Stencil8 | TextureFormat::Compressed(_, _) => 0,
	}
}

//==============================================================================
/// sRGB 로 담는 색 형식인지. (판에 붙일 수 있는 것은 하나다)
//==============================================================================
fn is_srgb(format: TextureFormat) -> bool {
	format == TextureFormat::Rgba8UnormSrgb
}

//==============================================================================
/// 텍스처의 꼴이 같은지. (층 수와 깊이는 보지 않는다)
//==============================================================================
fn is_same_shape(left: TextureShape, right: TextureShape) -> bool {
	std::mem::discriminant(&left) == std::mem::discriminant(&right)
}

//==============================================================================
/// 왼쪽, 아래, 가로, 세로의 네모가 판 안인지.
//==============================================================================
fn is_rect_inside(rect: [i32; 4], size: [u32; 2]) -> bool {
	rect.iter().all(|value| *value >= 0) && (rect[0] as u32).checked_add(rect[2] as u32).is_some_and(|right| right <= size[0]) && (rect[1] as u32).checked_add(rect[3] as u32).is_some_and(|top| top <= size[1])
}

//==============================================================================
// 텍스처와 샘플러.
//==============================================================================
impl CheckDevice {
	//==============================================================================
	/// 지을 텍스처 보기.
	//==============================================================================
	fn check_texture_descriptor(&self, memory: &mut CheckMemory, descriptor: &TextureDescriptor) {
		const NAME: &str = "create_texture";
		let resource = || format!("텍스처 '{}'", descriptor.label);
		let limits = self.inner.get_limits();
		let [width, height] = descriptor.size;
		let (maximum_size, maximum_layers) = match descriptor.shape {
			TextureShape::Flat => (limits.maximum_texture_size, 1),
			TextureShape::Cube => (limits.maximum_cube_size, 6),
			TextureShape::Array(_) => (limits.maximum_texture_size, limits.maximum_array_layers),
			TextureShape::Volume(_) => (limits.maximum_volume_size, limits.maximum_volume_size),
		};
		let layer_count = read_layer_count(descriptor.shape, 0);
		self.expect(width > 0 && height > 0 && layer_count > 0 && width.max(height) <= maximum_size && layer_count <= maximum_layers, NAME, || (resource(), "크기가 0 이거나 장치의 한도를 넘는다.", format!("{} x {} x {}, 한도 {} 과 층 {}", width, height, layer_count, maximum_size, maximum_layers)));
		self.expect(descriptor.shape != TextureShape::Cube || width == height, NAME, || (resource(), "큐브의 가로와 세로가 다르다.", format!("{} x {}", width, height)));
		let longest_side = if let TextureShape::Volume(depth) = descriptor.shape { width.max(height).max(depth) } else { width.max(height) };
		let maximum_level_count = u32::BITS - longest_side.leading_zeros();
		self.expect((1..=maximum_level_count.max(1)).contains(&descriptor.level_count), NAME, || (resource(), "밉 단계의 수가 크기에 맞지 않는다.", format!("{} 단계, 받는 것은 1 ~ {}", descriptor.level_count, maximum_level_count)));
		self.expect(descriptor.sample_count == 1, NAME, || (resource(), "멀티샘플 판을 텍스처로 짓는다. (표면으로 짓는다)", format!("표본 {}", descriptor.sample_count)));
		let support = self.read_support(memory, descriptor.format);
		self.expect((!descriptor.usage.is_sampled || support.is_sampled) && (!descriptor.usage.is_render_target || support.is_render_target), NAME, || (resource(), "장치가 받지 않는 형식과 쓰임의 짝이다.", format!("{:?}, {:?}", descriptor.format, descriptor.usage)));
		self.check_sampler_levels(NAME, resource, &descriptor.sampler, descriptor.level_count);
		let (block_width, block_height, _) = descriptor.format.read_block_size();
		self.advise(width.is_multiple_of(block_width) && height.is_multiple_of(block_height), NAME, || (resource(), "압축 텍스처의 크기가 블록의 배수가 아니다. (받지 않는 DirectX 12 기기가 있다)", format!("{} x {}, 블록 {} x {}", width, height, block_width, block_height)));
		let Some(initial_data) = descriptor.initial_data else {
			return;
		};
		self.expect(is_upload_format_accepted(descriptor.format, initial_data.format), NAME, || (resource(), "바이트의 형식을 이 텍스처에 올리지 못한다.", format!("{:?} 에 {:?}", descriptor.format, initial_data.format)));
		let face_count = if descriptor.shape == TextureShape::Cube { 6 } else { 1 };
		self.expect(initial_data.image_list.len().is_multiple_of(face_count) && initial_data.image_list.len() <= face_count * descriptor.level_count as usize, NAME, || (resource(), "처음 바이트의 장 수가 단계와 면의 수에 맞지 않는다.", format!("{} 장", initial_data.image_list.len())));
		for (image_index, image_bytes) in initial_data.image_list.iter().enumerate() {
			let level = (image_index / face_count) as u32;
			let [level_width, level_height] = descriptor.size.map(|size| (size >> level.min(31)).max(1));
			let layer_count = if face_count == 6 { 1 } else { read_layer_count(descriptor.shape, level) };
			let byte_count = initial_data.format.compute_row_byte_count(level_width) * initial_data.format.compute_row_count(level_height) * layer_count as usize;
			self.expect(image_bytes.len() >= byte_count, NAME, || (resource(), "처음 바이트가 모자란다.", format!("{} 번 장에 {} 바이트, 받은 것 {}", image_index, byte_count, image_bytes.len())));
		}
	}

	//==============================================================================
	/// 읽을 밉 단계가 텍스처 안인지 보기.
	//==============================================================================
	fn check_sampler_levels(&self, function_name: &str, describe_resource: impl Fn() -> String, sampler: &SamplerDescriptor, level_count: u32) {
		let [first_level, last_level] = sampler.level_range;
		self.expect(first_level <= last_level && u32::from(first_level) < level_count, function_name, || (describe_resource(), "읽을 밉 단계가 텍스처 밖이다.", format!("{} ~ {}, 단계 {} 개", first_level, last_level, level_count)));
	}

	//==============================================================================
	/// 텍스처의 네모가 그 장 안인지 보기. (압축 형식은 블록의 자리에 맞는지도)
	//==============================================================================
	fn check_region(&self, memory: &CheckMemory, function_name: &str, texture: TextureHandle, region: &TextureRegion) {
		let Some(record) = memory.texture_table.get(&texture) else {
			return;
		};
		let level_size = record.read_level_size(region.level);
		let is_inside = region.level < record.level_count && region.layer < record.read_layer_count(region.level) && (0..2).all(|axis| region.origin[axis].checked_add(region.size[axis]).is_some_and(|end| end <= level_size[axis]));
		self.expect(is_inside, function_name, || (memory.describe_texture(texture), "네모가 텍스처 밖으로 나간다.", format!("{:?}, 그 단계의 크기 {:?}, 단계 {} 개", region, level_size, record.level_count)));
		let (block_width, block_height, _) = record.format.read_block_size();
		let is_aligned = [block_width, block_height].iter().enumerate().all(|(axis, block_size)| region.origin[axis].is_multiple_of(*block_size) && (region.size[axis].is_multiple_of(*block_size) || region.origin[axis] + region.size[axis] == level_size[axis]));
		self.expect(is_aligned, function_name, || (memory.describe_texture(texture), "압축 텍스처의 네모가 블록에 맞지 않는다.", format!("{:?}, 블록 {} x {}", region, block_width, block_height)));
	}
}

//==============================================================================
// 버퍼와 정점 묶음.
//==============================================================================
impl CheckDevice {
	//==============================================================================
	/// 정점 묶음의 서술자 보기. (칸과 속성의 짝, 자리와 걸음의 맞춤, 살아 있는 버퍼)
	//==============================================================================
	fn check_vertex_input_descriptor(&self, memory: &CheckMemory, function_name: &str, descriptor: &VertexInputDescriptor) {
		let resource = || {
			let label_list: Vec<String> = descriptor.buffers.iter().map(|(buffer, _)| memory.describe_buffer(*buffer)).collect();
			format!("정점 묶음 ({})", label_list.join(", "))
		};
		self.expect(descriptor.layouts.len() == descriptor.buffers.len(), function_name, || (resource(), "칸의 수와 버퍼의 수가 다르다.", format!("칸 {}, 버퍼 {}", descriptor.layouts.len(), descriptor.buffers.len())));
		let maximum_location = self.inner.get_limits().maximum_vertex_attributes;
		for (attribute_index, attribute) in descriptor.attributes.iter().enumerate() {
			self.expect(attribute.location < maximum_location, function_name, || (resource(), "속성 자리가 장치의 한도를 넘는다.", format!("자리 {}, 한도 {}", attribute.location, maximum_location)));
			self.expect(descriptor.attributes[..attribute_index].iter().all(|previous| previous.location != attribute.location), function_name, || (resource(), "같은 속성 자리가 두 번 나온다.", format!("자리 {}", attribute.location)));
			let Some(layout) = descriptor.layouts.get(attribute.buffer_slot as usize) else {
				self.expect(false, function_name, || (resource(), "속성이 없는 칸을 읽는다.", format!("자리 {} 의 칸 {}", attribute.location, attribute.buffer_slot)));
				continue;
			};
			self.expect(attribute.offset + attribute.format.read_byte_count() <= layout.stride, function_name, || (resource(), "속성이 한 걸음을 넘는다.", format!("자리 {} 은 {} 바이트부터 {}, 걸음 {}", attribute.location, attribute.offset, attribute.format.read_byte_count(), layout.stride)));
			self.expect((attribute.offset as usize).is_multiple_of(VERTEX_ALIGNMENT), function_name, || (resource(), "속성의 자리가 4 바이트에 맞지 않는다.", format!("자리 {} 의 {}", attribute.location, attribute.offset)));
		}
		for layout in descriptor.layouts {
			self.expect((layout.stride as usize).is_multiple_of(VERTEX_ALIGNMENT), function_name, || (resource(), "걸음이 4 바이트에 맞지 않는다.", format!("걸음 {}", layout.stride)));
		}
		for (buffer, byte_offset) in descriptor.buffers {
			self.check_vertex_buffer(memory, function_name, *buffer, *byte_offset);
		}
	}

	//==============================================================================
	/// 정점 묶음에 걸 버퍼 보기.
	//==============================================================================
	fn check_vertex_buffer(&self, memory: &CheckMemory, function_name: &str, buffer: BufferHandle, byte_offset: usize) {
		if self.expect_alive(memory.buffer_table.contains_key(&buffer), function_name, || memory.describe_buffer(buffer)) {
			self.expect(byte_offset.is_multiple_of(VERTEX_ALIGNMENT), function_name, || (memory.describe_buffer(buffer), "정점 버퍼의 시작 자리가 4 바이트에 맞지 않는다.", format!("{}", byte_offset)));
			self.check_buffer_kind(memory, function_name, buffer, BufferKind::Vertex);
		}
	}

	//==============================================================================
	/// 지은 종류대로 거는지 보기.
	//==============================================================================
	fn check_buffer_kind(&self, memory: &CheckMemory, function_name: &str, buffer: BufferHandle, kind: BufferKind) {
		if let Some(record) = memory.buffer_table.get(&buffer) {
			self.advise(record.kind == kind, function_name, || (memory.describe_buffer(buffer), "지은 종류와 다른 쓰임으로 건다.", format!("지은 것 {:?}, 거는 것 {:?}", record.kind, kind)));
		}
	}

	//==============================================================================
	/// 버퍼의 한 구간을 그리기가 읽는 것으로 보기. (크기 안인지, 쓴 바이트인지)
	//==============================================================================
	fn check_buffer_read(&self, memory: &mut CheckMemory, held_serial: u64, buffer: BufferHandle, byte_offset: usize, byte_count: usize, describe_use: impl Fn() -> String) {
		const NAME: &str = "draw";
		let is_alive = memory.buffer_table.get(&buffer).is_some_and(|record| record.serial == held_serial);
		if !self.expect(is_alive, NAME, || (memory.describe_buffer(buffer), "그리기가 지운 버퍼를 읽는다.", describe_use())) {
			return;
		}
		let record = &memory.buffer_table[&buffer];
		let byte_end = byte_offset.saturating_add(byte_count);
		if !self.expect(byte_end <= record.byte_count, NAME, || (memory.describe_buffer(buffer), "그리기가 버퍼 밖을 읽는다.", format!("{}, {} 부터 {} 바이트, 버퍼 {}", describe_use(), byte_offset, byte_count, record.byte_count))) {
			return;
		}
		self.advise(record.written.covers(byte_offset, byte_end), NAME, || (memory.describe_buffer(buffer), "그리기가 쓴 적이 없는 바이트를 읽는다.", format!("{}, {} 부터 {} 바이트", describe_use(), byte_offset, byte_count)));
		if record.update == BufferUpdate::Cycled {
			let frame_number = memory.frame_number;
			let range_list = &mut memory.buffer_table.get_mut(&buffer).expect("바로 앞에서 보았다").read_range_list;
			match range_list.iter_mut().find(|range| (range.0, range.1) == (byte_offset, byte_end)) {
				Some(range) => {
					range.2 = frame_number;
				}
				None => {
					range_list.push((byte_offset, byte_end, frame_number));
				}
			}
		}
	}

	//==============================================================================
	/// 색인으로 그릴 때 가장 큰 색인. (내용을 모르는 버퍼면 None)
	//==============================================================================
	fn find_maximum_index(&self, memory: &mut CheckMemory, buffer: BufferHandle, format: IndexFormat, draw_call: &DrawCall) -> Option<u32> {
		let index_byte_count = read_index_byte_count(format);
		let record = memory.buffer_table.get_mut(&buffer)?;
		let start = draw_call.first as usize * index_byte_count;
		let bytes = record.index_bytes.get(start..start + draw_call.count as usize * index_byte_count)?;
		let maximum_index = *record.maximum_index_table.entry((draw_call.first, draw_call.count, index_byte_count)).or_insert_with(|| match format {
			IndexFormat::Uint16 => bytes.chunks_exact(2).map(|bytes| u32::from(u16::from_ne_bytes([bytes[0], bytes[1]]))).max().unwrap_or(0),
			IndexFormat::Uint32 => bytes.chunks_exact(4).map(|bytes| u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])).max().unwrap_or(0),
		});
		Some(maximum_index)
	}
}

//==============================================================================
/// 색인 하나의 바이트.
//==============================================================================
fn read_index_byte_count(format: IndexFormat) -> usize {
	match format {
		IndexFormat::Uint16 => 2,
		IndexFormat::Uint32 => 4,
	}
}

//==============================================================================
// 렌더 판.
//==============================================================================
impl CheckDevice {
	//==============================================================================
	/// 판에 붙일 것 하나 보기.
	///
	/// # 돌려줌
	/// 붙일 것의 열쇠와 꼴. (죽은 자원이면 None)
	//==============================================================================
	fn check_attachment(&self, memory: &mut CheckMemory, function_name: &str, label: &str, attachment: &RenderTargetAttachment, is_color: bool) -> Option<(ImageKey, ImageForm)> {
		let resource = || format!("판 '{}'", label);
		let Some(image) = memory.find_attachment_key(attachment) else {
			self.expect(false, function_name, || (resource(), "살아 있지 않은 것을 붙인다.", format!("{:?}", attachment)));
			return None;
		};
		if let RenderTargetAttachment::Texture(view) = attachment {
			let record = &memory.texture_table[&view.texture];
			self.expect(record.usage.is_render_target || record.usage.is_copied, function_name, || (memory.describe_texture(view.texture), "판에 붙이는 쓰임(is_render_target 이나 is_copied)으로 짓지 않았다.", format!("판 '{}'", label)));
			let is_inside = view.level < record.level_count && view.layer < record.read_layer_count(view.level);
			if !self.expect(is_inside, function_name, || (memory.describe_texture(view.texture), "없는 단계나 층을 붙인다.", format!("{} 단계 {} 층", view.level, view.layer))) {
				return None;
			}
		}
		let form = memory.find_image_form(image)?;
		self.expect(form.format.is_depth() != is_color, function_name, || (resource(), "색과 깊이의 자리가 바뀌었다.", format!("{:?}", form.format)));
		let support = self.read_support(memory, form.format);
		self.expect(support.is_render_target, function_name, || (resource(), "장치가 판으로 받지 않는 형식이다.", format!("{:?}", form.format)));
		Some((image, form))
	}

	//==============================================================================
	/// 한 판에 붙인 것들의 크기와 표본 수가 같은지 보기.
	//==============================================================================
	fn check_same_forms(&self, function_name: &str, label: &str, form_list: &[ImageForm]) {
		if let Some((first, rest)) = form_list.split_first() {
			for form in rest {
				self.expect(form.size == first.size, function_name, || (format!("판 '{}'", label), "붙인 것들의 크기가 다르다.", format!("{:?} 와 {:?}", first.size, form.size)));
				self.expect(form.sample_count == first.sample_count, function_name, || (format!("판 '{}'", label), "붙인 것들의 표본 수가 다르다.", format!("{} 와 {}", first.sample_count, form.sample_count)));
			}
		}
	}

	//==============================================================================
	/// 옮기고 읽을 판 찾기. (살아 있는지, 붙은 것이 살아 있는지)
	//==============================================================================
	fn check_target_alive(&self, memory: &mut CheckMemory, function_name: &str, target: Option<RenderTargetHandle>) -> Option<TargetMemory> {
		self.remember_screen(memory);
		let view = memory.find_target_view(target);
		self.expect_alive(view.is_some(), function_name, || memory.describe_target(target));
		let view = view?;
		for image in view.color_list.iter().chain([&view.depth_stencil]).flatten() {
			let is_alive = matches!(image, ImageKey::ScreenColor | ImageKey::ScreenDepth) || memory.find_image_form(*image).is_some();
			self.expect(is_alive, function_name, || (memory.describe_target(target), "지운 텍스처나 표면이 붙어 있다.", memory.describe_image(*image)));
		}
		Some(view)
	}

	//==============================================================================
	/// 옮기거나 읽을 이미지 하나 보기. (붙어 있는지, 원본이면 내용이 있는지)
	/// - 판에 붙이는 텍스처는 복사하는 쓰임(is_copied)이 없어도 옮기고 읽으므로 쓰임은 보지 않는다.
	//==============================================================================
	fn check_copied_image(&self, memory: &mut CheckMemory, function_name: &str, target: Option<RenderTargetHandle>, image: Option<ImageKey>, is_source: bool) -> Option<(ImageKey, ImageForm)> {
		let found = image.and_then(|image| memory.find_image_form(image).map(|form| (image, form)));
		self.expect(found.is_some(), function_name, || (memory.describe_target(target), if is_source { "읽을 자리에 붙은 것이 없다." } else { "쓸 자리에 붙은 것이 없다." }, String::new()));
		let (image, form) = found?;
		if is_source {
			let is_written = memory.is_image_written(image);
			self.advise(is_written, function_name, || (memory.describe_content(image), "정해지지 않은 내용을 읽는다.", memory.describe_image(image)));
		}
		Some((image, form))
	}

	//==============================================================================
	/// 이미지 하나를 쓴 것으로 두기.
	//==============================================================================
	fn note_image_written(&self, memory: &mut CheckMemory, image: ImageKey, is_main: bool, is_stencil: bool) {
		if let Some((content, image_index)) = memory.find_image_content(image) {
			if is_main {
				content.main.set(image_index, true);
			}
			if is_stencil {
				content.stencil.set(image_index, true);
			}
		}
	}
}

//==============================================================================
// 프로그램.
//==============================================================================
impl CheckDevice {
	//==============================================================================
	/// 살아 있고 다 지은 프로그램인지 보기.
	//==============================================================================
	fn check_program(&self, memory: &CheckMemory, function_name: &str, program: ProgramHandle) -> bool {
		let record = memory.program_table.get(&program);
		self.expect_alive(record.is_some(), function_name, || memory.describe_program(program)) && self.expect(record.is_some_and(|record| !record.is_pending), function_name, || (memory.describe_program(program), "맡긴 채 끝내지 않은 프로그램이다. (finish_program 을 먼저 부른다)", String::new()))
	}

	//==============================================================================
	/// 프로그램이 정말 읽는 샘플러와 속성을 한 번 물어 기억하기.
	//==============================================================================
	fn remember_program_use(&self, memory: &mut CheckMemory, program: ProgramHandle) {
		let Some(record) = memory.program_table.get_mut(&program).filter(|record| record.program_use.is_none()) else {
			return;
		};
		let Some(reflection) = &record.reflection else {
			return;
		};
		let mut sampler_list = Vec::new();
		for sampler in self.inner.list_samplers(program) {
			let index = reflection.samplers.iter().position(|declared| declared.name == sampler.name);
			let declared = index.map(|index| &reflection.samplers[index]);
			if self.expect(declared.is_some_and(|declared| is_same_shape(declared.shape, sampler.shape) && sampler.count <= declared.count), "list_samplers", || (format!("프로그램 '{}' ({})", record.label, record.hash_text), "장치가 답한 샘플러가 글의 선언과 다르다.", format!("{:?}, 글은 {:?}", sampler, declared))) {
				let declared = declared.expect("바로 앞에서 보았다");
				sampler_list.push(SamplerUse { name: sampler.name, shape: sampler.shape, component: declared.component, is_compare: declared.is_compare, count: sampler.count, index: index.unwrap_or(0) as u32 });
			}
		}
		let attribute_list = reflection.attributes.iter().filter_map(|attribute| self.inner.find_attribute(program, &attribute.name).map(|location| (attribute.name.clone(), location, attribute.value_type))).collect();
		record.program_use = Some(ProgramUse { sampler_list, attribute_list });
	}

	//==============================================================================
	/// 유니폼에 쓸 값 보기. (타입과 수) 샘플러면 유닛을 기억한다.
	//==============================================================================
	fn check_uniform_value(&self, memory: &mut CheckMemory, program: ProgramHandle, location: &GlUniformLocation, value: UniformValue) {
		const NAME: &str = "write_uniform";
		let maximum_unit = self.inner.get_limits().maximum_texture_units;
		let Some(record) = memory.program_table.get_mut(&program) else {
			return;
		};
		let Some(reflection) = &record.reflection else {
			return;
		};
		let resource = || format!("프로그램 '{}' ({})", record.label, record.hash_text);
		let Some(uniform) = record.location_table.get(&location.0).copied() else {
			self.expect(false, NAME, || (resource(), "find_uniform 이 준 자리가 아니다.", format!("자리 {}", location.0)));
			return;
		};
		let (value_component, row_count, column_count, value_count) = match value {
			UniformValue::Float(count, values) => (ShaderComponent::Float, count, 1, values.len()),
			UniformValue::Int(count, values) => (ShaderComponent::Int, count, 1, values.len()),
			UniformValue::Uint(count, values) => (ShaderComponent::Uint, count, 1, values.len()),
			UniformValue::Matrix3(values) => (ShaderComponent::Float, 3, 3, values.len()),
			UniformValue::Matrix4(values) => (ShaderComponent::Float, 4, 4, values.len()),
		};
		let element_value_count = usize::from(row_count) * usize::from(column_count);
		let is_whole = value_count > 0 && value_count.is_multiple_of(element_value_count.max(1));
		match uniform {
			ShaderUniformLocation::Value { index, .. } => {
				let Some(declared) = reflection.uniforms.get(index as usize) else {
					return;
				};
				let value_type = declared.value_type;
				let is_same_component = value_type.component == value_component || value_type.component == ShaderComponent::Bool;
				self.expect(is_same_component && value_type.row_count == row_count && value_type.column_count == column_count, NAME, || (format!("{} 의 '{}'", resource(), declared.name), "유니폼의 타입과 값의 타입이 다르다. (장치가 쓰지 않는다)", format!("{:?} 에 {:?}", value_type, value)));
				self.expect(is_whole && (declared.is_array || value_count == element_value_count), NAME, || (format!("{} 의 '{}'", resource(), declared.name), "값의 수가 유니폼에 맞지 않는다.", format!("{} 개, 원소 하나에 {} 개", value_count, element_value_count)));
			}
			ShaderUniformLocation::Sampler { index, element } => {
				let Some(declared) = reflection.samplers.get(index as usize) else {
					return;
				};
				let sampler_resource = format!("{} 의 '{}'", resource(), declared.name);
				let UniformValue::Int(1, unit_list) = value else {
					self.expect(false, NAME, || (sampler_resource, "샘플러에 정수가 아닌 값을 쓴다.", format!("{:?}", value)));
					return;
				};
				self.expect(is_whole && (declared.is_array || value_count == 1), NAME, || (sampler_resource.clone(), "값의 수가 유니폼에 맞지 않는다.", format!("{} 개", value_count)));
				self.expect(unit_list.iter().all(|unit| *unit >= 0 && (*unit as u32) < maximum_unit), NAME, || (sampler_resource, "텍스처 유닛이 장치의 한도를 넘는다.", format!("{:?}, 한도 {}", unit_list, maximum_unit)));
				for (offset, unit) in unit_list.iter().enumerate() {
					record.unit_table.insert((index, element + offset as u32), (*unit).max(0) as u32);
				}
			}
		}
	}
}

//==============================================================================
// 패스와 그리기.
//==============================================================================
impl CheckDevice {
	//==============================================================================
	/// 열 패스 보고 기억하기.
	//==============================================================================
	fn open_pass(&self, memory: &mut CheckMemory, descriptor: &PassDescriptor) {
		const NAME: &str = "begin_pass";
		self.expect_command(memory, NAME);
		let view = self.check_target_alive(memory, NAME, descriptor.target).unwrap_or(TargetMemory { label: String::new(), color_list: Vec::new(), depth_stencil: None });
		let resource = || format!("판 '{}'", view.label);
		self.expect(view.color_list.iter().chain([&view.depth_stencil]).any(Option::is_some), NAME, || (resource(), "붙은 것이 하나도 없는 판을 연다.", String::new()));
		for image in view.color_list.iter().chain([&view.depth_stencil]).flatten() {
			let is_drawn = !matches!(image, ImageKey::Attachment(RenderTargetAttachment::Texture(view), _) if memory.texture_table.get(&view.texture).is_some_and(|record| !record.usage.is_render_target));
			self.expect(is_drawn, NAME, || (memory.describe_content(*image), "그리는 쓰임(is_render_target)으로 짓지 않은 텍스처에 그린다.", resource()));
		}
		let signature = self.inner.read_target_signature(descriptor.target);
		self.expect((0.0..=1.0).contains(&descriptor.clear_depth), NAME, || (resource(), "비우는 깊이가 0 ~ 1 밖이다.", format!("{}", descriptor.clear_depth)));
		for (attachment_index, actions) in descriptor.color_actions.iter().enumerate() {
			match view.color_list.get(attachment_index).copied().flatten() {
				Some(image) => {
					self.apply_load_action(memory, image, actions.0, false);
				}
				None => {
					self.expect(actions.0 == LoadAction::Load && actions.1 == StoreAction::Store, NAME, || (resource(), "붙은 것이 없는 자리를 비우거나 버린다.", format!("색 판 {} 에 {:?}", attachment_index, actions)));
				}
			}
		}
		let has_stencil = signature.depth_stencil.is_some_and(|format| format.has_stencil());
		for (is_stencil, is_present, actions) in [(false, view.depth_stencil.is_some(), descriptor.depth_actions), (true, has_stencil, descriptor.stencil_actions)] {
			match view.depth_stencil {
				Some(image) if is_present => {
					self.apply_load_action(memory, image, actions.0, is_stencil);
				}
				_ => {
					self.expect(actions.0 == LoadAction::Load && actions.1 == StoreAction::Store, NAME, || (resource(), "붙은 것이 없는 자리를 비우거나 버린다.", format!("{} 에 {:?}", if is_stencil { "스텐실" } else { "깊이" }, actions)));
				}
			}
		}
		let is_cleared = |actions: (LoadAction, StoreAction)| actions.0 != LoadAction::Load;
		memory.pass = Some(PassMemory {
			target: descriptor.target,
			view,
			signature,
			color_store_list: descriptor.color_actions.map(|actions| actions.1),
			depth_store: descriptor.depth_actions.1,
			stencil_store: descriptor.stencil_actions.1,
			pipeline: None,
			vertex_input: None,
			unit_table: HashMap::new(),
			block_table: HashMap::new(),
			constant_attribute_set: HashSet::new(),
			has_viewport: false,
			read_texture_set: HashSet::new(),
			is_depth_written: is_cleared(descriptor.depth_actions) || is_cleared(descriptor.stencil_actions),
			is_depth_read: false,
		});
	}

	//==============================================================================
	/// 패스를 열 때의 내용 보기.
	//==============================================================================
	fn apply_load_action(&self, memory: &mut CheckMemory, image: ImageKey, action: LoadAction, is_stencil: bool) {
		let Some((content, image_index)) = memory.find_image_content(image) else {
			return;
		};
		let written_images = if is_stencil { &mut content.stencil } else { &mut content.main };
		match action {
			LoadAction::Load => {
				let is_written = written_images.is_written(image_index);
				self.advise(is_written, "begin_pass", || (memory.describe_content(image), if is_stencil { "정해지지 않은 스텐실을 이어 그린다. (LoadAction::Load)" } else { "정해지지 않은 내용을 이어 그린다. (LoadAction::Load)" }, memory.describe_image(image)));
			}
			LoadAction::Clear => {
				written_images.set(image_index, true);
			}
			LoadAction::Discard => {
				written_images.set(image_index, false);
			}
		}
	}

	//==============================================================================
	/// 닫는 패스의 내용 정하기. (버리라고 한 것은 정해지지 않은 것이 된다)
	//==============================================================================
	fn finish_pass(&self, memory: &mut CheckMemory) {
		let Some(pass) = memory.pass.take() else {
			return;
		};
		memory.used_unit_set.extend(pass.unit_table.iter().filter(|(_, choice)| choice.texture.is_some()).map(|(unit, _)| *unit));
		memory.used_attribute_set.extend(&pass.constant_attribute_set);
		for (attachment_index, image) in pass.view.color_list.iter().enumerate() {
			if let (Some(image), Some(StoreAction::Discard)) = (image, pass.color_store_list.get(attachment_index)) {
				if let Some((content, image_index)) = memory.find_image_content(*image) {
					content.main.set(image_index, false);
				}
			}
		}
		if let Some((content, image_index)) = pass.view.depth_stencil.and_then(|image| memory.find_image_content(image)) {
			if pass.depth_store == StoreAction::Discard {
				content.main.set(image_index, false);
			}
			if pass.stencil_store == StoreAction::Discard {
				content.stencil.set(image_index, false);
			}
		}
	}

	//==============================================================================
	/// 이 패스가 깊이나 스텐실을 쓰는 것 적기. (그 깊이 텍스처를 이 패스에서 읽었으면 되먹임이다)
	//==============================================================================
	fn note_depth_written(&self, memory: &CheckMemory, pass: &mut PassMemory, function_name: &str) {
		pass.is_depth_written = true;
		self.expect(!pass.is_depth_read, function_name, || (memory.describe_target(pass.target), "이 패스에서 읽은 깊이 텍스처에 쓴다. (되먹임)", String::new()));
	}

	//==============================================================================
	/// 고를 파이프라인 보기. (판의 꼴, 섞기와 조각 출력이 형식에 맞는지, 깊이와 스텐실이 있는지)
	//==============================================================================
	fn check_pipeline(&self, memory: &mut CheckMemory, descriptor: &PipelineDescriptor) {
		const NAME: &str = "set_pipeline";
		if !self.expect_alive(memory.program_table.contains_key(&descriptor.program), NAME, || memory.describe_program(descriptor.program)) {
			return;
		}
		let resource = memory.describe_program(descriptor.program);
		let Some((target_name, signature)) = memory.pass.as_ref().map(|pass| (memory.describe_target(pass.target), pass.signature)) else {
			return;
		};
		self.expect(descriptor.target == signature, NAME, || (resource.clone(), "파이프라인의 판의 꼴이 연 판과 다르다.", format!("{}: {:?}, 파이프라인 {:?}", target_name, signature, descriptor.target)));
		self.expect(descriptor.vertex_layout != 0, NAME, || (resource.clone(), "정점 꼴의 번호가 0 이다.", String::new()));
		let state = &descriptor.state;
		let is_attached = |attachment_index: usize| signature.colors.get(attachment_index).copied().flatten().is_some();
		self.expect((0..8).all(|index| state.color_attachment_mask & (1 << index) == 0 || is_attached(index)), NAME, || (resource.clone(), "붙은 것이 없는 색 판에 그린다.", format!("{}: 비트 {:#b}", target_name, state.color_attachment_mask)));
		let has_written_color = (0..8).any(|index| state.color_attachment_mask & (1 << index) != 0 && is_attached(index));
		self.expect(has_written_color || state.color_write == [false; 4], NAME, || (resource.clone(), "그리는 색 판이 없는데 색 쓰기가 켜져 있다.", format!("{}: 비트 {:#b}, 쓰는 채널 {:?}", target_name, state.color_attachment_mask, state.color_write)));
		self.expect(state.depth.is_none() || signature.depth_stencil.is_some(), NAME, || (resource.clone(), "깊이 판이 없는데 깊이를 견준다.", target_name.clone()));
		self.expect(state.stencil.is_none() || signature.depth_stencil.is_some_and(|format| format.has_stencil()), NAME, || (resource.clone(), "스텐실 판이 없는데 스텐실을 견준다.", target_name.clone()));
		self.expect(!state.is_alpha_to_coverage || signature.sample_count > 1, NAME, || (resource.clone(), "멀티샘플이 아닌 판에 알파로 표본을 덮는다.", target_name.clone()));
		let reflection = memory.program_table.get(&descriptor.program).and_then(|record| record.reflection.clone());
		for (attachment_index, format) in signature.colors.iter().enumerate().filter(|(index, _)| state.color_attachment_mask & (1 << index) != 0) {
			let Some(format) = *format else {
				continue;
			};
			let support = self.read_support(memory, format);
			// 정수 색 판은 섞기를 켜도 섞지 않는다. (RenderState::blend 의 약속)
			self.expect(state.blend.is_none() || support.is_blended || format.is_integer(), NAME, || (resource.clone(), "섞지 못하는 형식의 색 판에 섞는다.", format!("{}: 색 판 {} 의 {:?}", target_name, attachment_index, format)));
			let Some(reflection) = &reflection else {
				continue;
			};
			let output = reflection.outputs.iter().find(|output| (output.location..output.location + output.count).contains(&(attachment_index as u32)));
			self.advise(output.is_some(), NAME, || (resource.clone(), "조각 셰이더의 출력이 없는 색 판에 그린다.", format!("{}: 색 판 {}", target_name, attachment_index)));
			if let Some(output) = output {
				let is_integer_output = output.value_type.component != ShaderComponent::Float;
				self.expect(is_integer_output == format.is_integer(), NAME, || (resource.clone(), "조각 셰이더의 출력과 색 판의 형식이 정수와 실수로 갈린다.", format!("{}: 색 판 {} 의 {:?}", target_name, attachment_index, format)));
			}
		}
		if let Some(reflection) = &reflection {
			self.expect(state.topology != Topology::Points || reflection.features.writes_point_size, NAME, || (resource.clone(), "점을 그리는데 셰이더가 점의 크기(gl_PointSize)를 쓰지 않는다.", String::new()));
		}
	}

	//==============================================================================
	/// 그리기 하나 보기. (고른 것이 다 있는지, 읽는 것이 맞는지, 되먹임, 내용)
	//==============================================================================
	fn check_draw(&self, memory: &mut CheckMemory, draw_call: &DrawCall) {
		const NAME: &str = "draw";
		if !self.expect(memory.pass.is_some(), NAME, || (String::from("패스"), "연 패스가 없다.", String::new())) || draw_call.count == 0 || draw_call.instance_count == 0 {
			return;
		}
		CHECK_LOG.with(|log| log.borrow_mut().draw_count += 1);
		let mut pass = memory.pass.take().expect("바로 앞에서 보았다");
		let target_name = memory.describe_target(pass.target);
		self.expect(pass.has_viewport, NAME, || (target_name.clone(), "이 패스에서 뷰포트를 고르지 않았다.", String::new()));
		let has_pipeline = self.expect(pass.pipeline.is_some(), NAME, || (target_name.clone(), "이 패스에서 파이프라인을 고르지 않았다.", String::new()));
		let has_vertex_input = self.expect(pass.vertex_input.is_some(), NAME, || (target_name.clone(), "이 패스에서 정점 묶음을 고르지 않았다.", String::new()));
		if let (true, true, Some(pipeline), Some((vertex_input, revision))) = (has_pipeline, has_vertex_input, pass.pipeline, pass.vertex_input) {
			if self.expect_alive(memory.program_table.contains_key(&pipeline.program), NAME, || memory.describe_program(pipeline.program)) {
				self.remember_program_use(memory, pipeline.program);
				self.check_draw_vertices(memory, &pass, &pipeline, vertex_input, revision, draw_call);
				self.check_draw_blocks(memory, &pass, &pipeline);
				self.check_draw_textures(memory, &mut pass, &pipeline);
			}
			let state = &pipeline.state;
			for (attachment_index, image) in pass.view.color_list.iter().enumerate() {
				if let (Some(image), true) = (image, state.color_attachment_mask & (1 << attachment_index) != 0) {
					self.note_image_written(memory, *image, true, false);
				}
			}
			let is_depth_written = state.depth.is_some_and(|(_, is_written)| is_written);
			let is_stencil_written = state.stencil.is_some_and(|stencil| stencil.write_mask != 0);
			if let (Some(image), true) = (pass.view.depth_stencil, is_depth_written || is_stencil_written) {
				self.note_image_written(memory, image, is_depth_written, is_stencil_written);
				self.note_depth_written(memory, &mut pass, NAME);
			}
		}
		memory.pass = Some(pass);
	}

	//==============================================================================
	/// 그리기가 읽는 정점과 색인 보기.
	//==============================================================================
	fn check_draw_vertices(&self, memory: &mut CheckMemory, pass: &PassMemory, pipeline: &PipelineDescriptor, vertex_input: VertexInputHandle, revision: u64, draw_call: &DrawCall) {
		const NAME: &str = "draw";
		let Some(record) = memory.vertex_input_table.get(&vertex_input).cloned() else {
			self.expect_alive(false, NAME, || memory.describe_vertex_input(vertex_input));
			return;
		};
		let resource = memory.describe_vertex_input(vertex_input);
		let program_name = memory.describe_program(pipeline.program);
		self.expect(record.revision == revision, NAME, || (resource.clone(), "고른 뒤에 고친 정점 묶음을 다시 고르지 않았다.", String::new()));
		let vertex_layout = self.inner.read_vertex_layout(vertex_input);
		self.expect(pipeline.vertex_layout == vertex_layout, NAME, || (resource.clone(), "파이프라인의 정점 꼴이 고른 정점 묶음과 다르다.", format!("{}: 파이프라인 {}, 묶음 {}", program_name, pipeline.vertex_layout, vertex_layout)));

		// 색인. (정점의 끝은 가장 큰 색인이다)
		let mut vertex_end = Some(draw_call.first as usize + draw_call.count as usize);
		if draw_call.is_indexed {
			vertex_end = None;
			if self.expect(record.index.is_some(), NAME, || (resource.clone(), "색인으로 그리는데 정점 묶음에 색인 버퍼가 없다.", program_name.clone())) {
				let (held, format) = record.index.expect("바로 앞에서 보았다");
				let index_byte_count = read_index_byte_count(format);
				self.check_buffer_read(memory, held.serial, held.buffer, draw_call.first as usize * index_byte_count, draw_call.count as usize * index_byte_count, || format!("색인 {:?}, {}", format, program_name));
				let maximum_index = self.find_maximum_index(memory, held.buffer, format, draw_call);
				if let Some(maximum_index) = maximum_index {
					let restart_index = if format == IndexFormat::Uint16 { u32::from(u16::MAX) } else { u32::MAX };
					self.expect(pipeline.state.topology != Topology::TriangleStrip || maximum_index != restart_index, NAME, || (memory.describe_buffer(held.buffer), "이어진 삼각형의 색인에 끊는 번호가 있다. (Metal 은 늘 거기서 끊고 GL 은 끊지 않는다)", format!("{:?}", format)));
					vertex_end = Some(maximum_index as usize + 1);
				}
			}
		}

		// 속성.
		let Some(program_record) = memory.program_table.get(&pipeline.program) else {
			return;
		};
		let reads_vertex_index = program_record.reflection.as_ref().is_some_and(|reflection| reflection.features.reads_vertex_index);
		self.expect(!reads_vertex_index || draw_call.is_indexed || draw_call.first == 0, NAME, || (program_name.clone(), "정점 번호를 읽는 셰이더를 첫 정점이 0 이 아니게 그린다. (DirectX 12 는 0 부터 센다)", format!("첫 정점 {}", draw_call.first)));
		let Some(program_use) = &program_record.program_use else {
			return;
		};
		let attribute_list = program_use.attribute_list.clone();
		for (name, first_location, value_type) in attribute_list {
			for location in first_location..first_location + u32::from(value_type.column_count) {
				let is_integer = value_type.component != ShaderComponent::Float;
				let Some(attribute) = record.attribute_list.iter().find(|attribute| attribute.location == location) else {
					self.expect(pass.constant_attribute_set.contains(&location) || !memory.used_attribute_set.contains(&location), NAME, || (program_name.clone(), "앞선 패스에서 고른 고정 정점 속성을 이 패스에서 다시 고르지 않았다.", format!("'{}' 자리 {}, {}", name, location, resource)));
					self.expect(!is_integer, NAME, || (program_name.clone(), "정수로 읽는 속성을 고정 값으로 준다.", format!("'{}' 자리 {}", name, location)));
					continue;
				};
				self.expect((attribute.format == VertexFormat::Uint16x4) == is_integer, NAME, || (program_name.clone(), "속성의 형식과 셰이더의 타입이 정수와 실수로 갈린다.", format!("'{}' 자리 {} 의 {:?}, {}", name, location, attribute.format, resource)));
				let (Some(layout), Some(held)) = (record.layout_list.get(attribute.buffer_slot as usize), record.buffer_list.get(attribute.buffer_slot as usize)) else {
					continue;
				};
				let step_end = if layout.is_per_instance { Some(draw_call.instance_count as usize) } else { vertex_end };
				let step_start = if layout.is_per_instance || draw_call.is_indexed { 0 } else { draw_call.first as usize };
				if let Some(step_end) = step_end {
					let start = held.byte_offset + layout.stride as usize * step_start + attribute.offset as usize;
					let end = held.byte_offset + layout.stride as usize * (step_end - 1) + (attribute.offset + attribute.format.read_byte_count()) as usize;
					self.check_buffer_read(memory, held.serial, held.buffer, start, end - start, || format!("속성 '{}', {}", name, program_name));
				}
			}
		}
	}

	//==============================================================================
	/// 그리기가 읽는 유니폼 블록 보기.
	//==============================================================================
	fn check_draw_blocks(&self, memory: &mut CheckMemory, pass: &PassMemory, pipeline: &PipelineDescriptor) {
		const NAME: &str = "draw";
		let Some(record) = memory.program_table.get(&pipeline.program) else {
			return;
		};
		let Some(reflection) = &record.reflection else {
			return;
		};
		let program_name = memory.describe_program(pipeline.program);
		let block_list: Vec<(String, u32, usize)> = reflection.blocks.iter().map(|block| (block.name.clone(), record.block_binding_table.get(&block.name).copied().unwrap_or(0), block.byte_count as usize)).collect();
		for (name, block_binding, block_byte_count) in block_list {
			let choice = pass.block_table.get(&block_binding).copied();
			if !self.expect(choice.is_some(), NAME, || (program_name.clone(), "셰이더가 읽는 유니폼 블록의 버퍼를 이 패스에서 고르지 않았다.", format!("'{}' 번호 {}", name, block_binding))) {
				continue;
			}
			let choice = choice.expect("바로 앞에서 보았다");
			let buffer_byte_count = memory.buffer_table.get(&choice.buffer).map_or(0, |record| record.byte_count);
			let (byte_offset, byte_count) = choice.byte_range.unwrap_or((0, buffer_byte_count));
			let is_known = memory.buffer_table.get(&choice.buffer).is_some_and(|record| record.serial == choice.serial);
			self.expect(!is_known || byte_count >= block_byte_count, NAME, || (memory.describe_buffer(choice.buffer), "유니폼 블록보다 작은 구간을 골랐다.", format!("{} 의 '{}' 은 {} 바이트, 고른 것 {}", program_name, name, block_byte_count, byte_count)));
			self.check_buffer_read(memory, choice.serial, choice.buffer, byte_offset, byte_count.min(block_byte_count), || format!("유니폼 블록 '{}', {}", name, program_name));
		}
	}

	//==============================================================================
	/// 그리기가 읽는 텍스처 보기. (모양, 견주기, 성분, 거르기, 쓰임, 되먹임, 내용)
	//==============================================================================
	fn check_draw_textures(&self, memory: &mut CheckMemory, pass: &mut PassMemory, pipeline: &PipelineDescriptor) {
		const NAME: &str = "draw";
		let Some(program_record) = memory.program_table.get(&pipeline.program) else {
			return;
		};
		let Some(program_use) = &program_record.program_use else {
			return;
		};
		let program_name = memory.describe_program(pipeline.program);
		// 원소마다 (이름, 유닛, 선언).
		let sampler_list: Vec<(String, u32, TextureShape, ShaderComponent, bool)> = program_use.sampler_list.iter().flat_map(|sampler| (0..sampler.count).map(move |element| {
			let unit = program_record.unit_table.get(&(sampler.index, element)).copied().unwrap_or(0);
			(if sampler.count > 1 { format!("{}[{}]", sampler.name, element) } else { sampler.name.clone() }, unit, sampler.shape, sampler.component, sampler.is_compare)
		})).collect();
		for (name, unit, shape, component, is_compare) in sampler_list {
			let sampler_name = || format!("{} 의 '{}' 유닛 {}", program_name, name, unit);
			let choice = pass.unit_table.get(&unit).copied();
			let texture = choice.and_then(|choice| choice.texture);
			self.expect(choice.is_some() || !memory.used_unit_set.contains(&unit), NAME, || (program_name.clone(), "앞선 패스에서 고른 유닛을 이 패스에서 다시 고르지 않았다.", format!("'{}' 유닛 {}", name, unit)));
			let Some((texture, serial, sampler_revision)) = texture else {
				self.advise(false, NAME, || (program_name.clone(), "빈 유닛을 읽는다. (백엔드가 검정을 건다)", format!("'{}' 유닛 {}, {:?}{}", name, unit, shape, if is_compare { ", 깊이를 견준다" } else { "" })));
				continue;
			};
			let is_alive = memory.texture_table.get(&texture).is_some_and(|record| record.serial == serial);
			if !self.expect(is_alive, NAME, || (memory.describe_texture(texture), "그리기가 지운 텍스처를 읽는다.", sampler_name())) {
				continue;
			}
			pass.read_texture_set.insert(texture);
			let record = &memory.texture_table[&texture];
			let resource = memory.describe_texture(texture);
			let unit_sampler = choice.and_then(|choice| choice.sampler);
			self.expect(unit_sampler.is_none_or(|sampler| memory.sampler_table.contains_key(&sampler)), NAME, || (resource.clone(), "그리기가 지운 샘플러로 읽는다.", sampler_name()));
			self.expect(unit_sampler.is_some() || record.sampler_revision == sampler_revision, NAME, || (resource.clone(), "고른 뒤에 샘플러를 바꾼 텍스처를 다시 고르지 않았다.", sampler_name()));
			let sampler = unit_sampler.and_then(|sampler| memory.sampler_table.get(&sampler)).copied().unwrap_or(record.sampler);
			let format = record.format;
			if !self.expect(is_same_shape(record.shape, shape), NAME, || (resource.clone(), "텍스처의 꼴이 셰이더가 읽는 것과 다르다.", format!("{:?}, {}", record.shape, sampler_name()))) {
				continue;
			}
			self.expect(record.usage.is_sampled, NAME, || (resource.clone(), "셰이더가 읽는 쓰임(is_sampled)으로 짓지 않았다.", sampler_name()));
			self.expect(sampler.compare.is_some() == is_compare, NAME, || (resource.clone(), "깊이 견주기가 셰이더의 샘플러와 다르다.", format!("샘플러의 견주기 {:?}, {}", sampler.compare, sampler_name())));
			self.expect(format.is_integer() == (component != ShaderComponent::Float), NAME, || (resource.clone(), "텍스처의 형식과 셰이더의 샘플러가 정수와 실수로 갈린다.", format!("{:?}, {}", format, sampler_name())));

			// 읽는 단계. (밉맵을 읽지 않으면 처음 단계 하나다)
			let (level_count, usage_levels) = (record.level_count, record.sampler.level_range);
			let first_level = u32::from(usage_levels[0]).min(level_count - 1);
			let last_level = if sampler.mipmap == MipmapFilter::None { first_level } else { u32::from(usage_levels[1]).min(level_count - 1) };
			let is_all_written = record.content.main.is_all_written();
			let is_linear = sampler.is_magnify_linear || sampler.is_minify_linear || (sampler.mipmap == MipmapFilter::Linear && last_level > first_level);
			let support = self.read_support(memory, format);
			self.expect(!is_linear || if is_compare { support.is_compare_filtered } else { support.is_filtered }, NAME, || (resource.clone(), "거르지 못하는 형식을 선형으로 읽는다.", format!("{:?}, {}", format, sampler_name())));

			// 되먹임. (그리는 판에 붙은 장이 읽는 단계 안이면)
			let is_read = |image: &ImageKey| matches!(image, ImageKey::Attachment(RenderTargetAttachment::Texture(view), attached_serial) if view.texture == texture && *attached_serial == serial && (first_level..=last_level).contains(&view.level));
			self.expect(!pass.view.color_list.iter().flatten().any(is_read), NAME, || (resource.clone(), "그리는 색 판의 텍스처를 읽는다. (되먹임)", format!("{}, {}", memory.describe_target(pass.target), sampler_name())));
			if pass.view.depth_stencil.as_ref().is_some_and(is_read) {
				pass.is_depth_read = true;
				self.expect(!pass.is_depth_written, NAME, || (resource.clone(), "이 패스가 쓴 깊이 판의 텍스처를 읽는다. (되먹임)", format!("{}, {}", memory.describe_target(pass.target), sampler_name())));
			}

			// 내용.
			if !is_all_written {
				let record = &memory.texture_table[&texture];
				let missing = (first_level..=last_level).flat_map(|level| (0..record.read_layer_count(level)).map(move |layer| (level, layer))).find(|(level, layer)| !record.content.main.is_written(record.read_image_index(*level, *layer)));
				self.advise(missing.is_none(), NAME, || (resource, "쓴 적이 없는 텍스처를 읽는다.", format!("{:?} 단계와 층, {}", missing, sampler_name())));
			}
		}
	}
}

//==============================================================================
// 트레이트. (보고, 넘기고, 기억한다)
//==============================================================================
impl GraphicsDevice for CheckDevice {
	fn get_name(&self) -> &str {
		self.inner.get_name()
	}

	fn get_limits(&self) -> &DeviceLimits {
		self.inner.get_limits()
	}

	fn read_format_support(&self, format: TextureFormat) -> FormatSupport {
		self.inner.read_format_support(format)
	}

	fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureHandle, String> {
		let mut memory = self.borrow_memory();
		self.check_texture_descriptor(&mut memory, descriptor);
		let texture = self.inner.create_texture(descriptor)?;
		self.expect_new_handle(!memory.texture_table.contains_key(&texture), "create_texture", descriptor.label);
		let image_count = (0..descriptor.level_count).map(|level| read_layer_count(descriptor.shape, level)).sum::<u32>() as usize;
		let mut content = ImageContent::new(descriptor.format, image_count);
		if let Some(initial_data) = descriptor.initial_data {
			// 큐브는 면마다 한 장, 나머지는 단계마다 한 장이다.
			let filled_level_count = initial_data.image_list.len() as u32 / if descriptor.shape == TextureShape::Cube { 6 } else { 1 };
			let filled_image_count = (0..filled_level_count).map(|level| read_layer_count(descriptor.shape, level)).sum::<u32>() as usize;
			(0..filled_image_count).for_each(|image_index| content.write_all_aspects(image_index));
		}
		if descriptor.needs_clear() {
			// 장치가 비워 준다. (색 0, 깊이 1, 스텐실 0. generate_mipmap 이 채울 아래 단계는 약속에 들지 않는다)
			let cleared_level_count = if descriptor.usage.is_mipmap_generated && !descriptor.usage.is_render_target { 1 } else { descriptor.level_count };
			let cleared_image_count = (0..cleared_level_count).map(|level| read_layer_count(descriptor.shape, level)).sum::<u32>() as usize;
			(0..cleared_image_count.min(image_count)).for_each(|image_index| content.write_all_aspects(image_index));
		}
		let serial = memory.create_serial();
		memory.texture_table.insert(texture, TextureMemory { serial, label: String::from(descriptor.label), shape: descriptor.shape, format: descriptor.format, size: descriptor.size, level_count: descriptor.level_count.max(1), usage: descriptor.usage, sampler: descriptor.sampler, sampler_revision: 0, content });
		Ok(texture)
	}

	fn write_texture(&self, texture: TextureHandle, region: &TextureRegion, format: TextureFormat, bytes: &[u8], row_byte_count: usize) {
		const NAME: &str = "write_texture";
		let mut memory = self.borrow_memory();
		if self.expect_alive(memory.texture_table.contains_key(&texture), NAME, || memory.describe_texture(texture)) {
			self.check_region(&memory, NAME, texture, region);
			let texture_format = memory.texture_table[&texture].format;
			self.expect(is_upload_format_accepted(texture_format, format), NAME, || (memory.describe_texture(texture), "바이트의 형식을 이 텍스처에 올리지 못한다.", format!("{:?} 에 {:?}", texture_format, format)));
			let packed_row_byte_count = format.compute_row_byte_count(region.size[0]);
			let row_count = format.compute_row_count(region.size[1]);
			self.expect(row_byte_count >= packed_row_byte_count, NAME, || (memory.describe_texture(texture), "행의 바이트가 네모의 가로보다 작다.", format!("{}, 가로 {} 에 {}", row_byte_count, region.size[0], packed_row_byte_count)));
			let byte_count = if row_count == 0 { 0 } else { row_byte_count * (row_count - 1) + packed_row_byte_count };
			self.expect(bytes.len() >= byte_count, NAME, || (memory.describe_texture(texture), "바이트가 네모보다 모자란다.", format!("{} 바이트, 받은 것 {}", byte_count, bytes.len())));
			self.expect(memory.pass.as_ref().is_none_or(|pass| !pass.read_texture_set.contains(&texture)), NAME, || (memory.describe_texture(texture), "연 패스의 그리기가 이미 읽은 텍스처에 쓴다.", String::new()));
			self.expect(!memory.is_attached_to_open_pass(|attachment| matches!(attachment, RenderTargetAttachment::Texture(view) if view.texture == texture)), NAME, || (memory.describe_texture(texture), "연 패스가 그리는 판의 텍스처에 쓴다.", String::new()));
			let record = memory.texture_table.get_mut(&texture).expect("바로 앞에서 보았다");
			let image_index = record.read_image_index(region.level.min(record.level_count), region.layer);
			record.content.write_all_aspects(image_index);
		}
		self.inner.write_texture(texture, region, format, bytes, row_byte_count);
	}

	fn set_texture_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor) {
		const NAME: &str = "set_texture_sampler";
		let mut memory = self.borrow_memory();
		if self.expect_alive(memory.texture_table.contains_key(&texture), NAME, || memory.describe_texture(texture)) {
			self.check_sampler_levels(NAME, || memory.describe_texture(texture), sampler, memory.texture_table[&texture].level_count);
			let record = memory.texture_table.get_mut(&texture).expect("바로 앞에서 보았다");
			record.sampler = *sampler;
			record.sampler_revision += 1;
		}
		self.inner.set_texture_sampler(texture, sampler);
	}

	fn generate_mipmap(&self, texture: TextureHandle) {
		const NAME: &str = "generate_mipmap";
		let mut memory = self.borrow_memory();
		self.expect_command(&memory, NAME);
		if self.expect_alive(memory.texture_table.contains_key(&texture), NAME, || memory.describe_texture(texture)) {
			let (format, shape, level_count) = memory.texture_table.get(&texture).map(|record| (record.format, record.shape, record.level_count)).expect("바로 앞에서 보았다");
			let support = self.read_support(&mut memory, format);
			self.expect(level_count > 1, NAME, || (memory.describe_texture(texture), "밉 단계가 하나인 텍스처다.", String::new()));
			self.expect(!matches!(format, TextureFormat::Compressed(_, _)) && !format.is_depth() && support.is_filtered && support.is_render_target, NAME, || (memory.describe_texture(texture), "밉맵을 지을 수 없는 형식이다. (선형으로 거르고 그릴 수 있어야 한다)", format!("{:?}", format)));
			let record = &memory.texture_table[&texture];
			let is_source_written = (0..read_layer_count(shape, 0)).all(|layer| record.content.main.is_written(layer as usize));
			self.advise(is_source_written, NAME, || (memory.describe_texture(texture), "쓴 적이 없는 0 단계로 밉맵을 짓는다.", String::new()));
			let record = memory.texture_table.get_mut(&texture).expect("바로 앞에서 보았다");
			let image_count = record.read_image_index(level_count, 0);
			(read_layer_count(shape, 0) as usize..image_count).for_each(|image_index| record.content.main.set(image_index, true));
		}
		self.inner.generate_mipmap(texture);
	}

	fn delete_texture(&self, texture: TextureHandle) {
		const NAME: &str = "delete_texture";
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.texture_table.contains_key(&texture), NAME, || memory.describe_texture(texture));
		self.expect(!memory.is_attached_to_open_pass(|attachment| matches!(attachment, RenderTargetAttachment::Texture(view) if view.texture == texture)), NAME, || (memory.describe_texture(texture), "연 패스가 그리는 판에 붙은 것을 지운다.", String::new()));
		memory.texture_table.remove(&texture);
		if let Some(pass) = &mut memory.pass {
			// 장치가 같은 번호를 새 텍스처에 줄 수 있다.
			pass.read_texture_set.remove(&texture);
		}
		self.inner.delete_texture(texture);
	}

	fn create_sampler(&self, sampler: &SamplerDescriptor) -> Result<SamplerHandle, String> {
		let handle = self.inner.create_sampler(sampler)?;
		let previous = self.borrow_memory().sampler_table.insert(handle, *sampler);
		self.expect_new_handle(previous.is_none(), "create_sampler", "샘플러");
		Ok(handle)
	}

	fn delete_sampler(&self, sampler: SamplerHandle) {
		let is_alive = self.borrow_memory().sampler_table.remove(&sampler).is_some();
		self.expect_alive(is_alive, "delete_sampler", || format!("샘플러 {:?}", sampler));
		self.inner.delete_sampler(sampler);
	}

	fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferHandle, String> {
		const NAME: &str = "create_buffer";
		self.expect(descriptor.initial_bytes.is_none_or(|bytes| bytes.len() == descriptor.byte_count), NAME, || (format!("버퍼 '{}'", descriptor.label), "처음 바이트의 길이가 버퍼의 크기와 다르다.", format!("{} 와 {}", descriptor.initial_bytes.map_or(0, |bytes| bytes.len()), descriptor.byte_count)));
		let buffer = self.inner.create_buffer(descriptor)?;
		let mut memory = self.borrow_memory();
		self.expect_new_handle(!memory.buffer_table.contains_key(&buffer), NAME, descriptor.label);
		let serial = memory.create_serial();
		let mut written = ByteRangeSet::default();
		written.add(0, descriptor.initial_bytes.map_or(0, |bytes| bytes.len()));
		let index_bytes = match (descriptor.kind, descriptor.initial_bytes) {
			(BufferKind::Index, Some(bytes)) => bytes.to_vec(),
			(BufferKind::Index, None) => vec![0; descriptor.byte_count],
			_ => Vec::new(),
		};
		memory.buffer_table.insert(buffer, BufferMemory { serial, label: String::from(descriptor.label), kind: descriptor.kind, update: descriptor.update, byte_count: descriptor.byte_count, written, index_bytes, maximum_index_table: HashMap::new(), read_range_list: Vec::new() });
		Ok(buffer)
	}

	fn write_buffer(&self, buffer: BufferHandle, byte_offset: usize, bytes: &[u8], is_rest_discarded: bool) {
		const NAME: &str = "write_buffer";
		let mut memory = self.borrow_memory();
		if self.expect_alive(memory.buffer_table.contains_key(&buffer), NAME, || memory.describe_buffer(buffer)) {
			let record = &memory.buffer_table[&buffer];
			let byte_end = byte_offset + bytes.len();
			self.expect(!is_rest_discarded || byte_offset == 0, NAME, || (memory.describe_buffer(buffer), "나머지를 버리는 쓰기의 시작 자리가 0 이 아니다.", format!("{}", byte_offset)));
			self.expect(is_rest_discarded || byte_end <= record.byte_count, NAME, || (memory.describe_buffer(buffer), "버퍼 밖에 쓴다.", format!("{} 부터 {} 바이트, 버퍼 {}", byte_offset, bytes.len(), record.byte_count)));
			let frame_number = memory.frame_number;
			let is_in_use = record.update == BufferUpdate::Cycled && !is_rest_discarded && record.read_range_list.iter().any(|(start, end, read_frame)| *start < byte_end && byte_offset < *end && read_frame + CYCLED_FRAME_COUNT > frame_number);
			self.advise(!is_in_use, NAME, || (memory.describe_buffer(buffer), "돌려 쓰는 버퍼(BufferUpdate::Cycled)의, 아직 도는 프레임이 읽을 수 있는 자리에 쓴다.", format!("{} 부터 {} 바이트, {} 프레임 안에 읽었다", byte_offset, bytes.len(), CYCLED_FRAME_COUNT)));
			let record = memory.buffer_table.get_mut(&buffer).expect("바로 앞에서 보았다");
			if is_rest_discarded {
				record.byte_count = bytes.len();
				record.written = ByteRangeSet::default();
				record.read_range_list.clear();
			}
			record.written.add(byte_offset, byte_end);
			if record.kind == BufferKind::Index {
				record.maximum_index_table.clear();
				if is_rest_discarded {
					record.index_bytes = bytes.to_vec();
				}
				else if let Some(target_bytes) = record.index_bytes.get_mut(byte_offset..byte_end) {
					target_bytes.copy_from_slice(bytes);
				}
			}
		}
		self.inner.write_buffer(buffer, byte_offset, bytes, is_rest_discarded);
	}

	fn read_buffer(&self, buffer: BufferHandle) -> Vec<u8> {
		const NAME: &str = "read_buffer";
		let memory = self.borrow_memory();
		self.expect_command(&memory, NAME);
		self.expect_alive(memory.buffer_table.contains_key(&buffer), NAME, || memory.describe_buffer(buffer));
		let bytes = self.inner.read_buffer(buffer);
		if let Some(record) = memory.buffer_table.get(&buffer) {
			self.advise(record.written.covers(0, record.byte_count), NAME, || (memory.describe_buffer(buffer), "쓴 적이 없는 바이트를 읽는다.", String::new()));
			self.expect(bytes.len() == record.byte_count, NAME, || (memory.describe_buffer(buffer), "장치가 버퍼의 크기와 다른 길이를 주었다.", format!("{}, 버퍼 {}", bytes.len(), record.byte_count)));
		}
		bytes
	}

	fn delete_buffer(&self, buffer: BufferHandle) {
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.buffer_table.contains_key(&buffer), "delete_buffer", || memory.describe_buffer(buffer));
		memory.buffer_table.remove(&buffer);
		self.inner.delete_buffer(buffer);
	}

	fn create_vertex_input(&self, descriptor: &VertexInputDescriptor) -> Result<VertexInputHandle, String> {
		const NAME: &str = "create_vertex_input";
		let mut memory = self.borrow_memory();
		self.check_vertex_input_descriptor(&memory, NAME, descriptor);
		if let Some((buffer, _)) = descriptor.index {
			if self.expect_alive(memory.buffer_table.contains_key(&buffer), NAME, || memory.describe_buffer(buffer)) {
				self.check_buffer_kind(&memory, NAME, buffer, BufferKind::Index);
			}
		}
		let vertex_input = self.inner.create_vertex_input(descriptor)?;
		self.expect_new_handle(!memory.vertex_input_table.contains_key(&vertex_input), NAME, "정점 묶음");
		let hold = |buffer: BufferHandle, byte_offset: usize| HeldBuffer { buffer, serial: memory.buffer_table.get(&buffer).map_or(0, |record| record.serial), byte_offset };
		let record = VertexInputMemory { attribute_list: descriptor.attributes.to_vec(), layout_list: descriptor.layouts.to_vec(), buffer_list: descriptor.buffers.iter().map(|(buffer, byte_offset)| hold(*buffer, *byte_offset)).collect(), index: descriptor.index.map(|(buffer, format)| (hold(buffer, 0), format)), revision: 0 };
		memory.vertex_input_table.insert(vertex_input, record);
		Ok(vertex_input)
	}

	fn add_vertex_attributes(&self, vertex_input: VertexInputHandle, descriptor: &VertexInputDescriptor) {
		const NAME: &str = "add_vertex_attributes";
		let mut memory = self.borrow_memory();
		self.check_vertex_input_descriptor(&memory, NAME, descriptor);
		if self.expect_alive(memory.vertex_input_table.contains_key(&vertex_input), NAME, || memory.describe_vertex_input(vertex_input)) {
			let held_list: Vec<HeldBuffer> = descriptor.buffers.iter().map(|(buffer, byte_offset)| HeldBuffer { buffer: *buffer, serial: memory.buffer_table.get(buffer).map_or(0, |record| record.serial), byte_offset: *byte_offset }).collect();
			let record = memory.vertex_input_table.get_mut(&vertex_input).expect("바로 앞에서 보았다");
			let slot_count = record.layout_list.len() as u32;
			record.attribute_list.retain(|attribute| descriptor.attributes.iter().all(|added| added.location != attribute.location));
			record.attribute_list.extend(descriptor.attributes.iter().map(|attribute| VertexAttribute { buffer_slot: attribute.buffer_slot + slot_count, ..*attribute }));
			record.layout_list.extend_from_slice(descriptor.layouts);
			record.buffer_list.extend(held_list);
			record.revision += 1;
		}
		self.inner.add_vertex_attributes(vertex_input, descriptor);
	}

	fn set_vertex_buffer(&self, vertex_input: VertexInputHandle, buffer_slot: u32, buffer: BufferHandle, byte_offset: usize) {
		const NAME: &str = "set_vertex_buffer";
		let mut memory = self.borrow_memory();
		self.check_vertex_buffer(&memory, NAME, buffer, byte_offset);
		if self.expect_alive(memory.vertex_input_table.contains_key(&vertex_input), NAME, || memory.describe_vertex_input(vertex_input)) {
			let slot_count = memory.vertex_input_table[&vertex_input].buffer_list.len();
			self.expect((buffer_slot as usize) < slot_count, NAME, || (memory.describe_vertex_input(vertex_input), "없는 칸의 버퍼를 바꾼다.", format!("칸 {}, 있는 것 {} 개", buffer_slot, slot_count)));
			let serial = memory.buffer_table.get(&buffer).map_or(0, |record| record.serial);
			let record = memory.vertex_input_table.get_mut(&vertex_input).expect("바로 앞에서 보았다");
			if let Some(slot) = record.buffer_list.get_mut(buffer_slot as usize) {
				*slot = HeldBuffer { buffer, serial, byte_offset };
			}
			record.revision += 1;
		}
		self.inner.set_vertex_buffer(vertex_input, buffer_slot, buffer, byte_offset);
	}

	fn set_index_buffer(&self, vertex_input: VertexInputHandle, index: Option<(BufferHandle, IndexFormat)>) {
		const NAME: &str = "set_index_buffer";
		let mut memory = self.borrow_memory();
		if let Some((buffer, _)) = index {
			if self.expect_alive(memory.buffer_table.contains_key(&buffer), NAME, || memory.describe_buffer(buffer)) {
				self.check_buffer_kind(&memory, NAME, buffer, BufferKind::Index);
			}
		}
		if self.expect_alive(memory.vertex_input_table.contains_key(&vertex_input), NAME, || memory.describe_vertex_input(vertex_input)) {
			let held = index.map(|(buffer, format)| (HeldBuffer { buffer, serial: memory.buffer_table.get(&buffer).map_or(0, |record| record.serial), byte_offset: 0 }, format));
			let record = memory.vertex_input_table.get_mut(&vertex_input).expect("바로 앞에서 보았다");
			record.index = held;
			record.revision += 1;
		}
		self.inner.set_index_buffer(vertex_input, index);
	}

	fn read_vertex_layout(&self, vertex_input: VertexInputHandle) -> u32 {
		const NAME: &str = "read_vertex_layout";
		let mut memory = self.borrow_memory();
		let layout_number = self.inner.read_vertex_layout(vertex_input);
		if self.expect_alive(memory.vertex_input_table.contains_key(&vertex_input), NAME, || memory.describe_vertex_input(vertex_input)) {
			let record = &memory.vertex_input_table[&vertex_input];
			let mut attribute_list = record.attribute_list.clone();
			attribute_list.sort_by_key(|attribute| attribute.location);
			let layout = (attribute_list, record.layout_list.clone());
			let known_number = memory.layout_table.iter().find(|(_, known_layout)| **known_layout == layout).map(|(number, _)| *number);
			let is_right = layout_number != 0 && known_number.map_or(!memory.layout_table.contains_key(&layout_number), |known_number| known_number == layout_number);
			self.expect(is_right, NAME, || (memory.describe_vertex_input(vertex_input), "장치가 준 정점 꼴의 번호가 틀렸다. (0 이거나, 같은 꼴에 다른 번호이거나, 다른 꼴에 같은 번호)", format!("{}, 앞서 준 것 {:?}", layout_number, known_number)));
			memory.layout_table.insert(layout_number, layout);
		}
		layout_number
	}

	fn delete_vertex_input(&self, vertex_input: VertexInputHandle) {
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.vertex_input_table.contains_key(&vertex_input), "delete_vertex_input", || memory.describe_vertex_input(vertex_input));
		memory.vertex_input_table.remove(&vertex_input);
		self.inner.delete_vertex_input(vertex_input);
	}

	fn create_surface(&self, descriptor: &SurfaceDescriptor) -> Result<SurfaceHandle, String> {
		const NAME: &str = "create_surface";
		let mut memory = self.borrow_memory();
		let resource = || format!("표면 '{}'", descriptor.label);
		let [width, height] = descriptor.size;
		let maximum_size = self.inner.get_limits().maximum_texture_size;
		self.expect(width > 0 && height > 0 && width.max(height) <= maximum_size, NAME, || (resource(), "크기가 0 이거나 장치의 한도를 넘는다.", format!("{} x {}, 한도 {}", width, height, maximum_size)));
		let support = self.read_support(&mut memory, descriptor.format);
		self.expect(support.is_render_target, NAME, || (resource(), "장치가 판으로 받지 않는 형식이다.", format!("{:?}", descriptor.format)));
		self.expect(descriptor.sample_count == 1 || support.sample_counts.contains(&descriptor.sample_count), NAME, || (resource(), "장치가 받지 않는 표본 수다.", format!("{:?} 에 {}, 받는 것 {:?}", descriptor.format, descriptor.sample_count, support.sample_counts)));
		let surface = self.inner.create_surface(descriptor)?;
		self.expect_new_handle(!memory.surface_table.contains_key(&surface), NAME, descriptor.label);
		let serial = memory.create_serial();
		let mut content = ImageContent::new(descriptor.format, 1);
		content.write_all_aspects(0);
		memory.surface_table.insert(surface, SurfaceMemory { serial, label: String::from(descriptor.label), format: descriptor.format, size: descriptor.size, sample_count: descriptor.sample_count, content });
		Ok(surface)
	}

	fn read_surface_sample_count(&self, surface: SurfaceHandle) -> u32 {
		const NAME: &str = "read_surface_sample_count";
		let memory = self.borrow_memory();
		let sample_count = self.inner.read_surface_sample_count(surface);
		if self.expect_alive(memory.surface_table.contains_key(&surface), NAME, || memory.describe_surface(surface)) {
			let requested_count = memory.surface_table[&surface].sample_count;
			self.expect(sample_count >= requested_count, NAME, || (memory.describe_surface(surface), "장치가 청한 것보다 적은 표본으로 지었다.", format!("{}, 청한 것 {}", sample_count, requested_count)));
		}
		sample_count
	}

	fn delete_surface(&self, surface: SurfaceHandle) {
		const NAME: &str = "delete_surface";
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.surface_table.contains_key(&surface), NAME, || memory.describe_surface(surface));
		self.expect(!memory.is_attached_to_open_pass(|attachment| *attachment == RenderTargetAttachment::Surface(surface)), NAME, || (memory.describe_surface(surface), "연 패스가 그리는 판에 붙은 것을 지운다.", String::new()));
		memory.surface_table.remove(&surface);
		self.inner.delete_surface(surface);
	}

	fn create_render_target(&self, descriptor: &RenderTargetDescriptor) -> Result<RenderTargetHandle, String> {
		const NAME: &str = "create_render_target";
		let mut memory = self.borrow_memory();
		let maximum_color_count = self.inner.get_limits().maximum_color_attachments as usize;
		self.expect(descriptor.colors.len() <= maximum_color_count, NAME, || (format!("판 '{}'", descriptor.label), "색 판이 장치의 한도보다 많다.", format!("{}, 한도 {}", descriptor.colors.len(), maximum_color_count)));
		self.expect(!descriptor.colors.is_empty() || descriptor.depth_stencil.is_some(), NAME, || (format!("판 '{}'", descriptor.label), "붙일 것이 없는 판을 짓는다.", String::new()));
		let color_list: Vec<Option<(ImageKey, ImageForm)>> = descriptor.colors.iter().map(|color| color.as_ref().and_then(|color| self.check_attachment(&mut memory, NAME, descriptor.label, color, true))).collect();
		let depth_stencil = descriptor.depth_stencil.as_ref().and_then(|depth_stencil| self.check_attachment(&mut memory, NAME, descriptor.label, depth_stencil, false));
		let form_list: Vec<ImageForm> = color_list.iter().chain([&depth_stencil]).flatten().map(|(_, form)| *form).collect();
		self.check_same_forms(NAME, descriptor.label, &form_list);
		if let Some(resolve_source) = descriptor.resolve_source {
			self.expect_alive(memory.target_table.contains_key(&resolve_source), NAME, || memory.describe_target(Some(resolve_source)));
		}
		let render_target = self.inner.create_render_target(descriptor)?;
		self.expect_new_handle(!memory.target_table.contains_key(&render_target), NAME, descriptor.label);
		memory.target_table.insert(render_target, TargetMemory { label: String::from(descriptor.label), color_list: color_list.into_iter().map(|color| color.map(|(image, _)| image)).collect(), depth_stencil: depth_stencil.map(|(image, _)| image) });
		Ok(render_target)
	}

	fn check_render_target(&self, render_target: RenderTargetHandle) -> Result<(), String> {
		let memory = self.borrow_memory();
		self.expect_alive(memory.target_table.contains_key(&render_target), "check_render_target", || memory.describe_target(Some(render_target)));
		self.inner.check_render_target(render_target)
	}

	fn set_render_target_view(&self, render_target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		const NAME: &str = "set_render_target_view";
		let mut memory = self.borrow_memory();
		self.expect(memory.pass.as_ref().is_none_or(|pass| pass.target != Some(render_target)), NAME, || (memory.describe_target(Some(render_target)), "연 패스가 그리는 판에 붙은 것을 바꾼다.", String::new()));
		if self.expect_alive(memory.target_table.contains_key(&render_target), NAME, || memory.describe_target(Some(render_target))) {
			let target = memory.target_table[&render_target].clone();
			let maximum_color_count = self.inner.get_limits().maximum_color_attachments as usize;
			self.expect(attachment_index < maximum_color_count, NAME, || (memory.describe_target(Some(render_target)), "색 판이 장치의 한도보다 많다.", format!("색 판 {}, 한도 {}", attachment_index, maximum_color_count)));
			let attached = view.and_then(|view| self.check_attachment(&mut memory, NAME, &target.label, &RenderTargetAttachment::Texture(*view), true));
			// 다른 자리에 붙은 것과 크기가 같아야 한다.
			let other_list = target.color_list.iter().enumerate().filter(|(index, _)| *index != attachment_index).map(|(_, image)| image).chain([&target.depth_stencil]).flatten();
			let form_list: Vec<ImageForm> = attached.iter().map(|(_, form)| *form).chain(other_list.filter_map(|image| memory.find_image_form(*image))).collect();
			if attached.is_some() {
				self.check_same_forms(NAME, &target.label, &form_list);
			}
			let color_list = &mut memory.target_table.get_mut(&render_target).expect("바로 앞에서 보았다").color_list;
			if color_list.len() <= attachment_index {
				color_list.resize(attachment_index + 1, None);
			}
			color_list[attachment_index] = attached.map(|(image, _)| image);
		}
		self.inner.set_render_target_view(render_target, attachment_index, view);
	}

	fn read_target_signature(&self, render_target: Option<RenderTargetHandle>) -> TargetSignature {
		const NAME: &str = "read_target_signature";
		let memory = self.borrow_memory();
		let signature = self.inner.read_target_signature(render_target);
		if let Some(render_target) = render_target {
			if self.expect_alive(memory.target_table.contains_key(&render_target), NAME, || memory.describe_target(Some(render_target))) {
				let target = &memory.target_table[&render_target];
				// 붙은 것을 지운 자리는 견주지 않는다. (그리면 그때 걸린다)
				let is_same = |format: Option<TextureFormat>, image: Option<ImageKey>| match image {
					None => format.is_none(),
					Some(image) => memory.find_image_form(image).is_none_or(|form| format == Some(form.format)),
				};
				let is_right = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).all(|index| is_same(signature.colors[index], target.color_list.get(index).copied().flatten())) && is_same(signature.depth_stencil, target.depth_stencil) && signature.sample_count >= 1;
				self.expect(is_right, NAME, || (memory.describe_target(Some(render_target)), "장치가 답한 판의 꼴이 붙인 것과 다르다.", format!("{:?}", signature)));
			}
		}
		signature
	}

	fn delete_render_target(&self, render_target: RenderTargetHandle) {
		const NAME: &str = "delete_render_target";
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.target_table.contains_key(&render_target), NAME, || memory.describe_target(Some(render_target)));
		self.expect(memory.pass.as_ref().is_none_or(|pass| pass.target != Some(render_target)), NAME, || (memory.describe_target(Some(render_target)), "연 패스가 그리는 판을 지운다.", String::new()));
		memory.target_table.remove(&render_target);
		self.inner.delete_render_target(render_target);
	}

	fn create_program(&self, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
		const NAME: &str = "create_program";
		let hash_text = write_pair_file_name(&read_sha256(descriptor.vertex_source.as_bytes()), &read_sha256(descriptor.fragment_source.as_bytes()));
		let resource = || format!("프로그램 '{}' ({})", descriptor.label, hash_text);
		let maximum_location = self.inner.get_limits().maximum_vertex_attributes;
		for (index, (name, location)) in descriptor.attribute_locations.iter().enumerate() {
			self.expect(*location < maximum_location, NAME, || (resource(), "속성 자리가 장치의 한도를 넘는다.", format!("'{}' 자리 {}, 한도 {}", name, location, maximum_location)));
			self.expect(descriptor.attribute_locations[..index].iter().all(|(previous_name, previous_location)| previous_name != name || previous_location == location), NAME, || (resource(), "한 속성에 자리를 둘 준다.", format!("'{}'", name)));
		}
		let program = self.inner.create_program(descriptor)?;
		let mut memory = self.borrow_memory();
		self.expect_new_handle(!memory.program_table.contains_key(&program), NAME, descriptor.label);
		let reflection = shadertext::read_reflection(descriptor.vertex_source, descriptor.fragment_source);
		if let Err(error) = &reflection {
			self.note(false, NAME, (resource(), "글의 선언을 읽지 못해 셰이더에 기대는 검사를 넘어간다.", error.clone()));
		}
		let block_binding_table = descriptor.uniform_blocks.iter().map(|(name, block_binding)| (String::from(*name), *block_binding)).collect();
		memory.program_table.insert(program, ProgramMemory { label: String::from(descriptor.label), hash_text, is_pending: descriptor.is_deferred, reflection: reflection.ok(), block_binding_table, location_table: HashMap::new(), unit_table: HashMap::new(), program_use: None });
		Ok(program)
	}

	fn is_program_built(&self, program: ProgramHandle) -> bool {
		let memory = self.borrow_memory();
		self.expect_alive(memory.program_table.contains_key(&program), "is_program_built", || memory.describe_program(program));
		self.inner.is_program_built(program)
	}

	fn finish_program(&self, program: ProgramHandle) -> Result<(), String> {
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.program_table.contains_key(&program), "finish_program", || memory.describe_program(program));
		let result = self.inner.finish_program(program);
		match &result {
			Ok(()) => {
				if let Some(record) = memory.program_table.get_mut(&program) {
					record.is_pending = false;
				}
			}
			Err(_) => {
				// 짓지 못한 프로그램은 장치가 지웠다.
				memory.program_table.remove(&program);
			}
		}
		result
	}

	fn set_program_uniform_block(&self, program: ProgramHandle, block_name: &str, block_binding: u32) {
		let mut memory = self.borrow_memory();
		if self.check_program(&memory, "set_program_uniform_block", program) {
			memory.program_table.get_mut(&program).expect("바로 앞에서 보았다").block_binding_table.insert(String::from(block_name), block_binding);
		}
		self.inner.set_program_uniform_block(program, block_name, block_binding);
	}

	fn find_attribute(&self, program: ProgramHandle, name: &str) -> Option<u32> {
		self.check_program(&self.borrow_memory(), "find_attribute", program);
		self.inner.find_attribute(program, name)
	}

	fn list_integer_attributes(&self, program: ProgramHandle) -> Vec<String> {
		self.check_program(&self.borrow_memory(), "list_integer_attributes", program);
		self.inner.list_integer_attributes(program)
	}

	fn list_samplers(&self, program: ProgramHandle) -> Vec<ProgramSampler> {
		self.check_program(&self.borrow_memory(), "list_samplers", program);
		self.inner.list_samplers(program)
	}

	fn find_uniform(&self, program: ProgramHandle, name: &str) -> Option<GlUniformLocation> {
		let mut memory = self.borrow_memory();
		self.check_program(&memory, "find_uniform", program);
		let location = self.inner.find_uniform(program, name)?;
		if let Some(record) = memory.program_table.get_mut(&program) {
			let declared = record.reflection.as_ref().map(|reflection| reflection.find_uniform(name));
			if self.expect(declared != Some(None), "find_uniform", || (format!("프로그램 '{}' ({})", record.label, record.hash_text), "장치가 답한 유니폼이 글에 없다.", format!("'{}'", name))) {
				if let Some(declared) = declared.flatten() {
					record.location_table.insert(location.0, declared);
				}
			}
		}
		Some(location)
	}

	fn write_uniform(&self, program: ProgramHandle, location: &GlUniformLocation, value: UniformValue) {
		let mut memory = self.borrow_memory();
		if self.check_program(&memory, "write_uniform", program) {
			self.check_uniform_value(&mut memory, program, location, value);
		}
		self.inner.write_uniform(program, location, value);
	}

	fn delete_program(&self, program: ProgramHandle) {
		let mut memory = self.borrow_memory();
		self.expect_alive(memory.program_table.contains_key(&program), "delete_program", || memory.describe_program(program));
		memory.program_table.remove(&program);
		self.inner.delete_program(program);
	}

	fn prepare_pipeline(&self, descriptor: &PipelineDescriptor) {
		let memory = self.borrow_memory();
		self.expect_no_pass(&memory, "prepare_pipeline");
		self.expect_alive(memory.program_table.contains_key(&descriptor.program), "prepare_pipeline", || memory.describe_program(descriptor.program));
		self.inner.prepare_pipeline(descriptor);
	}

	fn begin_frame(&self, screen_size: [u32; 2]) -> Result<(), DeviceError> {
		const NAME: &str = "begin_frame";
		self.expect(!self.borrow_memory().is_frame_open, NAME, || (String::from("프레임"), "앞 프레임을 닫지 않고 연다.", String::new()));
		self.expect(!screen_size.contains(&0), NAME, || (String::from("프레임"), "화면의 크기가 0 이다.", format!("{:?}", screen_size)));
		self.inner.begin_frame(screen_size)?;
		let mut memory = self.borrow_memory();
		memory.is_frame_open = true;
		memory.frame_number += 1;
		memory.screen_size = screen_size;
		// 화면의 꼴은 장치가 다시 지었을 수 있고, 내용은 앞 프레임의 것이 남지 않는다. (처음 쓸 때 둘 다 새로 적는다)
		memory.screen_signature = None;
		Ok(())
	}

	fn end_frame(&self) -> Result<(), DeviceError> {
		const NAME: &str = "end_frame";
		let mut memory = self.borrow_memory();
		self.expect_no_pass(&memory, NAME);
		self.expect(memory.is_frame_open, NAME, || (String::from("프레임"), "열지 않은 프레임을 닫는다.", String::new()));
		memory.is_frame_open = false;
		memory.pass = None;
		self.inner.end_frame()
	}

	fn lose_device(&self) -> bool {
		self.inner.lose_device()
	}

	fn flush(&self) {
		self.expect_no_pass(&self.borrow_memory(), "flush");
		self.inner.flush();
	}

	fn begin_pass(&self, descriptor: &PassDescriptor) {
		self.open_pass(&mut self.borrow_memory(), descriptor);
		self.inner.begin_pass(descriptor);
	}

	fn end_pass(&self) {
		let mut memory = self.borrow_memory();
		self.expect(memory.pass.is_some(), "end_pass", || (String::from("패스"), "연 패스가 없다.", String::new()));
		self.finish_pass(&mut memory);
		self.inner.end_pass();
	}

	fn set_pipeline(&self, descriptor: &PipelineDescriptor) -> Result<(), String> {
		let mut memory = self.borrow_memory();
		self.check_pipeline(&mut memory, descriptor);
		self.edit_pass(&mut memory, "set_pipeline", |pass| pass.pipeline = None);
		self.inner.set_pipeline(descriptor)?;
		// 맡긴 채인 프로그램은 장치가 여기서 끝낸다.
		if let Some(record) = memory.program_table.get_mut(&descriptor.program) {
			record.is_pending = false;
		}
		if let Some(pass) = &mut memory.pass {
			pass.pipeline = Some(*descriptor);
		}
		Ok(())
	}

	fn set_vertex_input(&self, vertex_input: Option<VertexInputHandle>) {
		const NAME: &str = "set_vertex_input";
		let mut memory = self.borrow_memory();
		if let Some(vertex_input) = vertex_input {
			self.expect_alive(memory.vertex_input_table.contains_key(&vertex_input), NAME, || memory.describe_vertex_input(vertex_input));
		}
		let choice = vertex_input.map(|vertex_input| (vertex_input, memory.vertex_input_table.get(&vertex_input).map_or(0, |record| record.revision)));
		self.edit_pass(&mut memory, NAME, |pass| pass.vertex_input = choice);
		self.inner.set_vertex_input(vertex_input);
	}

	fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		const NAME: &str = "set_constant_attribute";
		let maximum_location = self.inner.get_limits().maximum_vertex_attributes;
		self.expect(location < maximum_location, NAME, || (String::from("고정 속성"), "속성 자리가 장치의 한도를 넘는다.", format!("자리 {}, 한도 {}", location, maximum_location)));
		self.edit_pass(&mut self.borrow_memory(), NAME, |pass| {
			pass.constant_attribute_set.insert(location);
		});
		self.inner.set_constant_attribute(location, value);
	}

	fn set_texture(&self, texture_unit: u32, texture: Option<TextureHandle>, sampler: Option<SamplerHandle>) {
		const NAME: &str = "set_texture";
		let mut memory = self.borrow_memory();
		let maximum_unit = self.inner.get_limits().maximum_texture_units;
		self.expect(texture_unit < maximum_unit, NAME, || (format!("유닛 {}", texture_unit), "텍스처 유닛이 장치의 한도를 넘는다.", format!("한도 {}", maximum_unit)));
		if let Some(texture) = texture {
			self.expect_alive(memory.texture_table.contains_key(&texture), NAME, || memory.describe_texture(texture));
		}
		if let Some(sampler) = sampler {
			self.expect_alive(memory.sampler_table.contains_key(&sampler), NAME, || format!("샘플러 {:?}", sampler));
		}
		let choice = UnitChoice { texture: texture.map(|texture| memory.texture_table.get(&texture).map_or((texture, 0, 0), |record| (texture, record.serial, record.sampler_revision))), sampler };
		self.edit_pass(&mut memory, NAME, |pass| {
			pass.unit_table.insert(texture_unit, choice);
		});
		self.inner.set_texture(texture_unit, texture, sampler);
	}

	fn set_uniform_buffer(&self, block_binding: u32, buffer: BufferHandle, byte_range: Option<(usize, usize)>) {
		const NAME: &str = "set_uniform_buffer";
		let mut memory = self.borrow_memory();
		if self.expect_alive(memory.buffer_table.contains_key(&buffer), NAME, || memory.describe_buffer(buffer)) {
			self.check_buffer_kind(&memory, NAME, buffer, BufferKind::Uniform);
			let limits = self.inner.get_limits();
			let buffer_byte_count = memory.buffer_table[&buffer].byte_count;
			if let Some((byte_offset, byte_count)) = byte_range {
				self.expect(byte_offset.is_multiple_of(limits.uniform_offset_alignment.max(1) as usize), NAME, || (memory.describe_buffer(buffer), "유니폼 버퍼의 시작 자리가 장치의 맞춤에 맞지 않는다.", format!("{}, 맞춤 {}", byte_offset, limits.uniform_offset_alignment)));
				self.expect(byte_count > 0 && byte_offset + byte_count <= buffer_byte_count, NAME, || (memory.describe_buffer(buffer), "고른 구간이 비었거나 버퍼 밖으로 나간다.", format!("{} 부터 {} 바이트, 버퍼 {}", byte_offset, byte_count, buffer_byte_count)));
			}
		}
		let serial = memory.buffer_table.get(&buffer).map_or(0, |record| record.serial);
		self.edit_pass(&mut memory, NAME, |pass| {
			pass.block_table.insert(block_binding, BlockChoice { buffer, serial, byte_range });
		});
		self.inner.set_uniform_buffer(block_binding, buffer, byte_range);
	}

	fn set_viewport(&self, rect: [i32; 4]) {
		const NAME: &str = "set_viewport";
		let maximum_size = self.inner.get_limits().maximum_viewport_size;
		self.expect(rect[2] >= 0 && rect[3] >= 0 && rect[2] as u32 <= maximum_size[0] && rect[3] as u32 <= maximum_size[1], NAME, || (String::from("뷰포트"), "크기가 0 보다 작거나 장치의 한도를 넘는다.", format!("{:?}, 한도 {:?}", rect, maximum_size)));
		self.edit_pass(&mut self.borrow_memory(), NAME, |pass| pass.has_viewport = true);
		self.inner.set_viewport(rect);
	}

	fn set_scissor(&self, rect: Option<[i32; 4]>) {
		const NAME: &str = "set_scissor";
		self.expect(rect.is_none_or(|rect| rect[2] >= 0 && rect[3] >= 0), NAME, || (String::from("가위"), "크기가 0 보다 작다.", format!("{:?}", rect)));
		self.edit_pass(&mut self.borrow_memory(), NAME, |_| {
		});
		self.inner.set_scissor(rect);
	}

	fn set_stencil_reference(&self, reference: u8) {
		self.edit_pass(&mut self.borrow_memory(), "set_stencil_reference", |_| {
		});
		self.inner.set_stencil_reference(reference);
	}

	fn set_blend_color(&self, color: [f32; 4]) {
		self.edit_pass(&mut self.borrow_memory(), "set_blend_color", |_| {
		});
		self.inner.set_blend_color(color);
	}

	fn clear_rect(&self, rect: [i32; 4], colors: &[Option<[f32; 4]>], color_write: [bool; 4], depth: Option<f32>, stencil: Option<(u8, u8)>) {
		const NAME: &str = "clear_rect";
		let mut memory = self.borrow_memory();
		self.expect(rect[2] >= 0 && rect[3] >= 0, NAME, || (String::from("네모"), "크기가 0 보다 작다.", format!("{:?}", rect)));
		self.expect(depth.is_none_or(|depth| (0.0..=1.0).contains(&depth)), NAME, || (String::from("깊이"), "비우는 깊이가 0 ~ 1 밖이다.", format!("{:?}", depth)));
		if self.expect(memory.pass.is_some(), NAME, || (String::from("패스"), "연 패스가 없다.", String::new())) {
			let mut pass = memory.pass.take().expect("바로 앞에서 보았다");
			let cleared_list: Vec<usize> = (0..colors.len()).filter(|index| colors[*index].is_some()).collect();
			let has_stencil = pass.signature.depth_stencil.is_some_and(|format| format.has_stencil());
			let is_attached = cleared_list.iter().all(|index| pass.view.color_list.get(*index).copied().flatten().is_some()) && (depth.is_none() || pass.view.depth_stencil.is_some()) && (stencil.is_none() || has_stencil);
			self.expect(is_attached, NAME, || (memory.describe_target(pass.target), "붙은 것이 없는 자리를 비운다.", format!("색 판 {:?}, 깊이 {:?}, 스텐실 {:?}", cleared_list, depth, stencil)));
			if color_write != [false; 4] {
				for image in cleared_list.iter().filter_map(|index| pass.view.color_list.get(*index).copied().flatten()) {
					self.note_image_written(&mut memory, image, true, false);
				}
			}
			if let (Some(image), true) = (pass.view.depth_stencil, depth.is_some() || stencil.is_some()) {
				self.note_image_written(&mut memory, image, depth.is_some(), stencil.is_some());
				self.note_depth_written(&memory, &mut pass, NAME);
			}
			memory.pass = Some(pass);
		}
		self.inner.clear_rect(rect, colors, color_write, depth, stencil);
	}

	fn draw(&self, draw_call: &DrawCall) {
		self.check_draw(&mut self.borrow_memory(), draw_call);
		self.inner.draw(draw_call);
	}

	fn blit(&self, descriptor: &BlitDescriptor) {
		const NAME: &str = "blit";
		let mut memory = self.borrow_memory();
		self.expect_command(&memory, NAME);
		if let (Some(source_view), Some(target_view)) = (self.check_target_alive(&mut memory, NAME, descriptor.source), self.check_target_alive(&mut memory, NAME, descriptor.target)) {
			let source_color = source_view.color_list.get(descriptor.source_attachment_index).copied().flatten();
			let target_color = target_view.color_list.get(descriptor.target_attachment_index).copied().flatten();
			let pair_list = [(descriptor.is_color, source_color, target_color), (descriptor.is_depth || descriptor.is_stencil, source_view.depth_stencil, target_view.depth_stencil)];
			for (is_color, (_, source_image, target_image)) in pair_list.into_iter().enumerate().filter(|(_, pair)| pair.0).map(|(index, pair)| (index == 0, pair)) {
				let source = self.check_copied_image(&mut memory, NAME, descriptor.source, source_image, true);
				let target = self.check_copied_image(&mut memory, NAME, descriptor.target, target_image, false);
				let (Some((source_image, source_form)), Some((target_image, target_form))) = (source, target) else {
					continue;
				};
				let resource = || format!("{} 에서 {}", memory.describe_image(source_image), memory.describe_image(target_image));
				self.expect(source_image != target_image, NAME, || (resource(), "같은 이미지 안에서 옮긴다.", String::new()));
				self.expect(target_form.sample_count == 1, NAME, || (resource(), "멀티샘플 판으로 옮긴다.", format!("대상의 표본 {}", target_form.sample_count)));
				self.expect(source_form.sample_count == 1 || source_form.is_screen || (descriptor.source_rect == descriptor.target_rect && source_form.format == target_form.format && !source_form.format.is_integer()), NAME, || (resource(), "멀티샘플 판을 풀 때 두 네모나 형식이 다르거나 정수 형식이다.", format!("{:?} {:?}, {:?} {:?}", source_form.format, descriptor.source_rect, target_form.format, descriptor.target_rect)));
				if is_color {
					self.expect(is_srgb(source_form.format) == is_srgb(target_form.format), NAME, || (resource(), "한쪽만 sRGB 인 색 판 사이에서 옮긴다. (값을 바꾸는지가 드라이버마다 다르다)", format!("{:?} 에서 {:?}", source_form.format, target_form.format)));
					self.expect(source_form.format.is_integer() == target_form.format.is_integer() && (!descriptor.is_linear || !source_form.format.is_integer()), NAME, || (resource(), "정수 색 판을 실수 색 판과 옮기거나 선형으로 거른다.", format!("{:?} 에서 {:?}", source_form.format, target_form.format)));
				}
				else {
					self.expect(source_form.format == target_form.format && !descriptor.is_linear, NAME, || (resource(), "깊이와 스텐실을 다른 형식으로 옮기거나 선형으로 거른다.", format!("{:?} 에서 {:?}", source_form.format, target_form.format)));
					self.expect(!descriptor.is_stencil || source_form.format.has_stencil(), NAME, || (resource(), "스텐실이 없는 판에서 스텐실을 옮긴다.", format!("{:?}", source_form.format)));
				}
				for (name, rect, size) in [("원본", descriptor.source_rect, source_form.size), ("대상", descriptor.target_rect, target_form.size)] {
					// 뒤집어 옮길 수 있어 두 모서리의 차례는 보지 않는다.
					let rect = [rect[0].min(rect[2]), rect[1].min(rect[3]), (rect[2] - rect[0]).abs(), (rect[3] - rect[1]).abs()];
					self.expect(is_rect_inside(rect, size), NAME, || (resource(), "네모가 판 밖으로 나간다.", format!("{} {:?}, 판 {:?}", name, rect, size)));
				}
				self.note_image_written(&mut memory, target_image, is_color || descriptor.is_depth, !is_color && descriptor.is_stencil);
			}
		}
		self.inner.blit(descriptor);
	}

	fn resolve_target(&self, descriptor: &ResolveDescriptor) {
		const NAME: &str = "resolve_target";
		let mut memory = self.borrow_memory();
		self.expect(memory.is_frame_open, NAME, || (String::from("프레임"), "프레임을 열지 않고 불렀다.", String::new()));
		let open_target = memory.pass.as_ref().map(|pass| pass.target);
		self.expect(open_target.is_none_or(|target| target == Some(descriptor.source)), NAME, || (memory.describe_target(Some(descriptor.source)), "다른 판의 패스가 열린 채로 푼다.", open_target.map_or_else(String::new, |target| memory.describe_target(target))));
		let pass = memory.pass.take();
		let read_texture_set = pass.as_ref().map(|pass| pass.read_texture_set.clone()).unwrap_or_default();
		if let (Some(source_view), Some(target_view)) = (self.check_target_alive(&mut memory, NAME, Some(descriptor.source)), self.check_target_alive(&mut memory, NAME, descriptor.target)) {
			let color_list = (0..MAXIMUM_COLOR_ATTACHMENT_COUNT).filter(|index| descriptor.color_attachment_mask & (1 << index) != 0).map(|index| (true, source_view.color_list.get(index).copied().flatten(), target_view.color_list.get(index).copied().flatten()));
			let depth_stencil = (descriptor.is_depth || descriptor.is_stencil).then_some((false, source_view.depth_stencil, target_view.depth_stencil));
			for (is_color, source_image, target_image) in color_list.chain(depth_stencil) {
				let source = self.check_copied_image(&mut memory, NAME, Some(descriptor.source), source_image, true);
				let target = self.check_copied_image(&mut memory, NAME, descriptor.target, target_image, false);
				let (Some((source_image, source_form)), Some((target_image, target_form))) = (source, target) else {
					continue;
				};
				let resource = || format!("{} 에서 {}", memory.describe_image(source_image), memory.describe_image(target_image));
				self.expect(source_form.sample_count > 1 && target_form.sample_count == 1, NAME, || (resource(), "멀티샘플 판에서 멀티샘플이 아닌 판으로 푸는 것이 아니다.", format!("표본 {} 에서 {}", source_form.sample_count, target_form.sample_count)));
				self.expect(source_form.size == descriptor.size && target_form.size == descriptor.size, NAME, || (resource(), "두 판의 크기가 받은 크기와 다르다.", format!("{:?} 에서 {:?}, 받은 것 {:?}", source_form.size, target_form.size, descriptor.size)));
				self.expect(source_form.format == target_form.format && !source_form.format.is_integer() && (is_color || !descriptor.is_stencil || source_form.format.has_stencil()), NAME, || (resource(), "두 판의 형식이 다르거나 풀 수 없는 형식이다.", format!("{:?} 에서 {:?}", source_form.format, target_form.format)));
				self.expect(!matches!(target_image, ImageKey::Attachment(RenderTargetAttachment::Texture(view), _) if read_texture_set.contains(&view.texture)), NAME, || (resource(), "연 패스가 읽은 텍스처에 그 패스를 닫으며 푼다.", String::new()));
				self.note_image_written(&mut memory, target_image, is_color || descriptor.is_depth, !is_color && descriptor.is_stencil);
				if descriptor.is_source_discarded {
					if let Some((content, image_index)) = memory.find_image_content(source_image) {
						if is_color || descriptor.is_depth {
							content.main.set(image_index, false);
						}
						if !is_color && descriptor.is_stencil {
							content.stencil.set(image_index, false);
						}
					}
				}
			}
		}
		memory.pass = pass;
		self.finish_pass(&mut memory);
		self.inner.resolve_target(descriptor);
	}

	fn copy_target_to_texture(&self, source: Option<RenderTargetHandle>, source_origin: [i32; 2], texture: TextureHandle, region: &TextureRegion) {
		const NAME: &str = "copy_target_to_texture";
		let mut memory = self.borrow_memory();
		self.expect_command(&memory, NAME);
		let source_image = self.check_target_alive(&mut memory, NAME, source).and_then(|view| view.color_list.first().copied().flatten());
		let source_found = self.check_copied_image(&mut memory, NAME, source, source_image, true);
		if self.expect_alive(memory.texture_table.contains_key(&texture), NAME, || memory.describe_texture(texture)) {
			self.check_region(&memory, NAME, texture, region);
			let record = &memory.texture_table[&texture];
			self.expect(record.usage.is_copied || record.usage.is_render_target, NAME, || (memory.describe_texture(texture), "복사하는 쓰임(is_copied)으로 짓지 않았다.", String::from("대상")));
			if let Some((source_image, source_form)) = source_found {
				let resource = || format!("{} 에서 {}", memory.describe_image(source_image), memory.describe_texture(texture));
				self.expect(source_form.sample_count == 1 || source_form.is_screen, NAME, || (resource(), "멀티샘플 판에서 옮긴다.", format!("표본 {}", source_form.sample_count)));
				self.expect(is_rect_inside([source_origin[0], source_origin[1], region.size[0] as i32, region.size[1] as i32], source_form.size), NAME, || (resource(), "네모가 판 밖으로 나간다.", format!("{:?} 부터 {:?}, 판 {:?}", source_origin, region.size, source_form.size)));
				let (source_channel_count, target_channel_count) = (read_channel_count(source_form.format), read_channel_count(record.format));
				self.expect(target_channel_count > 0 && source_channel_count >= target_channel_count && source_form.format.is_integer() == record.format.is_integer(), NAME, || (resource(), "판의 채널이 텍스처의 채널을 다 갖지 않거나 정수와 실수로 갈린다.", format!("{:?} 에서 {:?}", source_form.format, record.format)));
				self.expect(is_srgb(source_form.format) == is_srgb(record.format), NAME, || (resource(), "한쪽만 sRGB 인 색 판과 텍스처 사이에서 옮긴다. (값을 바꾸는지가 드라이버마다 다르다)", format!("{:?} 에서 {:?}", source_form.format, record.format)));
				self.expect(!matches!(source_image, ImageKey::Attachment(RenderTargetAttachment::Texture(view), _) if view.texture == texture && view.level == region.level && view.layer == region.layer), NAME, || (resource(), "같은 이미지 안에서 옮긴다.", String::new()));
			}
			let record = memory.texture_table.get_mut(&texture).expect("바로 앞에서 보았다");
			let image_index = record.read_image_index(region.level.min(record.level_count), region.layer);
			record.content.write_all_aspects(image_index);
		}
		self.inner.copy_target_to_texture(source, source_origin, texture, region);
	}

	fn read_target(&self, source: Option<RenderTargetHandle>, attachment_index: usize, rect: [i32; 4], format: TextureFormat, bytes: &mut [u8]) -> Result<(), String> {
		const NAME: &str = "read_target";
		let mut memory = self.borrow_memory();
		self.expect_command(&memory, NAME);
		let source_image = self.check_target_alive(&mut memory, NAME, source).and_then(|view| view.color_list.get(attachment_index).copied().flatten());
		if let Some((source_image, source_form)) = self.check_copied_image(&mut memory, NAME, source, source_image, true) {
			let resource = || memory.describe_image(source_image);
			self.expect(source_form.sample_count == 1 || source_form.is_screen, NAME, || (resource(), "멀티샘플 판에서 읽는다.", format!("표본 {}", source_form.sample_count)));
			self.expect(is_rect_inside(rect, source_form.size), NAME, || (resource(), "네모가 판 밖으로 나간다.", format!("{:?}, 판 {:?}", rect, source_form.size)));
			let is_format_accepted = format == source_form.format || format == if source_form.format.is_normalized() { TextureFormat::Rgba8Unorm } else { TextureFormat::Rgba32Float };
			self.advise(is_format_accepted, NAME, || (resource(), "어느 기기에서나 되는 읽기의 형식이 아니다.", format!("{:?} 을 {:?} 로", source_form.format, format)));
		}
		self.inner.read_target(source, attachment_index, rect, format, bytes)
	}

	fn begin_timer(&self, previous_timer: Option<TimerHandle>) -> Option<TimerHandle> {
		const NAME: &str = "begin_timer";
		let mut memory = self.borrow_memory();
		self.expect(memory.is_frame_open, NAME, || (String::from("프레임"), "프레임을 열지 않고 불렀다.", String::new()));
		self.expect(memory.open_timer.is_none(), NAME, || (String::from("재기"), "앞 재기를 닫지 않고 연다.", String::new()));
		if let Some(previous_timer) = previous_timer {
			self.expect_alive(memory.timer_table.contains_key(&previous_timer), NAME, || format!("재기 {:?}", previous_timer));
		}
		let timer = self.inner.begin_timer(previous_timer);
		if let Some(timer) = timer {
			memory.timer_table.insert(timer, false);
		}
		memory.open_timer = timer;
		timer
	}

	fn end_timer(&self) {
		let mut memory = self.borrow_memory();
		self.expect(memory.open_timer.is_some(), "end_timer", || (String::from("재기"), "연 재기가 없다.", String::new()));
		if let Some(timer) = memory.open_timer.take() {
			memory.timer_table.insert(timer, true);
		}
		self.inner.end_timer();
	}

	fn read_timer(&self, timer: TimerHandle) -> Option<u64> {
		self.expect(self.borrow_memory().timer_table.get(&timer) == Some(&true), "read_timer", || (format!("재기 {:?}", timer), "닫은 재기가 아니다. (지웠거나 아직 재는 중이다)", String::new()));
		self.inner.read_timer(timer)
	}

	fn take_timer_disjoint(&self) -> bool {
		self.inner.take_timer_disjoint()
	}

	fn delete_timer(&self, timer: TimerHandle) {
		self.expect(self.borrow_memory().timer_table.remove(&timer) == Some(true), "delete_timer", || (format!("재기 {:?}", timer), "닫은 재기가 아니다. (지웠거나 아직 재는 중이다)", String::new()));
		self.inner.delete_timer(timer);
	}

	fn wait_idle(&self) {
		self.expect_no_pass(&self.borrow_memory(), "wait_idle");
		self.inner.wait_idle();
	}

	fn prepare_exit(&self) {
		self.inner.prepare_exit();
	}
}
