//==============================================================================
//! 막 지은 렌더 판의 처음 내용. (WebGL 과 같게 색 0, 깊이 1, 스텐실 0)
//! - 자홍으로 채운 것들을 지워 GPU 가 다 쓰게 한 뒤 같은 크기로 다시 짓고, 아무것도 그리지 않은 채 읽는다. 백엔드가 비우지 않으면 앞의 것이 남은 메모리를 그대로 받아 잘 드러난다.
//! - 색은 바로 읽고, 멀티샘플은 이어 그리는(Load) 패스를 여닫은 뒤 풀어 읽는다. 깊이와 스텐실은 1 과 0 하고만 같은 자리에 그려 본다.
//! - 셰이더는 다른 장면의 것만 쓴다. (기준 폴더의 꾸러미를 다시 굽지 않아도 된다)
//==============================================================================
use crate::create_state;
use crate::painter::*;
use vanilla::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use vanilla::graphicsdevice::*;

/// 판의 크기.
const SIZE: [u32; 2] = [160, 120];
/// 지웠다가 다시 짓기를 되풀이하는 수.
const TURN_COUNT: usize = 2;
/// 한 번에 채워 지우는 수.
const DIRTY_COUNT: usize = 3;
/// 채우는 색. (정수 판에는 값이 그대로 들어간다)
const DIRTY_COLOR: [f32; 4] = [1.0, 0.0, 1.0, 1.0];

/// 지을 것 하나.
struct Subject<'a> {
	name: String,
	kind: SubjectKind<'a>,
}

/// 지을 것의 갈래.
enum SubjectKind<'a> {
	Texture(TextureDescriptor<'a>),
	Surface(SurfaceDescriptor<'a>),
}

/// 지은 것.
#[derive(Clone, Copy)]
enum Built {
	Texture(TextureHandle),
	Surface(SurfaceHandle),
}

/// 붙일 수 있는 한 장.
struct Plane {
	name: String,
	attachment: RenderTargetAttachment,
	size: [u32; 2],
}

impl Subject<'_> {
	//==============================================================================
	/// 형식.
	//==============================================================================
	fn read_format(&self) -> TextureFormat {
		match &self.kind {
			SubjectKind::Texture(descriptor) => descriptor.format,
			SubjectKind::Surface(descriptor) => descriptor.format,
		}
	}

	//==============================================================================
	/// 표본 수.
	//==============================================================================
	fn read_sample_count(&self) -> u32 {
		match &self.kind {
			SubjectKind::Texture(_) => 1,
			SubjectKind::Surface(descriptor) => descriptor.sample_count,
		}
	}

	//==============================================================================
	/// 짓기.
	//==============================================================================
	fn build(&self, device: &dyn GraphicsDevice) -> Built {
		match &self.kind {
			SubjectKind::Texture(descriptor) => Built::Texture(device.create_texture(descriptor).expect("텍스처")),
			SubjectKind::Surface(descriptor) => Built::Surface(device.create_surface(descriptor).expect("표면")),
		}
	}

	//==============================================================================
	/// 지은 것의 모든 단계와 층.
	//==============================================================================
	fn list_planes(&self, built: Built) -> Vec<Plane> {
		match (&self.kind, built) {
			(SubjectKind::Texture(descriptor), Built::Texture(texture)) => {
				let read_layer_count = |level: u32| match descriptor.shape {
					TextureShape::Flat => 1,
					TextureShape::Cube => 6,
					TextureShape::Array(layer_count) => layer_count,
					TextureShape::Volume(depth) => (depth >> level).max(1),
				};
				(0..descriptor.level_count).flat_map(|level| (0..read_layer_count(level)).map(move |layer| (level, layer))).map(|(level, layer)| Plane {
					name: format!("{} 단계 {} 장 {}", self.name, level, layer),
					attachment: RenderTargetAttachment::Texture(TextureView { texture, level, layer }),
					size: descriptor.size.map(|length| (length >> level).max(1)),
				}).collect()
			}
			(SubjectKind::Surface(descriptor), Built::Surface(surface)) => {
				vec![Plane { name: self.name.clone(), attachment: RenderTargetAttachment::Surface(surface), size: descriptor.size }]
			}
			_ => {
				unreachable!("지은 것은 제 갈래다")
			}
		}
	}
}

//==============================================================================
/// 지은 것 지우기.
//==============================================================================
fn delete_built(device: &dyn GraphicsDevice, built: Built) {
	match built {
		Built::Texture(texture) => device.delete_texture(texture),
		Built::Surface(surface) => device.delete_surface(surface),
	}
}

//==============================================================================
/// 판 짓기. (색 판 하나나 깊이 판, 둘 다)
//==============================================================================
fn create_target(device: &dyn GraphicsDevice, color: Option<RenderTargetAttachment>, depth_stencil: Option<RenderTargetAttachment>) -> RenderTargetHandle {
	let colors: Vec<Option<RenderTargetAttachment>> = color.into_iter().map(Some).collect();
	device.create_render_target(&RenderTargetDescriptor { label: "막 지은 판", colors: &colors, depth_stencil, resolve_source: None }).expect("판")
}

//==============================================================================
/// 패스 열기. (붙은 것이 없는 자리는 아무 일도 청하지 않는다)
///
/// # 인자
/// - `load_actions`: 색과 깊이(스텐실)를 여는 일.
//==============================================================================
fn begin_pass(device: &dyn GraphicsDevice, target: RenderTargetHandle, load_actions: [LoadAction; 2], clear_color: [f32; 4], clear_depth: f32, clear_stencil: u8) {
	let signature = device.read_target_signature(Some(target));
	let read_actions = |is_attached: bool, load_action: LoadAction| (if is_attached { load_action } else { LoadAction::Load }, StoreAction::Store);
	device.begin_pass(&PassDescriptor {
		label: "막 지은 판의 패스",
		target: Some(target),
		color_actions: signature.colors.map(|format| read_actions(format.is_some(), load_actions[0])),
		clear_colors: [clear_color; MAXIMUM_COLOR_ATTACHMENT_COUNT],
		depth_actions: read_actions(signature.depth_stencil.is_some(), load_actions[1]),
		stencil_actions: read_actions(signature.depth_stencil.is_some_and(TextureFormat::has_stencil), load_actions[1]),
		clear_depth,
		clear_stencil,
	});
}

//==============================================================================
/// 0 이 아닌 화소의 수. (알파가 없는 형식은 알파가 1 이다)
///
/// # 돌려줌
/// 다른 화소가 있으면 그 수와 첫 값의 글.
//==============================================================================
fn find_color_failure(device: &dyn GraphicsDevice, target: RenderTargetHandle, format: TextureFormat, size: [u32; 2]) -> Option<String> {
	let read_format = if format.is_integer() {
		TextureFormat::Rgba16Uint
	}
	else if format.is_normalized() {
		TextureFormat::Rgba8Unorm
	}
	else {
		TextureFormat::Rgba32Float
	};
	let mut bytes = vec![0xCD; read_format.compute_row_byte_count(size[0]) * size[1] as usize];
	device.read_target(Some(target), 0, [0, 0, size[0] as i32, size[1] as i32], read_format, &mut bytes).expect("읽기");
	let value_list: Vec<f32> = match read_format {
		TextureFormat::Rgba16Uint => bytes.chunks_exact(2).map(|chunk| f32::from(u16::from_le_bytes([chunk[0], chunk[1]]))).collect(),
		TextureFormat::Rgba32Float => bytes.chunks_exact(4).map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect(),
		_ => bytes.iter().map(|byte| f32::from(*byte) / 255.0).collect(),
	};
	let has_alpha = !matches!(format, TextureFormat::R8Unorm | TextureFormat::R8Uint | TextureFormat::Rg16Uint | TextureFormat::Rgb8Unorm | TextureFormat::Rgb16Float);
	let expected = [0.0, 0.0, 0.0, if has_alpha { 0.0 } else { 1.0 }];
	let wrong_list: Vec<&[f32]> = value_list.chunks_exact(4).filter(|pixel| **pixel != expected).collect();
	wrong_list.first().map(|pixel| format!("화소 {} 개가 {:?} 이 아니다. (첫 값 {:?})", wrong_list.len(), expected, pixel))
}

//==============================================================================
/// 색 한 장이 0 인지.
//==============================================================================
fn check_color(device: &dyn GraphicsDevice, plane: &Plane, format: TextureFormat, sample_count: u32) -> Option<String> {
	let target = create_target(device, Some(plane.attachment), None);
	if sample_count == 1 {
		let failure = find_color_failure(device, target, format, plane.size);
		device.delete_render_target(target);
		return failure;
	}
	begin_pass(device, target, [LoadAction::Load; 2], [0.0; 4], 1.0, 0);
	device.end_pass();
	let resolved_surface = device.create_surface(&SurfaceDescriptor { label: "푼 색", format, size: plane.size, sample_count: 1 }).expect("표면");
	let resolved = create_target(device, Some(RenderTargetAttachment::Surface(resolved_surface)), None);
	begin_pass(device, resolved, [LoadAction::Clear; 2], [0.0, 1.0, 0.0, 1.0], 1.0, 0);
	device.end_pass();
	device.resolve_target(&ResolveDescriptor::new_color(target, Some(resolved), plane.size));
	let failure = find_color_failure(device, resolved, format, plane.size);
	device.delete_render_target(target);
	device.delete_render_target(resolved);
	device.delete_surface(resolved_surface);
	failure
}

//==============================================================================
/// 깊이 한 장이 1 이고 스텐실이 0 인지. (같은 자리만 초록으로 그린다)
//==============================================================================
fn check_depth(painter: &Painter, plane: &Plane, format: TextureFormat, sample_count: u32) -> Option<String> {
	let device = painter.device;
	let create_view = |sample_count: u32| device.create_surface(&SurfaceDescriptor { label: "견준 결과", format: TextureFormat::Rgba8Unorm, size: plane.size, sample_count }).expect("표면");
	let (view, resolved_view) = (create_view(sample_count), create_view(1));
	let target = create_target(device, Some(RenderTargetAttachment::Surface(view)), Some(plane.attachment));
	device.check_render_target(target).expect("그릴 수 있는 판");
	let resolved = create_target(device, Some(RenderTargetAttachment::Surface(resolved_view)), None);
	let equal = StencilFace { compare: CompareFunction::Equal, operations: [StencilOperation::Keep; 3] };
	let depth_state = RenderState { depth: Some((CompareFunction::Equal, false)), ..create_state() };
	let stencil_state = RenderState { stencil: Some(StencilFaces { front: equal, back: equal, read_mask: 255, write_mask: 0 }), ..create_state() };
	let mut failure_list = Vec::new();
	for (name, state) in [("깊이가 1", depth_state), ("스텐실이 0", stencil_state)].into_iter().take(if format.has_stencil() { 2 } else { 1 }) {
		begin_pass(device, target, [LoadAction::Clear, LoadAction::Load], [1.0, 0.0, 0.0, 1.0], 1.0, 0);
		painter.paint_in_pass(&Paint { state, vertex_list: create_quad(1.0, [0.0, 1.0, 0.0, 1.0]), ..painter.describe(target, plane.size) });
		device.end_pass();
		let read_source = if sample_count > 1 {
			device.resolve_target(&ResolveDescriptor::new_color(target, Some(resolved), plane.size));
			resolved
		}
		else {
			target
		};
		let mut bytes = vec![0; (plane.size[0] * plane.size[1]) as usize * 4];
		device.read_target(Some(read_source), 0, [0, 0, plane.size[0] as i32, plane.size[1] as i32], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		let wrong_count = bytes.chunks_exact(4).filter(|pixel| **pixel != [0, 255, 0, 255]).count();
		if wrong_count > 0 {
			failure_list.push(format!("화소 {} 개의 {} 이 아니다.", wrong_count, name));
		}
	}
	device.delete_render_target(target);
	device.delete_render_target(resolved);
	device.delete_surface(view);
	device.delete_surface(resolved_view);
	(!failure_list.is_empty()).then(|| failure_list.join(" "))
}

//==============================================================================
/// 한 장이 막 지은 것의 내용인지.
///
/// # 돌려줌
/// 다르면 그 글.
//==============================================================================
fn check_plane(painter: &Painter, subject: &Subject, plane: &Plane) -> Option<String> {
	let (format, sample_count) = (subject.read_format(), subject.read_sample_count());
	if format.is_depth() { check_depth(painter, plane, format, sample_count) } else { check_color(painter.device, plane, format, sample_count) }
}

//==============================================================================
/// 볼 것 모두. (장치가 판으로 받는 형식과 표본 수만)
///
/// # 인자
/// - `device`: 장치.
/// - `partial_data`: 0 단계만 채우는 바이트.
//==============================================================================
fn list_subjects<'a>(device: &dyn GraphicsDevice, partial_data: TextureData<'a>) -> Vec<Subject<'a>> {
	const COLOR_FORMAT_LIST: [TextureFormat; 11] = [TextureFormat::R8Unorm, TextureFormat::R8Uint, TextureFormat::Rg16Uint, TextureFormat::Rgba16Uint, TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgb10A2Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgba32Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgb16Float];
	const DEPTH_FORMAT_LIST: [TextureFormat; 3] = [TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8];
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let describe = |format: TextureFormat, shape: TextureShape| {
		let size = if shape == TextureShape::Cube { [SIZE[1]; 2] } else { SIZE };
		TextureDescriptor { shape, level_count: 3, ..TextureDescriptor::new_target_plane("막 지은 텍스처", format, size, sampler) }
	};
	let mut subject_list = Vec::new();
	let mut add_texture = |name: String, descriptor: TextureDescriptor<'a>| subject_list.push(Subject { name, kind: SubjectKind::Texture(descriptor) });
	for format in COLOR_FORMAT_LIST.into_iter().chain(DEPTH_FORMAT_LIST).filter(|format| device.read_format_support(*format).is_render_target) {
		add_texture(format!("{:?} 텍스처", format), describe(format, TextureShape::Flat));
	}
	for shape in [TextureShape::Cube, TextureShape::Array(3), TextureShape::Volume(4)] {
		for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba16Float] {
			add_texture(format!("{:?} {:?}", format, shape), describe(format, shape));
		}
	}
	for shape in [TextureShape::Cube, TextureShape::Array(3)] {
		for format in [TextureFormat::Depth16, TextureFormat::Depth24Stencil8] {
			add_texture(format!("{:?} {:?}", format, shape), describe(format, shape));
		}
	}
	for shape in [TextureShape::Flat, TextureShape::Cube] {
		let usage = TextureUsage { is_sampled: true, is_render_target: false, is_copied: true, is_mipmap_generated: false };
		add_texture(format!("옮겨 쓰는 {:?}", shape), TextureDescriptor { usage, ..describe(TextureFormat::Rgba8Unorm, shape) });
	}
	add_texture(String::from("0 단계만 채운 텍스처"), TextureDescriptor { initial_data: Some(partial_data), ..describe(TextureFormat::Rgba8Unorm, TextureShape::Flat) });
	for format in COLOR_FORMAT_LIST.into_iter().chain(DEPTH_FORMAT_LIST) {
		let support = device.read_format_support(format);
		for sample_count in [1, 4].into_iter().filter(|sample_count| support.is_render_target && (*sample_count == 1 || support.sample_counts.contains(sample_count))) {
			subject_list.push(Subject { name: format!("{:?} 표면 표본 {}", format, sample_count), kind: SubjectKind::Surface(SurfaceDescriptor { label: "막 지은 표면", format, size: SIZE, sample_count }) });
		}
	}
	subject_list
}

//==============================================================================
/// 지은 것의 모든 장을 자홍과 깊이 0.25 와 스텐실 165 로 채우기. (옮겨 쓰기만 하는 텍스처는 패스로 열 수 없어 바이트를 쓴다)
//==============================================================================
fn fill_dirty(device: &dyn GraphicsDevice, subject: &Subject, built: Built) {
	for plane in subject.list_planes(built) {
		if let (SubjectKind::Texture(TextureDescriptor { usage: TextureUsage { is_render_target: false, .. }, format, .. }), RenderTargetAttachment::Texture(view)) = (&subject.kind, &plane.attachment) {
			let bytes = [255, 0, 255, 255].repeat((plane.size[0] * plane.size[1]) as usize);
			let region = TextureRegion { level: view.level, layer: view.layer, origin: [0, 0], size: plane.size };
			device.write_texture(view.texture, &region, *format, &bytes, plane.size[0] as usize * 4);
			continue;
		}
		let target = if subject.read_format().is_depth() { create_target(device, None, Some(plane.attachment)) } else { create_target(device, Some(plane.attachment), None) };
		begin_pass(device, target, [LoadAction::Clear; 2], DIRTY_COLOR, 0.25, 165);
		device.end_pass();
		device.delete_render_target(target);
	}
}

//==============================================================================
/// 막 지은 렌더 판의 모든 단계와 층의 처음 내용이 색 0, 깊이 1, 스텐실 0 인지.
///
/// # 인자
/// - `device`: 장치. (프레임 밖에서 부른다)
///
/// # 돌려줌
/// 다른 것마다의 글. (모두 맞으면 빈 목록)
//==============================================================================
pub fn check_fresh_targets(device: &dyn GraphicsDevice) -> Vec<String> {
	let painter = Painter::new(device);
	let level_bytes: Vec<u8> = [255, 0, 255, 255].repeat((SIZE[0] * SIZE[1]) as usize);
	let image_list = [level_bytes.as_slice()];
	let mut failure_list = Vec::new();
	for subject in list_subjects(device, TextureData { format: TextureFormat::Rgba8Unorm, image_list: &image_list }) {
		for turn in 0..TURN_COUNT {
			device.begin_frame(SIZE).expect("프레임");
			let dirty_list: Vec<Built> = (0..DIRTY_COUNT).map(|_| subject.build(device)).collect();
			dirty_list.iter().for_each(|built| fill_dirty(device, &subject, *built));
			if turn == 0 {
				// 채운 것은 반드시 다르다고 나와야 이 견주기를 믿을 수 있다.
				let plane = &subject.list_planes(dirty_list[0])[0];
				assert!(check_plane(&painter, &subject, plane).is_some(), "{}: 채운 것을 가려내지 못한다", plane.name);
			}
			dirty_list.into_iter().for_each(|built| delete_built(device, built));
			device.end_frame().expect("프레임");
			// 지운 것의 메모리는 GPU 가 다 쓴 뒤 놓인다.
			for _ in 0..3 {
				device.wait_idle();
				device.begin_frame(SIZE).expect("프레임");
				device.end_frame().expect("프레임");
			}
			device.begin_frame(SIZE).expect("프레임");
			let built = subject.build(device);
			let is_first_level_filled = matches!(&subject.kind, SubjectKind::Texture(descriptor) if descriptor.initial_data.is_some());
			for plane in subject.list_planes(built).iter().skip(usize::from(is_first_level_filled)) {
				failure_list.extend(check_plane(&painter, &subject, plane).map(|failure| format!("{} ({} 번째): {}", plane.name, turn + 1, failure)));
			}
			delete_built(device, built);
			device.end_frame().expect("프레임");
		}
	}
	device.wait_idle();
	failure_list
}
