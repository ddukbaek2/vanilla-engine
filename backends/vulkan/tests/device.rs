//==============================================================================
//! 장치만의 시험. (맡긴 짓기, 꾸러미로 미리 짓기, 까닭의 글, GPU 시간, 화면, 지운 자원, 모자란 서술자 풀, 늘지 않는 메모리, 한도와 형식)
//! - 셰이더는 장면의 것만 쓴다. (맥이 아닌 기계에는 굽는 도구가 없다)
//==============================================================================
#![cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod common;

use common::*;
use std::time::{Duration, Instant};
use testscenes::painter::*;
use testscenes::{check_fresh_targets, create_state, select_pipeline, to_bytes, IMAGE_LIST_SOURCE, SHIFTED_VERTEX_SOURCE};
use vanilla::graphics3d::stencilstate::CompareFunction;
use vanilla::graphicsdevice::shaderpack::{read_sha256, write_shader_pack, ShaderCode, ShaderPack, ShaderPackLibrary, ShaderPackPair, ShaderPipeline, ShaderReflection, ShaderTarget};
use vanilla::graphicsdevice::*;
use vanilla_vulkan::VulkanDevice;

/// 판의 한 변.
const SIZE: u32 = 32;
/// 판 전체.
const FULL_RECT: [i32; 4] = [0, 0, SIZE as i32, SIZE as i32];

//==============================================================================
/// 판의 화소 하나.
//==============================================================================
fn read_pixel(device: &dyn GraphicsDevice, target: Option<RenderTargetHandle>, place: [i32; 2]) -> [u8; 4] {
	let mut bytes = [0; 4];
	device.read_target(target, 0, [place[0], place[1], 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	bytes
}

//==============================================================================
/// 맡긴 짓기는 부르는 쪽을 막지 않고, 끝난 뒤 같은 그림이 나온다. 미리 짓기도 같다.
//==============================================================================
#[test]
fn deferred_programs_build_in_the_background() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	assert!(device.get_limits().has_parallel_program_build);
	let describe = |fragment_source| ProgramDescriptor { label: "맡긴 것", vertex_source: VERTEX_SOURCE, fragment_source, attribute_locations: &[], uniform_blocks: &[], is_deferred: true };
	let start = Instant::now();
	let program_list: Vec<ProgramHandle> = [COLOR_SOURCE, PLANE_SOURCE, COLOR_SOURCE].iter().map(|source| device.create_program(&describe(source)).expect("맡기기")).collect();
	let handed_time = start.elapsed();
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [1.0, 0.5, 0.25, 1.0]));
	// 맡긴 채인 프로그램의 파이프라인은 다 지은 뒤 짓는다.
	let state = RenderState { color_attachment_mask: 1, ..create_state() };
	let descriptor = PipelineDescriptor { program: program_list[0], vertex_layout: device.read_vertex_layout(vertex_input), state, target: device.read_target_signature(Some(target)) };
	device.prepare_pipeline(&descriptor);
	for program in &program_list {
		device.finish_program(*program).expect("짓기");
		assert!(device.is_program_built(*program));
		device.finish_program(*program).expect("두 번째 끝내기는 하는 일이 없다");
	}
	println!("프로그램 {} 개: 맡기기 {:?}, 모두 {:?}", program_list.len(), handed_time, start.elapsed());
	// 첫 맡기기는 일꾼 스레드를 세우는 시간까지 든다.
	assert!(handed_time < Duration::from_millis(100), "맡기기가 부르는 쪽을 막았다. {:?}", handed_time);
	std::thread::sleep(Duration::from_millis(300));
	painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
	let start = Instant::now();
	device.set_pipeline(&descriptor).expect("파이프라인");
	let prepared_time = start.elapsed();
	device.set_vertex_input(Some(vertex_input));
	device.set_viewport(FULL_RECT);
	device.write_uniform(program_list[0], &device.find_uniform(program_list[0], "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
	device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
	let start = Instant::now();
	device.set_pipeline(&PipelineDescriptor { state: RenderState { color_write: [true, false, true, true], ..state }, ..descriptor }).expect("파이프라인");
	println!("파이프라인 고르기: 미리 지은 것 {:?}, 그 자리에서 {:?}", prepared_time, start.elapsed());
	device.end_pass();
	// 0.5 는 127 과 128 의 한가운데라 GPU 마다 어느 쪽으로든 간다. (엔비디아는 127)
	let [red, green, blue, alpha] = read_pixel(device, Some(target), [16, 16]);
	assert!([red, blue, alpha] == [255, 64, 255] && (127..=128).contains(&green), "{:?}", [red, green, blue, alpha]);
	// 맡긴 채로 지워도 된다.
	let abandoned = device.create_program(&describe(COLOR_SOURCE)).expect("맡기기");
	device.delete_program(abandoned);
	assert!(device.is_program_built(abandoned));
	assert!(device.finish_program(abandoned).is_err());
	device.end_frame().expect("프레임");
	// 끝난다고 알리면 뒤의 짓기가 돌아온 뒤에 돌아오고, 남은 것은 부른 스레드가 짓는다.
	let last_list: Vec<ProgramHandle> = [COLOR_SOURCE, PLANE_SOURCE, COLOR_SOURCE, PLANE_SOURCE].iter().map(|source| device.create_program(&describe(source)).expect("맡기기")).collect();
	device.prepare_exit();
	last_list.iter().for_each(|program| device.finish_program(*program).expect("끝난다고 알린 뒤의 짓기"));
	let late = device.create_program(&describe(COLOR_SOURCE)).expect("맡기기");
	device.finish_program(late).expect("뒤에 맡긴 것");
}

//==============================================================================
/// 미리 짓기의 시험이 그릴 고정 상태. (알파로 섞는 띠와, 깊이를 보고 뒷면을 버리는 것)
//==============================================================================
fn list_ahead_states() -> [RenderState; 2] {
	let blend = BlendState { color: [BlendFactor::SourceAlpha, BlendFactor::OneMinusSourceAlpha], alpha: [BlendFactor::One, BlendFactor::OneMinusSourceAlpha], operation: [BlendOperation::Add; 2] };
	let state = RenderState { color_attachment_mask: 1, ..create_state() };
	[RenderState { blend: Some(blend), topology: Topology::TriangleStrip, ..state }, RenderState { depth: Some((CompareFunction::LessEqual, true)), ..state }]
}

//==============================================================================
/// 색만 칠하는 짝. (맥에서는 그 자리에서 구워 남긴 꾸러미에서, 다른 기계에서는 기준 폴더의 꾸러미에서)
//==============================================================================
fn find_color_pair() -> ShaderPackPair {
	create_library().find("색", VERTEX_SOURCE, COLOR_SOURCE).expect("짝")
}

//==============================================================================
/// 색만 칠하는 짝을 파이프라인을 적은 꾸러미. (판 하나, 다른 기계의 화면, 이 GPU 가 받지 않는 판 둘에 고정 상태 둘씩)
//==============================================================================
fn create_ahead_library(is_build_ahead: bool) -> ShaderPackLibrary {
	let mut pair = find_color_pair();
	let mut signature = TargetSignature { depth_stencil: Some(TextureFormat::Depth24), ..TargetSignature::EMPTY };
	signature.colors[0] = Some(TextureFormat::Rgba16Float);
	let mut screen_signature = TargetSignature { depth_stencil: Some(TextureFormat::Depth24), sample_count: 8, ..TargetSignature::EMPTY };
	screen_signature.colors[0] = Some(TextureFormat::Rgb8Unorm);
	let mut strange_signature = signature;
	strange_signature.colors[1] = Some(TextureFormat::Rgb32Float);
	// 셰이더의 색(자리 1)은 묶음에 없어 고정 값에서 읽는다.
	let attributes = vec![VertexAttribute { location: 0, buffer_slot: 0, format: VertexFormat::Float3, offset: 0 }];
	let layouts = vec![VertexBufferLayout { stride: 12, is_per_instance: false }];
	pair.pipelines = list_ahead_states().into_iter().flat_map(|state| {
		let target_list = [(false, signature), (true, screen_signature), (false, TargetSignature { sample_count: 32, ..signature }), (false, strange_signature)];
		target_list.map(|(is_screen, target)| ShaderPipeline { attributes: attributes.clone(), layouts: layouts.clone(), state, target, is_screen })
	}).collect();
	let mut library = ShaderPackLibrary::new_with_baker(ShaderTarget::Spirv, None, std::env::temp_dir());
	library.add_pack(ShaderPack::from_bytes(write_shader_pack("시험", &[pair])).expect("꾸러미"));
	library.set_build_ahead(is_build_ahead);
	library
}

//==============================================================================
/// 판과 화면에 두 고정 상태로 그려 가운데 화소 읽기.
//==============================================================================
fn draw_ahead_picture(device: &VulkanDevice, program: ProgramHandle) -> [[u8; 4]; 2] {
	let painter = Painter::new(device);
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba16Float], Some(TextureFormat::Depth24));
	let vertex_list = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, 1.0, 0.0], [1.0f32, 1.0, 0.0]].concat();
	let buffer = device.create_buffer(&BufferDescriptor::new_filled("정점", BufferKind::Vertex, BufferUpdate::Rarely, &to_bytes(&vertex_list))).expect("버퍼");
	let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes: &[VertexAttribute { location: 0, buffer_slot: 0, format: VertexFormat::Float3, offset: 0 }], layouts: &[VertexBufferLayout { stride: 12, is_per_instance: false }], buffers: &[(buffer, 0)], index: None }).expect("정점 묶음");
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let pixel_list = [Some(target), None].map(|target| {
		painter.begin_pass(target, LoadAction::Clear, [0.0, 0.0, 1.0, 1.0]);
		for (index, state) in list_ahead_states().into_iter().enumerate().rev() {
			device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state, target: device.read_target_signature(target) }).expect("파이프라인");
			device.set_vertex_input(Some(vertex_input));
			device.set_constant_attribute(1, [index as f32, 1.0 - index as f32, 0.0, 0.5]);
			device.set_viewport(FULL_RECT);
			device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
			device.draw(&DrawCall { is_indexed: false, first: 0, count: if index == 0 { 4 } else { 3 }, instance_count: 1 });
		}
		device.end_pass();
		read_pixel(device, target, [4, 4])
	});
	device.end_frame().expect("프레임");
	assert_eq!(device.get_monitor().read_error_count(), 0, "GPU 나 검사 층의 오류");
	pixel_list
}

//==============================================================================
/// 꾸러미에 적힌 파이프라인은 프로그램보다 먼저 지어지고, 그것을 고를 때 그리는 스레드가 서지 않는다. 이 GPU 가 받지 않는 판의 것은 건너뛴다.
//==============================================================================
#[test]
fn packed_pipelines_are_ready_before_the_first_draw() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let describe = |is_deferred| ProgramDescriptor { label: "미리 짓기", vertex_source: VERTEX_SOURCE, fragment_source: COLOR_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred };
	let plain = create_device();
	let expected_pixels = draw_ahead_picture(&plain, plain.create_program(&describe(false)).expect("프로그램"));
	// 알파는 191.25 라 GPU 마다, 판의 형식마다 191 이나 192 로 담긴다.
	assert!(expected_pixels.iter().flat_map(|pixel| pixel.iter().zip([128u8, 128, 0, 191])).all(|(value, expected)| value.abs_diff(expected) <= 1), "빨강 위에 초록이 반쯤 섞인다. {:?}", expected_pixels);
	assert_eq!(plain.read_stall_count(), 4, "적은 것이 없으면 처음 그릴 때 짓는다");
	drop(plain);

	let device = VulkanDevice::new_with_library(create_ahead_library(true)).expect("장치");
	device.wait_for_builds();
	assert_eq!(device.read_pipeline_count(), 4, "이 GPU 가 받지 않는 판의 것은 건너뛴다");
	let program = device.create_program(&describe(false)).expect("프로그램");
	assert_eq!(draw_ahead_picture(&device, program), expected_pixels);
	// 지우고 다시 지어도 지은 것을 쓴다.
	device.delete_program(program);
	let program = device.create_program(&describe(false)).expect("프로그램");
	assert_eq!(draw_ahead_picture(&device, program), expected_pixels);
	assert_eq!((device.read_stall_count(), device.read_pipeline_count()), (0, 4));
	drop(device);

	// 켤 때부터 짓지 않게 하면 프로그램을 지을 때 짓기 시작한다. 맡긴 프로그램은 적힌 파이프라인까지 지어야 끝난 것이다.
	let device = VulkanDevice::new_with_library(create_ahead_library(false)).expect("장치");
	device.wait_for_builds();
	assert_eq!(device.read_pipeline_count(), 0, "게임이 짓기 전에는 짓지 않는다");
	let program = device.create_program(&describe(true)).expect("맡기기");
	let start = Instant::now();
	while !device.is_program_built(program) {
		assert!(start.elapsed() < Duration::from_secs(60), "끝나지 않는다");
		std::thread::yield_now();
	}
	assert_eq!(device.read_pipeline_count(), 4);
	device.finish_program(program).expect("끝내기");
	assert_eq!(draw_ahead_picture(&device, program), expected_pixels);
	assert_eq!(device.read_stall_count(), 0);
}

//==============================================================================
/// 까닭을 주는 자리마다의 글. (꾸러미에 없음, 틀린 셰이더, 모자란 메모리, 한도, 바이트)
//==============================================================================
#[test]
fn errors_name_the_reason() {
	let _turn = take_turn();
	let Some(bare) = open_bare_device() else {
		return;
	};
	let describe = |is_deferred| ProgramDescriptor { label: "없는 프로그램", vertex_source: VERTEX_SOURCE, fragment_source: COLOR_SOURCE, attribute_locations: &[], uniform_blocks: &[], is_deferred };
	let error = bare.create_program(&describe(false)).expect_err("꾸러미가 없다");
	println!("꾸러미가 없을 때: {}", error);
	assert!(error.contains("없는 프로그램") && error.contains("spirv") && error.contains("VANILLA_SHADER_BAKER"), "{}", error);
	let program = bare.create_program(&describe(true)).expect("맡기기는 알리지 않는다");
	assert_eq!(bare.finish_program(program).expect_err("꾸러미가 없다"), error);
	assert_eq!(bare.read_resource_counts()[6], 0);

	// 조각 단계가 SPIR-V 가 아닌 꾸러미.
	if open_reference().is_none() {
		return;
	}
	let pair = ShaderPackPair {
		vertex_hash: read_sha256(VERTEX_SOURCE.as_bytes()),
		fragment_hash: read_sha256(COLOR_SOURCE.as_bytes()),
		name: String::from("틀린 것"),
		reflection: ShaderReflection::default(),
		pipelines: Vec::new(),
		first_use: u32::MAX,
		code_list: vec![ShaderCode { target: ShaderTarget::Spirv, vertex: find_color_pair().code_list[0].vertex.clone(), fragment: b"DXBC0123456789abcdef".to_vec(), variants: Vec::new() }],
	};
	let mut library = ShaderPackLibrary::new_with_baker(ShaderTarget::Spirv, None, std::env::temp_dir());
	library.add_pack(ShaderPack::from_bytes(write_shader_pack("시험", &[pair])).expect("꾸러미"));
	let broken = VulkanDevice::new_with_library(library).expect("장치");
	let error = broken.create_program(&describe(false)).expect_err("SPIR-V 가 아니다");
	println!("셰이더가 틀렸을 때: {}", error);
	assert!(error.starts_with("셰이더 컴파일 실패: '없는 프로그램' 의 조각 셰이더"), "{}", error);
	drop(broken);

	// 메모리와 한도.
	let error = bare.create_buffer(&BufferDescriptor::new_empty("너무 큰 버퍼", BufferKind::Vertex, BufferUpdate::Rarely, 1 << 40)).expect_err("너무 크다");
	println!("버퍼가 너무 클 때: {}", error);
	assert!(error.contains("너무 큰 버퍼") && error.contains("한도"), "{}", error);
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	// 한도는 GPU 마다 다르다. (엔비디아는 32768)
	let maximum_size = bare.get_limits().maximum_texture_size;
	let error = bare.create_texture(&TextureDescriptor::new_plane("너무 큰 텍스처", TextureFormat::Rgba8Unorm, [maximum_size + 1, 4], sampler)).expect_err("너무 크다");
	println!("텍스처가 너무 클 때: {}", error);
	assert!(error.contains("너무 큰 텍스처") && error.contains(&maximum_size.to_string()), "{}", error);
	let error = bare.create_texture(&TextureDescriptor { sample_count: 4, ..TextureDescriptor::new_plane("표본", TextureFormat::Rgba8Unorm, [4, 4], sampler) }).expect_err("텍스처가 아니다");
	assert!(error.contains("create_surface"), "{}", error);
	let error = bare.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&[0; 15]] }), ..TextureDescriptor::new_plane("짧은 것", TextureFormat::Rgba8Unorm, [2, 2], sampler) }).expect_err("모자란다");
	assert!(error.contains("16 바이트") && error.contains("15 바이트"), "{}", error);
	let error = bare.create_texture(&TextureDescriptor::new_plane("올리기만", TextureFormat::Rgb32Float, [2, 2], sampler)).expect_err("없는 형식");
	assert!(error.contains("Rgb32Float") && error.contains("vulkan"), "{}", error);
	let error = bare.create_surface(&SurfaceDescriptor { label: "표본이 많은 판", format: TextureFormat::Rgba8Unorm, size: [4, 4], sample_count: 64 }).expect_err("너무 많다");
	assert!(error.contains("64"), "{}", error);
	assert!(bare.create_buffer(&BufferDescriptor { label: "어긋난 것", kind: BufferKind::Vertex, update: BufferUpdate::Rarely, byte_count: 8, initial_bytes: Some(&[0; 4]) }).is_err());
	assert!(bare.create_render_target(&RenderTargetDescriptor { label: "빈 판", colors: &[], depth_stencil: None, resolve_source: None }).is_err());
	let buffer = bare.create_buffer(&BufferDescriptor::new_empty("칸", BufferKind::Vertex, BufferUpdate::Rarely, 16)).expect("버퍼");
	let attribute = VertexAttribute { location: 0, buffer_slot: 1, format: VertexFormat::Float1, offset: 0 };
	assert!(bare.create_vertex_input(&VertexInputDescriptor { attributes: &[attribute], layouts: &[VertexBufferLayout { stride: 4, is_per_instance: false }], buffers: &[(buffer, 0)], index: None }).expect_err("칸이 없다").contains("칸 1"));
	assert_eq!(bare.read_vertex_layout(VertexInputHandle::from_index(std::num::NonZeroU32::new(77).expect("번호"))), 0);

	// 읽기.
	let texture = bare.create_texture(&TextureDescriptor::new_target_plane("판", TextureFormat::Rgba8Unorm, [4, 4], sampler)).expect("텍스처");
	let target = bare.create_render_target(&RenderTargetDescriptor { label: "판", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: None, resolve_source: None }).expect("판");
	bare.begin_frame([4, 4]).expect("프레임");
	let mut bytes = vec![0; 64];
	assert!(bare.read_target(Some(target), 0, [0, 0, 4, 4], TextureFormat::Rgba8Unorm, &mut bytes[..63]).expect_err("모자란다").contains("63 바이트"));
	assert!(bare.read_target(Some(target), 0, [0, 0, -1, 4], TextureFormat::Rgba8Unorm, &mut bytes).is_err());
	assert!(bare.read_target(Some(target), 0, [0, 0, 1, 1], TextureFormat::Depth24, &mut bytes).is_err());
	assert!(bare.read_target(Some(target), 3, [0, 0, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).is_err());
	bare.end_frame().expect("프레임");
	assert_eq!(bare.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 타입이 맞지 않는 유니폼 값은 GL 처럼 쓰지 않는다.
//==============================================================================
#[test]
fn mismatched_uniform_values_are_ignored() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let painter = Painter::new(device);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	let program = painter.open_program(VERTEX_SOURCE, COLOR_SOURCE);
	let location = device.find_uniform(program, "transform").expect("유니폼");
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [0.0, 1.0, 0.0, 1.0]));
	painter.begin_pass(Some(target), LoadAction::Clear, [1.0, 0.0, 0.0, 1.0]);
	select_pipeline(device, program, vertex_input, create_state(), Some(target));
	device.set_vertex_input(Some(vertex_input));
	device.set_viewport(FULL_RECT);
	device.write_uniform(program, &location, UniformValue::Float(4, &[0.5, 0.5, 0.0, 0.0]));
	device.write_uniform(program, &location, UniformValue::Float(2, &[9.0, 9.0]));
	device.write_uniform(program, &location, UniformValue::Int(4, &[9; 4]));
	device.write_uniform(program, &location, UniformValue::Uint(4, &[9; 4]));
	device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
	device.end_pass();
	assert_eq!([read_pixel(device, Some(target), [2, 2]), read_pixel(device, Some(target), [16, 16])], [[255, 0, 0, 255], [0, 255, 0, 255]]);
	device.end_frame().expect("프레임");
}

//==============================================================================
/// GPU 시간. (패스 밖과 안에서 여닫고, 그림은 그대로다)
//==============================================================================
#[test]
fn timers_measure_the_commands_between() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	assert!(device.get_limits().has_timer && !device.take_timer_disjoint());
	let painter = Painter::new(device);
	let (target, _) = painter.create_target([1024, 1024], &[TextureFormat::Rgba8Unorm], None);
	let blend = BlendState { color: [BlendFactor::One; 2], alpha: [BlendFactor::One; 2], operation: [BlendOperation::Add; 2] };
	let paint = |count: usize| {
		for _ in 0..count {
			painter.paint_in_pass(&Paint { state: RenderState { blend: Some(blend), ..create_state() }, vertex_list: create_quad(0.0, [1.0 / 255.0; 4]), ..painter.describe(target, [1024, 1024]) });
		}
	};
	// 시각은 벽시계라 그 사이에 GPU 가 쉬거나 다른 프로그램의 일이 끼면 길어진다. 바쁜 기계에서는 예순 번도 몇 마이크로초로 재인 프레임이 드물게 있다. 여러 프레임의 가운뎃값끼리 견준다.
	let mut time_table: [Vec<u64>; 3] = Default::default();
	let mut last_timers = None;
	for _ in 0..12 {
		device.begin_frame([4, 4]).expect("프레임");
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		paint(5);
		let light = device.begin_timer(None).expect("재기");
		paint(1);
		device.end_timer();
		let heavy = device.begin_timer(None).expect("재기");
		assert_eq!(device.read_timer(heavy), None);
		paint(60);
		device.end_timer();
		paint(4);
		device.end_pass();
		let empty = device.begin_timer(None).expect("재기");
		device.end_timer();
		assert_ne!(light, heavy);
		let mut bytes = [0; 4];
		device.read_target(Some(target), 0, [500, 500, 1, 1], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
		assert_eq!(bytes, [70; 4], "재는 동안에도 그림이 이어진다");
		device.end_frame().expect("프레임");
		device.wait_idle();
		for (time, timer) in time_table.iter_mut().zip([light, heavy, empty]) {
			time.push(device.read_timer(timer).expect("끝난 재기"));
		}
		if let Some(timer_list) = last_timers.replace([light, heavy, empty]) {
			timer_list.into_iter().for_each(|timer| device.delete_timer(timer));
		}
	}
	let [light, heavy, _] = last_timers.expect("재기");
	let time_list = time_table.each_mut().map(|time| {
		time.sort_unstable();
		time[time.len() / 2]
	});
	println!("GPU 시간 (나노초): 한 번 {}, 예순 번 {}, 빈 것 {}", time_list[0], time_list[1], time_list[2]);
	assert!(time_list[1] > 0 && time_list[1] < 5_000_000_000 && time_list[1] >= time_list[0] && time_list[2] <= time_list[1], "{:?}", time_table);
	// 다시 쓰는 재기와 지우기. 아무 명령도 더 내지 않아도 물으면 언젠가 나온다.
	assert_eq!(device.begin_timer(Some(light)), Some(light));
	device.end_timer();
	device.flush();
	let start = Instant::now();
	while device.read_timer(light).is_none() {
		assert!(start.elapsed() < Duration::from_secs(5), "잰 시간이 나오지 않는다");
		std::thread::yield_now();
	}
	device.delete_timer(heavy);
	assert_eq!(device.read_timer(heavy), None);
}

//==============================================================================
/// 화면(target 이 None)에 그리고 옮기고 푼다. 크기가 바뀌면 새 판이고, 도중에 내도(flush) 이어진다.
//==============================================================================
#[test]
fn screen_passes_draw_into_the_internal_target() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let painter = Painter::new(device);
	let program = painter.open_program(VERTEX_SOURCE, COLOR_SOURCE);
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [1.0, 0.0, 0.0, 1.0]));
	let signature = device.read_target_signature(None);
	assert_eq!((signature.colors[0], signature.depth_stencil, signature.sample_count), (Some(TextureFormat::Rgba8Unorm), Some(TextureFormat::Depth24Stencil8), 1));
	for size in [[32u32, 24u32], [48, 40]] {
		device.begin_frame(size).expect("프레임");
		painter.begin_pass(None, LoadAction::Clear, [0.0, 0.0, 1.0, 1.0]);
		select_pipeline(device, program, vertex_input, create_state(), None);
		device.set_vertex_input(Some(vertex_input));
		// 아래 왼쪽 네모다. (아래에서 잰 자리)
		device.set_viewport([0, 0, 8, 6]);
		device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		device.end_pass();
		device.flush();
		assert_eq!([[1, 1], [7, 5], [8, 5], [size[0] as i32 - 1, size[1] as i32 - 1]].map(|place| read_pixel(device, None, place)), [[255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]]);
		// 판에서 화면으로 옮기고, 멀티샘플 판을 화면에 푼다.
		let (target, _) = painter.create_target([8, 8], &[TextureFormat::Rgba8Unorm], None);
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0, 1.0, 0.0, 1.0]);
		device.end_pass();
		device.blit(&BlitDescriptor::new_color(Some(target), [0, 0, 8, 8], None, [10, 10, 18, 18]));
		assert_eq!([[9, 10], [10, 10], [17, 17], [18, 17]].map(|place| read_pixel(device, None, place)), [[0, 0, 255, 255], [0, 255, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
		let surface = device.create_surface(&SurfaceDescriptor { label: "표본 넷", format: TextureFormat::Rgba8Unorm, size, sample_count: 4 }).expect("표면");
		let source = device.create_render_target(&RenderTargetDescriptor { label: "멀티샘플", colors: &[Some(RenderTargetAttachment::Surface(surface))], depth_stencil: None, resolve_source: None }).expect("판");
		for color in [[1.0, 1.0, 0.0, 1.0], [0.0, 1.0, 1.0, 1.0]] {
			painter.begin_pass(Some(source), LoadAction::Clear, color);
			device.resolve_target(&ResolveDescriptor::new_color(source, None, size));
			assert_eq!(read_pixel(device, None, [3, 20]), color.map(|value: f32| (value * 255.0) as u8));
		}
		device.delete_render_target(source);
		device.delete_surface(surface);
		device.end_frame().expect("프레임");
	}
	// 화면이 없는 프레임(접은 창)도 여닫을 수 있다.
	device.begin_frame([0, 0]).expect("프레임");
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(own_device.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 그리자마자 지운 자원은 GPU 가 다 쓸 때까지 남는다. (그 자리를 새 자원이 바로 받아 덮지 않는다)
//==============================================================================
#[test]
fn deleted_resources_survive_until_the_gpu_is_done() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let painter = Painter::new(device);
	let program = painter.open_program(VERTEX_SOURCE, PLANE_SOURCE);
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
	for step in 0..64usize {
		// 텍스처와 정점 버퍼를 새로 지어 한 화소의 칸에 그리고 바로 지운다.
		let color = [(step * 4) as u8, 255 - (step * 3) as u8, 77, 255];
		let texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&color.repeat(64 * 64)] }), ..TextureDescriptor::new_plane("잠깐", TextureFormat::Rgba8Unorm, [64, 64], sampler) }).expect("텍스처");
		let update = if step % 2 == 0 { BufferUpdate::Rarely } else { BufferUpdate::EveryFrame };
		let buffer = device.create_buffer(&BufferDescriptor::new_filled("잠깐", BufferKind::Vertex, update, &to_bytes(&create_quad(0.0, [1.0; 4])))).expect("버퍼");
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
		let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		select_pipeline(device, program, vertex_input, create_state(), Some(target));
		device.set_vertex_input(Some(vertex_input));
		device.set_viewport([(step % 8) as i32 * 4, (step / 8) as i32 * 4, 4, 4]);
		device.set_texture(0, Some(texture), None);
		device.write_uniform(program, &device.find_uniform(program, "image").expect("유니폼"), UniformValue::Int(1, &[0]));
		device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		device.set_texture(0, None, None);
		device.delete_texture(texture);
		device.delete_vertex_input(vertex_input);
		device.delete_buffer(buffer);
	}
	device.end_pass();
	let mut bytes = vec![0; (SIZE * SIZE * 4) as usize];
	device.read_target(Some(target), 0, FULL_RECT, TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	for step in 0..64usize {
		let place = ((step / 8 * 4 + 2) * SIZE as usize + step % 8 * 4 + 2) * 4;
		assert_eq!(bytes[place..place + 4], [(step * 4) as u8, 255 - (step * 3) as u8, 77, 255], "{} 번째 칸", step);
	}
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(own_device.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 한 프레임에 서술자 풀이 모자라면 새 풀로 이어 간다.
//==============================================================================
#[test]
fn descriptor_pools_grow_inside_a_frame() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let painter = Painter::new(device);
	let program = painter.open_program(SHIFTED_VERTEX_SOURCE, IMAGE_LIST_SOURCE);
	let vertex_input = painter.create_vertex_input(&create_quad(0.0, [1.0; 4]));
	let nearest = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	// 예순네 가지 색과, 자리를 옮기지 않는 0. (정점 셰이더가 읽는다)
	let color_list = (0..64u8).map(|index| [index, index * 2, 64 - index, 85]).chain([[0; 4]]);
	let texture_list: Vec<TextureHandle> = color_list.map(|color| device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&color] }), ..TextureDescriptor::new_plane("한 텍셀", TextureFormat::Rgba8Unorm, [1, 1], nearest) }).expect("텍스처")).collect();
	// 값이 다른 샘플러 스물넷. (읽는 색은 모두 같다)
	let sampler_list: Vec<SamplerHandle> = (0..24).map(|index| device.create_sampler(&SamplerDescriptor { lod_range: [0.0, 1.0 + index as f32], mipmap: MipmapFilter::Nearest, ..nearest }).expect("샘플러")).collect();
	let size = [64u32, 32u32];
	let (target, _) = painter.create_target(size, &[TextureFormat::Rgba8Unorm], None);
	let pick = |step: usize| [step % 64, (step / 64 + step) % 64, (step * 7 + step / 64) % 64];
	device.begin_frame(size).expect("프레임");
	painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
	select_pipeline(device, program, vertex_input, create_state(), Some(target));
	device.set_vertex_input(Some(vertex_input));
	device.write_uniform(program, &device.find_uniform(program, "transform").expect("유니폼"), UniformValue::Float(4, &[1.0, 1.0, 0.0, 0.0]));
	device.write_uniform(program, &device.find_uniform(program, "imageList").expect("유니폼"), UniformValue::Int(1, &(0..16).collect::<Vec<i32>>()));
	// 정점 단계의 집합은 늘 같다. 조각 단계의 것이 바뀌어도 그대로 걸려 있어야 한다.
	device.write_uniform(program, &device.find_uniform(program, "shiftImage").expect("유니폼"), UniformValue::Int(1, &[16]));
	device.set_texture(16, Some(texture_list[64]), None);
	for step in 0..2048usize {
		for (unit, texture) in [0, 1, 5].into_iter().zip(pick(step)) {
			device.set_texture(unit, Some(texture_list[texture]), Some(sampler_list[(step / 8 + unit as usize * (step / 200 + 1)) % 24]));
		}
		device.set_viewport([(step % 64) as i32, (step / 64) as i32, 1, 1]);
		device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
	}
	device.end_pass();
	let mut bytes = vec![0; 2048 * 4];
	device.read_target(Some(target), 0, [0, 0, 64, 32], TextureFormat::Rgba8Unorm, &mut bytes).expect("읽기");
	for (step, pixel) in bytes.chunks_exact(4).enumerate() {
		let sum: usize = pick(step).iter().sum();
		assert_eq!(pixel, [sum.min(255) as u8, (sum * 2).min(255) as u8, (192 - sum).min(255) as u8, 255], "{} 번째 그리기 {:?}", step, pick(step));
	}
	device.end_frame().expect("프레임");
	println!("새 집합 {}", own_device.get_monitor().read_call_counts().descriptor_set_count);
	assert_eq!(own_device.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 한 번에 많이 올려도 되고(앞 명령을 나눠 낸다), 천 프레임을 돌려도 덩어리가 늘지 않는다. (프레임마다 버퍼와 텍스처를 고치고 짓고 지운다)
//==============================================================================
#[test]
fn memory_stays_flat_over_a_thousand_frames() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let painter = Painter::new(device);
	let program = painter.open_program(VERTEX_SOURCE, PLANE_SOURCE);
	let transform = device.find_uniform(program, "transform").expect("유니폼");
	let buffer = device.create_buffer(&BufferDescriptor::new_empty("정점", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).expect("버퍼");
	let fixed_buffer = device.create_buffer(&BufferDescriptor::new_empty("고정 정점", BufferKind::Vertex, BufferUpdate::Rarely, 0)).expect("버퍼");
	let large_buffer = device.create_buffer(&BufferDescriptor::new_empty("큰 정점", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).expect("버퍼");
	let input_list = [buffer, fixed_buffer].map(|buffer| {
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
		device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음")
	});
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let quad_bytes = to_bytes(&create_quad(0.0, [1.0; 4]));
	let large_bytes = vec![7u8; 300 * 1024];
	let texel_bytes = vec![128u8; 64 * 64 * 4];
	let mut sample_list = Vec::new();
	for frame in 0..1000usize {
		device.begin_frame([256, 256]).expect("프레임");
		let color = device.create_texture(&TextureDescriptor::new_target_plane("잠깐의 판", TextureFormat::Rgba8Unorm, [128, 128], sampler)).expect("텍스처");
		let surface = device.create_surface(&SurfaceDescriptor { label: "잠깐의 깊이", format: TextureFormat::Depth24Stencil8, size: [128, 128], sample_count: 1 }).expect("표면");
		let target = device.create_render_target(&RenderTargetDescriptor { label: "잠깐의 판", colors: &[Some(RenderTargetAttachment::new_plane(color))], depth_stencil: Some(RenderTargetAttachment::Surface(surface)), resolve_source: None }).expect("판");
		let texture = device.create_texture(&TextureDescriptor { initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&texel_bytes] }), ..TextureDescriptor::new_plane("잠깐", TextureFormat::Rgba8Unorm, [64, 64], sampler) }).expect("텍스처");
		painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
		device.set_viewport([0, 0, 128, 128]);
		device.set_texture(0, Some(texture), None);
		for draw_index in 0..30 {
			let is_fixed = draw_index % 10 == 9;
			device.write_buffer(if is_fixed { fixed_buffer } else { buffer }, 0, &quad_bytes, true);
			select_pipeline(device, program, input_list[usize::from(is_fixed)], create_state(), Some(target));
			device.set_vertex_input(Some(input_list[usize::from(is_fixed)]));
			device.write_uniform(program, &transform, UniformValue::Float(4, &[0.1, 0.1, draw_index as f32 / 30.0, 0.0]));
			device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
		}
		device.write_buffer(large_buffer, 0, &large_bytes, true);
		device.end_pass();
		device.delete_texture(texture);
		device.delete_render_target(target);
		device.delete_texture(color);
		device.delete_surface(surface);
		device.end_frame().expect("프레임");
		if frame % 100 == 99 {
			sample_list.push(own_device.read_memory_counts());
		}
	}
	println!("백 프레임마다의 덩어리 (메모리의 덩어리, 버퍼, 놓기를 기다리는 것): {:?}", sample_list);
	let (first, last) = (sample_list[2], sample_list[9]);
	assert!(last[0] <= first[0] && last[1] <= first[1] + 1 && last[2] <= first[2] + 40, "{:?}", sample_list);
	assert_eq!(own_device.read_resource_counts(), [0, 0, 3, 2, 0, 0, 1]);
	// 백 메가바이트를 한 프레임에 올린다.
	device.begin_frame([4, 4]).expect("프레임");
	let wide_bytes: Vec<u8> = (0..1024 * 1024u32).flat_map(|index| [(index % 251) as u8, 3, 5, 255]).collect();
	let texture_list: Vec<TextureHandle> = (0..25).map(|_| device.create_texture(&TextureDescriptor { usage: TextureUsage { is_sampled: true, is_render_target: false, is_copied: true, is_mipmap_generated: false }, initial_data: Some(TextureData { format: TextureFormat::Rgba8Unorm, image_list: &[&wide_bytes] }), ..TextureDescriptor::new_plane("넓은 것", TextureFormat::Rgba8Unorm, [1024, 1024], sampler) }).expect("텍스처")).collect();
	let target = device.create_render_target(&RenderTargetDescriptor { label: "넓은 것", colors: &[Some(RenderTargetAttachment::new_plane(texture_list[24]))], depth_stencil: None, resolve_source: None }).expect("판");
	assert_eq!(read_pixel(device, Some(target), [1000, 1023]), [((1023 * 1024 + 1000) % 251) as u8, 3, 5, 255]);
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(own_device.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 그리기가 읽는 중인 버퍼를 일부만, 통째로, 다른 크기로 섞어 고쳐도 내용은 쓴 대로다.
//==============================================================================
#[test]
fn partial_writes_keep_the_rest() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let painter = Painter::new(device);
	let program = painter.open_program(VERTEX_SOURCE, COLOR_SOURCE);
	let quad_bytes = to_bytes(&create_quad(0.0, [1.0; 4]));
	let quad_byte_count = quad_bytes.len();
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let (target, _) = painter.create_target([SIZE, SIZE], &[TextureFormat::Rgba8Unorm], None);
	for update in [BufferUpdate::EveryFrame, BufferUpdate::Rarely] {
		let mut expected_bytes = quad_bytes.clone();
		let buffer = device.create_buffer(&BufferDescriptor { initial_bytes: Some(&quad_bytes), ..BufferDescriptor::new_empty("정점", BufferKind::Vertex, update, quad_byte_count) }).expect("버퍼");
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, 28, false, [(0, VertexFormat::Float3, 0), (1, VertexFormat::Float4, 12)]);
		let vertex_input = device.create_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		for step in 0..60usize {
			painter.begin_pass(Some(target), LoadAction::Clear, [0.0; 4]);
			device.set_viewport(FULL_RECT);
			select_pipeline(device, program, vertex_input, create_state(), Some(target));
			device.set_vertex_input(Some(vertex_input));
			device.draw(&DrawCall { is_indexed: false, first: 0, count: 6, instance_count: 1 });
			if step % 7 == 6 {
				// 통째로 바꾸며 크기도 바꾼다.
				let vertex_count = [6, 12, 9][step % 3];
				expected_bytes = (0..vertex_count * 28).map(|index| (index * 3 + step) as u8 & 0x3F).collect();
				device.write_buffer(buffer, 0, &expected_bytes, true);
			}
			else {
				let byte_offset = step * 20 % (quad_byte_count - 16) / 4 * 4;
				let bytes = [step as u8 & 0x3F; 16];
				expected_bytes[byte_offset..byte_offset + 16].copy_from_slice(&bytes);
				device.write_buffer(buffer, byte_offset, &bytes, false);
			}
			device.end_pass();
			// 읽으면 기다리게 되므로 몇 걸음에 한 번만 본다.
			if step % 5 == 4 {
				let read_bytes = device.read_buffer(buffer);
				let difference_list: Vec<(usize, u8, u8)> = expected_bytes.iter().zip(&read_bytes).enumerate().filter(|(_, (expected, read))| expected != read).map(|(index, (expected, read))| (index, *expected, *read)).collect();
				assert!(read_bytes == expected_bytes, "{:?} 의 {} 번째 걸음: 다른 바이트 {} 개, 처음 여덟 (자리, 바라는 값, 읽은 값) {:?}", update, step, difference_list.len(), &difference_list[..difference_list.len().min(8)]);
			}
		}
	}
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(own_device.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 고치기를 멈춘 작은 버퍼들이 메모리의 덩어리를 붙들지 않는다. (저마다 다른 프레임에 마지막으로 고친 것 백 개)
//==============================================================================
#[test]
fn resting_buffers_do_not_hold_chunks() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let own_device = create_device();
	let device: &dyn GraphicsDevice = &own_device;
	let resting_list: Vec<BufferHandle> = (0..100).map(|_| device.create_buffer(&BufferDescriptor::new_empty("쉬는 것", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).expect("버퍼")).collect();
	let stream_bytes = vec![7u8; 60 * 1024];
	for frame in 0..400usize {
		device.begin_frame([4, 4]).expect("프레임");
		for _ in 0..8 {
			// GPU 가 읽지 않은 버퍼는 그 자리에 덮어쓰므로, 새 자리를 받게 버퍼를 새로 짓는다.
			let stream_buffer = device.create_buffer(&BufferDescriptor::new_empty("흐름", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)).expect("버퍼");
			device.write_buffer(stream_buffer, 0, &stream_bytes, true);
			device.delete_buffer(stream_buffer);
		}
		if let Some(buffer) = resting_list.get(frame) {
			device.write_buffer(*buffer, 0, &[frame as u8; 1000], true);
		}
		device.end_frame().expect("프레임");
	}
	let chunk_count = own_device.read_memory_counts()[1];
	println!("버퍼의 덩어리 {} 개", chunk_count);
	assert!(chunk_count <= 12, "버퍼의 덩어리 {} 개", chunk_count);
	for (frame, buffer) in resting_list.iter().enumerate() {
		assert_eq!(device.read_buffer(*buffer), [frame as u8; 1000], "쉬는 버퍼의 내용");
	}
	assert_eq!(own_device.get_monitor().read_error_count(), 0);
}

//==============================================================================
/// 한도와 형식의 답. (엔진이 갈래를 나누는 것은 맥의 GL 이 되는 것을 모두 덮어야 한다)
//==============================================================================
#[test]
fn limits_and_format_supports_cover_the_engine() {
	let _turn = take_turn();
	let Some(device) = open_bare_device() else {
		return;
	};
	let limits = device.get_limits();
	println!("{} {:?}", device.get_adapter_name(), limits);
	assert!(limits.maximum_texture_size >= 16384 && limits.maximum_fragment_samplers >= 16 && limits.maximum_color_attachments >= 8 && limits.maximum_uniform_block_bytes >= 65536 && limits.maximum_sample_count >= 4 && limits.uniform_offset_alignment <= 256);
	for format in [TextureFormat::R8Unorm, TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgb10A2Unorm, TextureFormat::Rgba16Float, TextureFormat::Rgb8Unorm, TextureFormat::Rgb16Float] {
		let support = device.read_format_support(format);
		assert!(support.is_sampled && support.is_filtered && support.is_render_target && support.is_blended && support.sample_counts.contains(&4), "{:?} {:?}", format, support);
	}
	for format in [TextureFormat::R8Uint, TextureFormat::Rg16Uint, TextureFormat::Rgba16Uint] {
		assert_eq!(device.read_format_support(format), FormatSupport { is_sampled: true, is_render_target: true, ..FormatSupport::default() }, "{:?}", format);
	}
	for format in [TextureFormat::Depth16, TextureFormat::Depth24, TextureFormat::Depth24Stencil8] {
		let support = device.read_format_support(format);
		assert!(support.is_sampled && support.is_compare_filtered && support.is_render_target && !support.is_blended && support.sample_counts.contains(&4), "{:?} {:?}", format, support);
	}
	let support = device.read_format_support(TextureFormat::Rgba32Float);
	assert!(support.is_sampled && support.is_render_target, "{:?}", support);
	assert_eq!(device.read_format_support(TextureFormat::Rgb32Float), FormatSupport::default());
	// 압축은 데스크탑의 GPU 면 BC 를, 모바일과 애플의 GPU 면 ASTC 를 받는다.
	let compressed_list = [vanilla::core::compressedtexture::CompressedTextureFormat::Bc7, vanilla::core::compressedtexture::CompressedTextureFormat::Astc4x4].map(|format| device.read_format_support(TextureFormat::Compressed(format, vanilla::core::colorspace::ColorSpace::Gamma)));
	assert!(compressed_list.iter().any(|support| support.is_sampled && support.is_filtered) && compressed_list.iter().all(|support| !support.is_render_target), "{:?}", compressed_list);
}

//==============================================================================
/// 막 지은 렌더 판의 처음 내용은 WebGL 과 같다. (색 0, 깊이 1, 스텐실 0, 모든 단계와 층과 표본)
//==============================================================================
#[test]
fn fresh_targets_are_cleared() {
	let _turn = take_turn();
	if open_reference().is_none() {
		return;
	}
	let device = create_device();
	let failure_list = check_fresh_targets(&device);
	assert_eq!(device.get_monitor().read_error_count(), 0, "GPU 나 검사 층의 오류");
	assert!(failure_list.is_empty(), "\n{} 가지가 다르다.\n{}", failure_list.len(), failure_list.join("\n"));
}
