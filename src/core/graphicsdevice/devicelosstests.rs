//==============================================================================
//! 그래픽 장치를 잃었다 되살리는 길의 시험. (장치는 검사 장치로 감싼 빈 장치라 GPU 가 없는 기계에서도 돈다, 그림을 견주는 것만 맥의 OpenGL 이다)
//! - 플랫폼의 프레임 고리와 같은 차례로 돌린다. (NativeFrame 의 recover_device, begin_device_frame, update_engine, end_device_frame)
//! - 빈 장치는 짓는 것마다 번호를 1 부터 센다. 그래서 새 장치의 번호가 앞 장치의 것과 늘 겹치고, 옛 손잡이를 거르지 않으면 검사 장치가 살아 있던 것이 지워졌다고 멈춘다.
//==============================================================================
use crate::base::color::Color;
use crate::base::rect::Rect;
use crate::base::vector2::Vector2;
use crate::core::colorspace::ColorSpace;
use crate::core::engine::{Engine, EngineConfiguration, EngineRunner, GraphicContextEvent, GraphicContextEventListener};
use crate::core::glcontext::{read_context_loss, GlContext};
use crate::core::graphic::Graphic;
use crate::core::graphicsdevice::checkdevice::CheckDevice;
use crate::core::graphicsdevice::nulldevice::NullDevice;
use crate::core::graphicsdevice::*;
use crate::core::image::Image;
use crate::core::scene::{Scene, SceneBase};
use crate::platform::nativeframe::{NativeFrame, DEVICE_RETRY_LIMIT};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// 화면의 한 변. (픽셀)
const SIZE: u32 = 64;

//==============================================================================
/// 검사 장치로 감싼 빈 장치. (앞단이 약속을 어기거나 지운 것을 쓰면 멈춘다)
//==============================================================================
fn create_device() -> Box<dyn GraphicsDevice> {
	Box::new(CheckDevice::new(Box::new(NullDevice::new(4))))
}

//==============================================================================
/// 갱신과 그리기를 세는 씬. (그릴 때마다 네모와 그림과 글자를 그린다)
//==============================================================================
struct CountingScene {
	scene_base: SceneBase,
	image: Rc<Image>,
	tick_count: Rc<Cell<u32>>,
	draw_count: Rc<Cell<u32>>,
}

impl Scene for CountingScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn tick(&mut self, time_delta: f64) {
		self.tick_count.set(self.tick_count.get() + 1);
		self.scene_base.tick(time_delta);
	}

	fn draw(&mut self, graphic: &mut Graphic) {
		assert!(!graphic.is_context_lost(), "잃은 동안은 그리기를 부르지 않는다");
		self.draw_count.set(self.draw_count.get() + 1);
		draw_picture(graphic, &self.image);
	}
}

//==============================================================================
/// 엔진이 스스로 쥐는 자원을 고루 쓰는 그림. (묶어 그리기, 그림 텍스처, 섞기 판, 불투명도 층, 뒤 흐림)
//==============================================================================
fn draw_picture(graphic: &mut Graphic, image: &Rc<Image>) {
	graphic.set_fill_color(Color::create_from_bytes(40, 80, 160, 255));
	graphic.draw_rect(Rect::create(0.0, 0.0, 64.0, 64.0));
	graphic.begin_clip_rect(Rect::create(8.0, 8.0, 40.0, 44.0), 6.0);
	graphic.set_blend_mode(crate::core::graphic::BlendMode::Overlay);
	graphic.draw_circle(Vector2::create(20.0, 20.0), 12.0);
	graphic.set_blend_mode(crate::core::graphic::BlendMode::Normal);
	graphic.end_clip_rect();
	graphic.begin_opacity_layer();
	graphic.draw_image(image, Vector2::create(4.0, 4.0), Vector2::create(16.0, 16.0));
	graphic.end_opacity_layer();
	graphic.draw_backdrop_blur(Rect::create(4.0, 30.0, 40.0, 24.0), 5.0, 4.0);
}

//==============================================================================
/// 창 없이 플랫폼의 프레임 고리를 도는 것.
//==============================================================================
struct TestPlatform {
	engine_runner: EngineRunner,
	native_frame: NativeFrame,
	event_list: Rc<RefCell<Vec<GraphicContextEvent>>>,
	_event_listener: GraphicContextEventListener,
	tick_count: Rc<Cell<u32>>,
	draw_count: Rc<Cell<u32>>,
}

impl TestPlatform {
	//==============================================================================
	/// 장치를 끼워 시작하기. (씬이 처음 그려질 때까지 돌린다)
	//==============================================================================
	fn new() -> TestPlatform {
		let (tick_count, draw_count) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
		let scene = CountingScene { scene_base: SceneBase::new(), image: Image::create_from_pixels(4, 4, vec![200; 64]), tick_count: tick_count.clone(), draw_count: draw_count.clone() };
		let mut engine_runner = EngineRunner::new(Engine::new(EngineConfiguration::new()), Box::new(scene));
		let graphic = Graphic::new_with_context(GlContext::new_installed(create_device(), [SIZE, SIZE]), false, ColorSpace::Gamma).expect("그래픽");
		engine_runner.attach_graphic(graphic);
		let event_list = Rc::new(RefCell::new(Vec::new()));
		let received_list = event_list.clone();
		let event_listener: GraphicContextEventListener = Rc::new(RefCell::new(move |event| received_list.borrow_mut().push(event)));
		engine_runner.engine.add_graphic_context_event_listener(&event_listener);
		let mut platform = TestPlatform { engine_runner, native_frame: NativeFrame::new(), event_list, _event_listener: event_listener, tick_count, draw_count };
		platform.native_frame.resize(&mut platform.engine_runner, SIZE, SIZE, 1.0, 0.0);
		platform.engine_runner.apply_pending_scenes();
		for _ in 0..200 {
			platform.run_frame(|| unreachable!("잃지 않았다")).expect("프레임");
			if platform.draw_count.get() > 0 {
				return platform;
			}
			std::thread::sleep(std::time::Duration::from_millis(10));
		}
		panic!("씬이 그려지지 않았다");
	}

	//==============================================================================
	/// 한 프레임. (데스크탑의 update_frame 과 같은 차례)
	//==============================================================================
	fn run_frame(&mut self, create_device: impl FnOnce() -> Result<Box<dyn GraphicsDevice>, String>) -> Result<(), String> {
		self.native_frame.recover_device(&self.engine_runner, create_device)?;
		self.native_frame.begin_device_frame(&self.engine_runner, SIZE, SIZE);
		self.native_frame.update_engine(&mut self.engine_runner);
		self.native_frame.present_render_scaled(&self.engine_runner, SIZE, SIZE);
		self.native_frame.end_device_frame(&self.engine_runner);
		Ok(())
	}

	//==============================================================================
	/// 지금 장치를 잃게 하기. (다음에 프레임을 열거나 닫을 때 드러난다)
	//==============================================================================
	fn lose_device(&self) {
		assert!(self.engine_runner.get_graphic().expect("그래픽").get_gl().expect_installed().get_device().lose_device());
	}
}

//==============================================================================
/// 잃으면 Lost 를 한 번 알리고, 두 번 실패하는 동안 그리지 않고 갱신만 하고, 지어지면 Restored 를 한 번 알리고 이어 그린다.
//==============================================================================
#[test]
fn lost_device_is_replaced_after_failures() {
	let mut platform = TestPlatform::new();
	let loss_count = read_context_loss().1;
	for round in 1..=2 {
		let (tick_count, draw_count) = (platform.tick_count.get(), platform.draw_count.get());
		platform.event_list.borrow_mut().clear();
		platform.lose_device();
		// 프레임을 열다 드러난다. 그 프레임부터 그리지 않는다.
		platform.run_frame(|| unreachable!("아직 잃은 것을 모른다")).expect("프레임");
		assert_eq!(read_context_loss(), (true, loss_count + round));
		for attempt in 1..=2 {
			platform.run_frame(|| Err(format!("드라이버가 아직 없다 {}", attempt))).expect("다시 해 본다");
			assert_eq!(*platform.event_list.borrow(), [GraphicContextEvent::Lost], "Lost 는 한 번이다");
		}
		assert_eq!((platform.tick_count.get(), platform.draw_count.get()), (tick_count + 3, draw_count), "갱신은 돌고 그리지는 않는다");
		platform.run_frame(|| Ok(create_device())).expect("되살리기");
		assert_eq!(*platform.event_list.borrow(), [GraphicContextEvent::Lost, GraphicContextEvent::Restored]);
		assert_eq!(read_context_loss(), (false, loss_count + round));
		for _ in 0..2 {
			platform.run_frame(|| unreachable!("되살아났다")).expect("프레임");
		}
		assert_eq!(platform.draw_count.get(), draw_count + 3);
		assert_eq!(platform.event_list.borrow().len(), 2);
	}
}

//==============================================================================
/// 새 장치로 엔진의 자원을 짓지 못하면 되살린 것으로 치지 않고, 한도까지 되지 않으면 까닭을 준다.
//==============================================================================
#[test]
fn recovery_gives_up_with_a_reason() {
	let mut platform = TestPlatform::new();
	platform.lose_device();
	platform.run_frame(|| unreachable!("아직 잃은 것을 모른다")).expect("프레임");
	let attempt_count = Cell::new(0);
	let error = loop {
		let result = platform.run_frame(|| {
			attempt_count.set(attempt_count.get() + 1);
			// 짓기는 되지만 이미 잃은 장치도 있다. (드라이버가 바뀌는 사이)
			Err(String::from("GPU 가 없다"))
		});
		if let Err(error) = result {
			break error;
		}
	};
	assert_eq!(attempt_count.get(), DEVICE_RETRY_LIMIT);
	assert!(error.contains("GPU 가 없다") && error.contains("120 번"), "{}", error);
	assert_eq!(*platform.event_list.borrow(), [GraphicContextEvent::Lost]);
}

//==============================================================================
/// 지어지기는 해도 곧바로 다시 잃는 장치는 되살아난 것으로 치지 않아, 짓고 잃기를 끝없이 되풀이하지 않는다.
//==============================================================================
#[test]
fn recovery_gives_up_on_devices_lost_right_away() {
	let mut platform = TestPlatform::new();
	platform.lose_device();
	platform.run_frame(|| unreachable!("아직 잃은 것을 모른다")).expect("프레임");
	let restored_count = (0..DEVICE_RETRY_LIMIT * 2).take_while(|_| platform.run_frame(|| {
		let device = create_device();
		assert!(device.lose_device());
		Ok(device)
	}).is_ok()).count();
	assert_eq!(restored_count as u32, DEVICE_RETRY_LIMIT);
	assert_eq!(platform.event_list.borrow().len() as u32, DEVICE_RETRY_LIMIT * 2 + 1);
}

//==============================================================================
/// 앞 장치와 잃은 동안의 손잡이를 어디에 넘겨도 멈추지 않고, 번호가 같은 새 자원을 건드리지 않는다.
//==============================================================================
#[test]
fn old_handles_do_nothing() {
	// 화면에서 텍스처로 옮기려고 멀티샘플이 아닌 화면으로 짓는다.
	let create_device = || Box::new(CheckDevice::new(Box::new(NullDevice::new(1))));
	let gl = GlContext::new_installed(create_device(), [SIZE, SIZE]);
	let gl: &GlContext = &gl;
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let create_all = || {
		let texture = gl.create_device_texture(&TextureDescriptor::new_target_plane("색", TextureFormat::Rgba8Unorm, [4, 4], sampler)).expect("텍스처");
		let surface = gl.create_device_surface(&SurfaceDescriptor { label: "깊이", format: TextureFormat::Depth24Stencil8, size: [4, 4], sample_count: 1 }).expect("표면");
		let target = gl.create_device_render_target(&RenderTargetDescriptor { label: "판", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: Some(RenderTargetAttachment::Surface(surface)), resolve_source: None }).expect("판");
		let buffer = gl.create_device_buffer(&BufferDescriptor { label: "정점", kind: BufferKind::Vertex, update: BufferUpdate::Rarely, byte_count: 32, initial_bytes: Some(&[1; 32]) }).expect("버퍼");
		let mut builder = VertexInputBuilder::new();
		builder.add_buffer(buffer, 8, false, [(0, VertexFormat::Float2, 0)]);
		let vertex_input = gl.create_device_vertex_input(&builder.get_descriptor()).expect("정점 묶음");
		let program = gl.create_device_program(&ProgramDescriptor { label: "시험", vertex_source: "#version 300 es\nlayout(location = 0) in vec2 vertexPosition;\nvoid main() {\n\tgl_Position = vec4(vertexPosition, 0.0, 1.0);\n}\n", fragment_source: "#version 300 es\nprecision highp float;\nuniform vec4 tint;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = tint;\n}\n", attribute_locations: &[], uniform_blocks: &[], is_deferred: false }).expect("프로그램");
		let front_buffer = unsafe { gl.create_buffer() }.expect("GL 식 버퍼");
		unsafe {
			gl.bind_buffer(glow::ARRAY_BUFFER, Some(front_buffer));
			gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &[2; 16], glow::STATIC_DRAW);
		}
		(texture, surface, target, buffer, vertex_input, program, front_buffer, gl.create_device_sampler(&sampler).expect("샘플러"))
	};
	// 손잡이 하나로 부를 수 있는 것을 모두 부른다.
	let use_all = |(texture, surface, target, buffer, vertex_input, program, front_buffer, sampler_handle): (TextureHandle, SurfaceHandle, RenderTargetHandle, BufferHandle, VertexInputHandle, ProgramHandle, BufferHandle, SamplerHandle)| unsafe {
		let region = TextureRegion { level: 0, layer: 0, origin: [0, 0], size: [4, 4] };
		gl.write_device_texture(texture, &region, TextureFormat::Rgba8Unorm, &[0; 64], 16);
		gl.set_device_texture_sampler(texture, &sampler);
		gl.generate_device_texture_mipmap(texture);
		gl.active_texture(glow::TEXTURE0);
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.bind_sampler(0, Some(sampler_handle));
		gl.write_device_buffer(buffer, 0, &[3; 32], true);
		gl.write_device_buffer(front_buffer, 0, &[3; 4], false);
		gl.bind_buffer(glow::ARRAY_BUFFER, Some(front_buffer));
		gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, &[4; 8]);
		assert_eq!(gl.read_device_surface_sample_count(surface), 1);
		let _ = gl.check_device_render_target(target);
		gl.set_device_render_target_view(target, 0, Some(&TextureView { texture, level: 0, layer: 0 }));
		gl.use_program(Some(program));
		let location = gl.find_device_uniform(program, "tint");
		gl.uniform_4_f32(location.as_ref(), 1.0, 0.0, 0.0, 1.0);
		assert!(gl.is_device_program_built(program));
		let _ = gl.finish_device_program(program);
		let _ = (gl.find_device_attribute(program, "vertexPosition"), gl.list_device_integer_attributes(program));
		gl.set_device_vertex_input(Some(vertex_input));
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
		gl.viewport(0, 0, 4, 4);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		gl.draw_arrays(glow::TRIANGLES, 0, 3);
		let mut bytes = [0; 64];
		let _ = gl.read_device_target(crate::core::glcontext::ReadSource::Target(Some(target)), 0, [0, 0, 4, 4], TextureFormat::Rgba8Unorm, &mut bytes);
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.copy_device_target_to_texture(crate::core::glcontext::ReadSource::Target(None), [0, 0], texture, &region);
		assert_eq!(gl.read_device_buffer(front_buffer).len() % 16, 0);
		gl.finish();
	};
	let delete_all = |(texture, surface, target, buffer, vertex_input, program, front_buffer, sampler_handle): (TextureHandle, SurfaceHandle, RenderTargetHandle, BufferHandle, VertexInputHandle, ProgramHandle, BufferHandle, SamplerHandle)| {
		gl.delete_device_render_target(target);
		gl.delete_device_surface(surface);
		gl.delete_device_vertex_input(vertex_input);
		gl.delete_device_buffer(buffer);
		gl.delete_device_buffer(front_buffer);
		gl.delete_device_program(program);
		gl.delete_device_sampler(sampler_handle);
		gl.delete_device_texture(texture);
	};
	let run_frame = |draw: &dyn Fn()| {
		gl.begin_device_frame([SIZE, SIZE]);
		draw();
		gl.end_device_frame();
	};
	let first = create_all();
	run_frame(&|| use_all(first));
	// 유니폼이 둘인 프로그램. 뒤엣것의 번호는 유니폼이 하나인 새 프로그램에 없는 것이라, 거르지 않으면 검사 장치가 멈춘다.
	let wide_program = gl.create_device_program(&ProgramDescriptor { label: "유니폼 둘", vertex_source: "#version 300 es\nuniform vec4 offset;\nvoid main() {\n\tgl_Position = offset;\n}\n", fragment_source: "#version 300 es\nprecision highp float;\nuniform vec4 tint;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = tint;\n}\n", attribute_locations: &[], uniform_blocks: &[], is_deferred: false }).expect("프로그램");
	let first_location_list = ["offset", "tint"].map(|name| gl.find_device_uniform(wide_program, name).expect("유니폼"));
	assert!(first_location_list[0] != first_location_list[1]);
	assert!(gl.expect_installed().get_device().lose_device());
	// 닫을 때 드러난다. 그 뒤로는 무엇을 불러도 된다.
	run_frame(&|| use_all(first));
	assert!(gl.is_context_lost());
	let screen_signature = gl.read_device_target_signature(None);
	assert_eq!(screen_signature.colors[0], Some(TextureFormat::Rgba8Unorm), "잃은 동안에도 화면의 꼴은 안다");
	let program_descriptor = ProgramDescriptor { label: "시험", vertex_source: "", fragment_source: "", attribute_locations: &[], uniform_blocks: &[], is_deferred: false };
	let lost_program = gl.create_device_program(&program_descriptor).expect("잃은 동안의 프로그램은 끝낼 때 실패한다");
	assert!(gl.is_device_program_built(lost_program) && gl.finish_device_program(lost_program).is_err());
	let lost = create_all();
	run_frame(&|| {
		use_all(first);
		use_all(lost);
	});
	assert!(first.0 != lost.0 && first.2 != lost.2);

	gl.discard_lost_device();
	gl.replace_installed_device(create_device());
	assert!(!gl.is_context_lost());
	let second = create_all();
	assert!(second.0 != first.0 && second.0 != lost.0, "이름이 겹치지 않는다");
	run_frame(&|| {
		use_all(second);
		use_all(first);
		use_all(lost);
		use_all(second);
		// 새 프로그램이 묶인 채 앞 장치의 자리에 쓴다.
		for location in &first_location_list {
			unsafe {
				gl.uniform_4_f32(Some(location), 1.0, 1.0, 1.0, 1.0);
			}
		}
	});
	delete_all(first);
	delete_all(lost);
	// 검사 장치는 지운 것을 쓰면 멈춘다. 새것이 그대로 살아 있다.
	run_frame(&|| use_all(second));
	assert!(gl.check_device_render_target(second.2).is_ok() && gl.check_device_render_target(first.2).is_err());
	// 앞 장치의 텍스처를 붙인 판은 지어지지만 그릴 수 없다고 답한다.
	let mixed_target = gl.create_device_render_target(&RenderTargetDescriptor { label: "섞인 판", colors: &[Some(RenderTargetAttachment::new_plane(first.0))], depth_stencil: None, resolve_source: None }).expect("판");
	assert!(gl.check_device_render_target(mixed_target).is_err());
	delete_all(second);
}

//==============================================================================
/// 거듭 잃어도 이름의 칸과 한도의 기억이 늘지 않는다.
//==============================================================================
#[test]
fn repeated_losses_do_not_grow() {
	let mut platform = TestPlatform::new();
	let read_sizes = |platform: &TestPlatform| platform.engine_runner.get_graphic().expect("그래픽").get_gl().expect_installed().get_device().read_memory_sizes();
	let mut size_list = Vec::new();
	for _ in 0..50 {
		platform.lose_device();
		platform.run_frame(|| unreachable!("아직 잃은 것을 모른다")).expect("프레임");
		platform.run_frame(|| Ok(create_device())).expect("되살리기");
		platform.run_frame(|| unreachable!("되살아났다")).expect("프레임");
		size_list.push(read_sizes(&platform));
	}
	assert_eq!(size_list[1], size_list[49], "{:?}", size_list);
	assert_eq!(size_list[49][1], 1, "같은 한도는 하나만 둔다");
}

//==============================================================================
/// 되살린 뒤의 그림이 잃기 앞과 바이트까지 같다. (맥의 OpenGL 을 끼워, 그림 텍스처와 글자 아틀라스와 섞기 판과 뒤 흐림과 3D 뷰까지)
/// - 3D 뷰의 렌더러와 배율 판은 컴포넌트가 스스로 지은 것이라 스스로 다시 짓고, 메시는 게임의 몫이라 시험이 다시 짓는다.
//==============================================================================
#[cfg(target_os = "macos")]
#[test]
fn restored_pictures_are_identical() {
	use crate::core::glstatecache::tests::{create_surfaceless_opengl, load_current_opengl};
	use crate::core::graphicsdevice::gldevice::GlDevice;
	use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
	use crate::{create_sphere_geometry, Matrix4, MeshBuilder, NodeTree, ToonDrawOptions, ToonDrawQueue, ToonPartOptions, ToonView3D, Vector3};
	let gl = GlContext::new_installed(Box::new(CheckDevice::new(Box::new(GlDevice::new(create_surfaceless_opengl().expect("창 없는 GL"))))), [SIZE, SIZE]);
	let mut graphic = Graphic::new_with_context(gl.clone(), false, ColorSpace::Gamma).expect("그래픽");
	graphic.get_text_string_texture_cache().set_default_font(false, std::fs::read("backends/testscenes/fonts/BlockLetters.ttf").expect("글꼴")).expect("글꼴");
	let generated_image = Image::create_from_pixels(16, 16, (0..1024u32).map(|index| (index * 37 % 251) as u8 | if index % 4 == 3 { 128 } else { 0 }).collect());
	let file_image = Image::load(std::path::Path::new("examples/assets/atlas/icons.png")).expect("그림");
	let mut node_tree = NodeTree::new();
	let view_id = node_tree.create_child(node_tree.get_root_id(), "view");
	node_tree[view_id].set_pivot(crate::Pivot::TOP_LEFT);
	node_tree[view_id].set_local_position(Vector2::create(34.0, 34.0));
	node_tree[view_id].set_content_size(Vector2::create(28.0, 28.0));
	let view = node_tree[view_id].add_component(ToonView3D::new());
	view.set_render_scale(0.5);
	view.get_camera_mut().look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_sphere_geometry(0.8, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#f0b080", ToonPartOptions::default());
	let (mesh_arrays, mut mesh_slot) = (builder.read_arrays(), None);
	view.set_draw_callback(Some(Box::new(move |renderer, camera, _screen_rect, gl, _output| {
		let loss_count = read_context_loss().1;
		if mesh_slot.as_ref().is_none_or(|(mesh_loss_count, _)| *mesh_loss_count != loss_count) {
			mesh_slot = Some((loss_count, renderer.create_mesh(gl, &mesh_arrays).expect("메시")));
		}
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&mesh_slot.as_ref().expect("메시").1, &Matrix4::create_identity(), ToonDrawOptions::default());
		queue.draw(gl, renderer, camera);
	})));
	let mut draw = |graphic: &mut Graphic| {
		let gl: &GlContext = &gl;
		let mut render_target = RenderTarget::new(gl, SIZE as i32, SIZE as i32, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("판");
		gl.begin_device_frame([SIZE, SIZE]);
		render_target.bind(gl);
		graphic.apply_settings(SIZE as i32, SIZE as i32);
		draw_picture(graphic, &generated_image);
		graphic.draw_image(&file_image, Vector2::create(30.0, 2.0), Vector2::create(32.0, 32.0));
		graphic.set_fill_color(Color::white());
		graphic.draw_fill_text("Ab1", 24.0, 56.0);
		node_tree.draw_node(view_id, graphic);
		graphic.end_frame();
		let pixels = render_target.read_pixels(gl, 0).2;
		gl.end_device_frame();
		render_target.destroy(gl);
		pixels
	};
	let expected = draw(&mut graphic);
	assert!(expected.chunks_exact(4).collect::<std::collections::HashSet<_>>().len() > 40, "그림이 비지 않았다");
	let center_index = (48 * SIZE as usize + 48) * 4;
	assert!(expected[center_index] as i32 > expected[center_index + 2] as i32 + 40, "3D 뷰의 공이 그려졌다 {:?}", &expected[center_index..center_index + 4]);
	assert!(!generated_image.has_pixels() && !file_image.has_pixels(), "올린 뒤 놓았다");
	for _ in 0..2 {
		gl.expect_installed().lose();
		assert!(gl.is_context_lost());
		graphic.discard_batch_for_context_loss();
		gl.discard_lost_device();
		gl.replace_installed_device(Box::new(CheckDevice::new(Box::new(GlDevice::new(load_current_opengl())))));
		graphic.restore_context_resources().expect("다시 짓기");
		assert!(draw(&mut graphic) == expected, "되살린 그림이 다르다");
	}
}
