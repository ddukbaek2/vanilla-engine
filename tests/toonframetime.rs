//==============================================================================
//! 툰 프레임 시각의 엔진 시험. (원본 tests/graphics3d/toonframetimechrome.test.mjs 의 엔진이 있는 몫, 엔진 없는 몫은 툰 묶음 단위 시험 frame_time_reaches_shader_without_engine)
//! - 엔진이 있으면 ToonDrawQueue 의 그리기가 엔진 시각(TimeManager::get_time)을 렌더러의 프레임 시각으로 넘긴다.
//!   (원본은 엔진을 돌려 300 ms 기다리고, 여기는 엔진 시간 관리자를 0.2 초 나아가게 한다)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 32 x 32 프레임버퍼에 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test toonframetime
//==============================================================================
use vanilla::{create_box_geometry, Engine, EngineConfiguration, Matrix4, MeshBuilder, ToonDrawOptions, ToonDrawQueue, ToonMaterial, ToonMaterialChunks, ToonPartOptions, ToonRenderer, Vector3};

/// 찍는 크기. (원본 캔버스와 같다)
const SIZE: i32 = 32;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	let (framebuffer, color_texture, depth_renderbuffer) = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE, SIZE);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		gl.viewport(0, 0, SIZE, SIZE);
		gl.clear_color(0.0, 0.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		(framebuffer, color_texture, depth_renderbuffer)
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(4.0, 4.0, 0.2), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("모형");
	let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("frameTimeProbe"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.isUnlit = true; surface.baseColor = vec3(fract(frameTime)); }"), ..ToonMaterialChunks::default() });
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.8, 1.0, 0.1, 10.0);
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { material: Some(&material), receives_shadow: false, ..ToonDrawOptions::default() });
	renderer.set_frame_time(3.5);
	// 엔진이 돈 것처럼 시간 관리자를 나아가게 한다. (첫 update 는 시작점, 둘째에서 0.2 초)
	{
		let mut time_manager = engine.get_time_manager_mut();
		time_manager.update(10.0);
		time_manager.update(10.2);
	}
	queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
	let engine_time = engine.get_time_manager().get_time();
	let queue_time = renderer.get_frame_time();
	let error = unsafe { gl.get_error() };
	println!("  엔진 시각 {}, 그리기 줄 뒤 렌더러 프레임 시각 {}", engine_time, queue_time);
	check(&mut check_count, engine_time > 0.0 && (queue_time - engine_time).abs() < 1e-9, &format!("엔진이 있으면 그리기 줄이 엔진 시각을 넘김 ({}, {})", engine_time, queue_time));
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	drop(queue);
	renderer.delete_mesh(gl, mesh);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 프레임 시각 엔진 시험 통과 ({} 검사)", check_count);
}
