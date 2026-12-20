//==============================================================================
//! 툰 해 방향 덮기와 꼭짓점 그늘의 찍기 시험. (원본 tests/graphics3d/toonsunvertexchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 구를 화면 세 칸에 하나씩 그린다.
//!   바탕빛(하늘, 땅)과 채움 빛은 0 이라 몸 색은 해가 주는 확산 몫뿐이다.
//! - 끈 값은 화소가 그대로다: 덮을 방향 None, 길이 0, 수가 아닌 방향, 문턱 배 0, 확산 세기 0, 0 아래 확산 세기, 채널 None 은 주지 않은 그리기와 같다. 무늬 칸 값만 다른 모형도 끈 그리기는 같다.
//!   (원본의 '채널이 아닌 이름' 칸은 러스트에서 타입이 막으니 0 아래 확산 세기로 본다)
//! - 꼭짓점 그늘 문턱: 무늬 칸 [1, 0, 0.5, 0.25] 의 채널 X 와 배 0.3 은 shade_offset 0.3, Y 는 -0.3, W 와 배 0.4 는 -0.2, Z 는 0 과 화소가 같다. ((채널 x 2 - 1) x 배)
//! - 꼭짓점 확산 세기: k = mix(1, 채널, 세기) 가 0 이면(채널 Y, 세기 1) 해가 옆에 있어도 구 화소가 모두 바탕색 c 다. 채널 Z 세기 1 과 채널 Y 세기 0.5 는 둘 다 k = 0.5 라 화소가 같다.
//! - 해 방향 덮기: 월드 공간 Replace 는 장면 해를 그 방향으로 둔 그리기와 화소가 같다. (하이라이트와 림을 켠 채로, 그림자 맵은 진짜 해 그대로라 그림자 없는 장면에서 본다)
//!   모형 공간은 돌린 모형의 행렬 3x3 을 곱한 월드 방향과 같고, 모형을 돌리면 밝은 쪽이 같이 돈다. 카메라 공간은 보기 돌림의 전치를 곱한 월드 방향과 같다.
//!   Add 는 장면 해 방향(길이 1)에 덮을 방향을 더해 정규화한 방향의 해와 같고, 더해 0 이 되면 장면 해 그대로다.
//! - 해를 앞에서 덮은 가운데 화소는 c 다. (감마 색 공간에서 확산 몫 1)
//! - GL 오류가 없다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonsunvertex
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonMesh, ToonPartOptions, ToonRenderer, ToonSunDirectionBlend, ToonSunDirectionSpace, ToonVertexDetailChannel, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 480;
/// 찍는 높이.
const HEIGHT: usize = 200;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// 칸 번호. (칸 0, 1, 2 는 x 0 ~ 179, 180 ~ 299, 300 ~ 479)
//==============================================================================
fn read_column(pixel_x: usize) -> usize {
	if pixel_x < 180 {
		0
	}
	else if pixel_x < 300 {
		1
	}
	else {
		2
	}
}

//==============================================================================
/// 칸마다 다른 화소 수. (RGB 가운데 하나라도 다르면 다른 화소)
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> [u32; 3] {
	let mut different_counts = [0u32; 3];
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
				different_counts[read_column(pixel_x)] += 1;
			}
		}
	}
	different_counts
}

//==============================================================================
/// 한 화소의 RGB. (읽은 프레임버퍼의 줄 차례, 원본 readPixels 와 같다)
//==============================================================================
fn read_pixel(pixels: &[u8], pixel_x: usize, pixel_y: usize) -> [f64; 3] {
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	[pixels[index] as f64, pixels[index + 1] as f64, pixels[index + 2] as f64]
}

/// 칸 하나의 구 화소 범위. (구 화소 수, 채널마다 가장 작은 값과 큰 값)
struct SphereRange {
	sphere_count: usize,
	minimum: [f64; 3],
	maximum: [f64; 3],
}

//==============================================================================
/// 칸 하나의 구 화소 범위. (바탕과 같은 화소는 뺀다)
//==============================================================================
fn read_sphere_range(plain: &[u8], adjusted: &[u8], column: usize) -> SphereRange {
	let background = [plain[0], plain[1], plain[2]];
	let mut range = SphereRange { sphere_count: 0, minimum: [255.0; 3], maximum: [0.0; 3] };
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if read_column(pixel_x) != column || (plain[index] == background[0] && plain[index + 1] == background[1] && plain[index + 2] == background[2]) {
				continue;
			}
			range.sphere_count += 1;
			for channel in 0..3 {
				range.minimum[channel] = range.minimum[channel].min(adjusted[index + channel] as f64);
				range.maximum[channel] = range.maximum[channel].max(adjusted[index + channel] as f64);
			}
		}
	}
	range
}

//==============================================================================
/// 화소가 셈한 값과 채널마다 1 안인지.
//==============================================================================
fn is_near(pixel: [f64; 3], expected: [f64; 3]) -> bool {
	(0..3).all(|channel| (pixel[channel] - expected[channel]).abs() <= 1.0)
}

//==============================================================================
/// 화소를 글로. (정수면 정수, 아니면 소수 한 자리, 원본 formatPixel 과 같다)
//==============================================================================
fn format_pixel(pixel: [f64; 3]) -> String {
	let format_value = |value: f64| if value.fract() == 0.0 { format!("{}", value) } else { format!("{:.1}", value) };
	format!("({}, {}, {})", format_value(pixel[0]), format_value(pixel[1]), format_value(pixel[2]))
}

//==============================================================================
/// 칸마다 다른 화소 수를 글로.
//==============================================================================
fn format_counts(counts: [u32; 3]) -> String {
	format!("{}, {}, {}", counts[0], counts[1], counts[2])
}

//==============================================================================
/// 칸의 모형 행렬. (x -1.6, 0, 1.6 에 옮기고 angle 이 0 이 아니면 y 축으로 돌림)
//==============================================================================
fn read_column_matrix(index: usize, angle: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(-1.6 + 1.6 * index as f64, 0.0, 0.0);
	if angle != 0.0 {
		matrix.multiply(&Matrix4::create_rotation_y(angle));
	}
	matrix
}

//==============================================================================
/// 모형 행렬 3x3 x 방향. (열 차례 행렬)
//==============================================================================
fn transform_direction(matrix: &Matrix4, direction: [f64; 3]) -> [f64; 3] {
	let elements = matrix.get_elements();
	[0, 1, 2].map(|row| elements[row] as f64 * direction[0] + elements[4 + row] as f64 * direction[1] + elements[8 + row] as f64 * direction[2])
}

//==============================================================================
/// 길이 1 로.
//==============================================================================
fn normalize(direction: [f64; 3]) -> [f64; 3] {
	let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
	direction.map(|value| value / length)
}

//==============================================================================
/// 해 방향 덮기를 더한 꼴. (base 위에 방향, 공간, 합치기)
//==============================================================================
fn sun<'a>(base: ToonDrawOptions<'a>, direction: [f64; 3], space: ToonSunDirectionSpace, blend: ToonSunDirectionBlend) -> ToonDrawOptions<'a> {
	ToonDrawOptions { sun_direction_override: Some(direction), sun_direction_space: space, sun_direction_blend: blend, ..base }
}

/// 프레임 하나를 찍는 데 쓰는 것. (GL, 프레임버퍼, 투영)
struct FrameTarget<'a> {
	gl: &'a GlContext,
	framebuffer: GlFramebuffer,
	projection_matrix: Matrix4,
}

//==============================================================================
/// 한 프레임을 찍는다. (같은 모형을 칸마다 꼴 하나씩, 하이라이트, 림, 바깥선 없이 확산 몫만인 꼴 위에 덮은 꼴로)
//==============================================================================
fn read_frame(target: &FrameTarget, renderer: &mut ToonRenderer, mesh: &ToonMesh, options_list: &[ToonDrawOptions; 3], view_matrix: &Matrix4, angles: [f64; 3]) -> Vec<u8> {
	let gl = target.gl;
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.2, 0.25, 0.3, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, view_matrix, &target.projection_matrix);
	for (index, options) in options_list.iter().enumerate() {
		renderer.draw_mesh(gl, mesh, &read_column_matrix(index, angles[index]), *options);
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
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
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH as i32, HEIGHT as i32);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		(framebuffer, color_texture, depth_renderbuffer)
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let geometry = create_sphere_geometry(0.62, 48, 24, std::f64::consts::PI);
	let mut plain_builder = MeshBuilder::new();
	plain_builder.add_part(&geometry, &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	let plain_mesh = renderer.create_mesh(gl, &plain_builder.read_arrays()).expect("구 모형");
	let mut detail_builder = MeshBuilder::new();
	detail_builder.add_part(&geometry, &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: true, detail: [1.0, 0.0, 0.5, 0.25], ..ToonPartOptions::default() });
	let detail_mesh = renderer.create_mesh(gl, &detail_builder.read_arrays()).expect("무늬 칸 구 모형");
	let front_view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let back_view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, -4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let target = FrameTarget { gl, framebuffer, projection_matrix: Matrix4::create_perspective(0.6, WIDTH as f64 / HEIGHT as f64, 0.1, 50.0) };
	// 하이라이트, 림, 바깥선 없이 확산 몫만. (칸마다 꼴을 덮어 준다)
	let plain = ToonDrawOptions { specular_scale: 0.0, rim_scale: 0.0, has_outline: false, ..ToonDrawOptions::default() };
	let lit = ToonDrawOptions { specular_scale: 1.0, rim_scale: 1.0, ..plain };
	let offset_channel = |channel: ToonVertexDetailChannel, scale: f64| ToonDrawOptions { vertex_shade_offset_channel: Some(channel), vertex_shade_offset_scale: scale, ..plain };
	let shade_offset = |shade_offset: f64| ToonDrawOptions { shade_offset, ..plain };
	let diffuse_channel = |channel: ToonVertexDetailChannel, strength: f64| ToonDrawOptions { vertex_diffuse_channel: Some(channel), vertex_diffuse_strength: strength, ..plain };
	let world = ToonSunDirectionSpace::World;
	let replace = ToonSunDirectionBlend::Replace;
	let add = ToonSunDirectionBlend::Add;
	let read = |renderer: &mut ToonRenderer, mesh: &ToonMesh, options_list: [ToonDrawOptions; 3]| read_frame(&target, renderer, mesh, &options_list, &front_view_matrix, [0.0; 3]);
	// 해는 오른쪽 옆에서. (가운데 화소가 그늘 경계)
	renderer.set_light([-1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let plain_frame = read(&mut renderer, &plain_mesh, [plain, plain, plain]);
	let detail_plain = read(&mut renderer, &detail_mesh, [plain, plain, plain]);
	let off_first = read(&mut renderer, &detail_mesh, [ToonDrawOptions { sun_direction_override: None, ..plain }, offset_channel(ToonVertexDetailChannel::X, 0.0), diffuse_channel(ToonVertexDetailChannel::Y, 0.0)]);
	let off_second = read(&mut renderer, &detail_mesh, [diffuse_channel(ToonVertexDetailChannel::Y, -1.0), sun(plain, [0.0, 0.0, 0.0], ToonSunDirectionSpace::Object, replace), sun(plain, [f64::NAN, 0.0, 1.0], ToonSunDirectionSpace::Object, replace)]);
	// 꼭짓점 그늘 문턱.
	let offset_on = read(&mut renderer, &detail_mesh, [offset_channel(ToonVertexDetailChannel::X, 0.3), offset_channel(ToonVertexDetailChannel::Y, 0.3), offset_channel(ToonVertexDetailChannel::W, 0.4)]);
	let offset_reference = read(&mut renderer, &detail_mesh, [shade_offset(0.3), shade_offset(-0.3), shade_offset(-0.2)]);
	let offset_half = read(&mut renderer, &detail_mesh, [offset_channel(ToonVertexDetailChannel::Z, 0.3), plain, plain]);
	// 꼭짓점 확산 세기.
	let diffuse_on = read(&mut renderer, &detail_mesh, [diffuse_channel(ToonVertexDetailChannel::Y, 1.0), diffuse_channel(ToonVertexDetailChannel::Z, 1.0), diffuse_channel(ToonVertexDetailChannel::Y, 0.5)]);
	let diffuse_half_reference = read(&mut renderer, &detail_mesh, [diffuse_channel(ToonVertexDetailChannel::Y, 1.0), diffuse_channel(ToonVertexDetailChannel::Z, 1.0), diffuse_channel(ToonVertexDetailChannel::Z, 1.0)]);
	let diffuse_one = read(&mut renderer, &detail_mesh, [diffuse_channel(ToonVertexDetailChannel::X, 1.0), plain, plain]);
	// 해 방향 덮기: 월드 공간 Replace. (하이라이트와 림을 켠다)
	let diagonal_sun = [-0.6, -0.5, -0.62];
	let world_override = read(&mut renderer, &plain_mesh, [sun(lit, diagonal_sun, world, replace), sun(lit, diagonal_sun, world, replace), plain]);
	// 해 방향 덮기: 모형 공간. (칸 0, 1 은 돌린 모형, 칸 2 는 돌리지 않은 모형)
	let object_direction = [-1.0, -0.3, -0.4];
	let angles = [0.9, -1.3, 0.0];
	let object_override = read_frame(&target, &mut renderer, &plain_mesh, &[0, 1, 2].map(|_| sun(plain, object_direction, ToonSunDirectionSpace::Object, replace)), &front_view_matrix, angles);
	let object_reference = read_frame(&target, &mut renderer, &plain_mesh, &[0, 1, 2].map(|index| sun(plain, transform_direction(&read_column_matrix(index, angles[index]), object_direction), world, replace)), &front_view_matrix, angles);
	let object_as_world = read_frame(&target, &mut renderer, &plain_mesh, &[0, 1, 2].map(|_| sun(plain, object_direction, world, replace)), &front_view_matrix, angles);
	// 해 방향 덮기: 카메라 공간. (뒤에서 보는 카메라의 오른쪽은 월드 -x, 위는 y, 뒤는 월드 -z)
	let view_direction = [1.0, -0.5, -1.0];
	let view_override = read_frame(&target, &mut renderer, &plain_mesh, &[0, 1, 2].map(|_| sun(plain, view_direction, ToonSunDirectionSpace::View, replace)), &back_view_matrix, [0.0; 3]);
	let view_reference = read_frame(&target, &mut renderer, &plain_mesh, &[0, 1, 2].map(|_| sun(plain, [-1.0, -0.5, 1.0], world, replace)), &back_view_matrix, [0.0; 3]);
	// 해 방향 덮기: Add. (칸 0 은 앞으로 2 배, 칸 1 은 장면 해와 맞서 0, 칸 2 는 끔)
	let add_override = read(&mut renderer, &plain_mesh, [sun(plain, [0.0, 0.0, -2.0], world, add), sun(plain, [1.0, 0.0, 0.0], world, add), plain]);
	// 해 앞에서 덮기. (칸 1 의 가운데 화소)
	let front_override = read(&mut renderer, &plain_mesh, [plain, sun(plain, [0.0, 0.0, -1.0], ToonSunDirectionSpace::View, replace), plain]);
	// 참값: 장면 해를 그 방향으로 둔 그리기.
	renderer.set_light(diagonal_sun, [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let world_reference = read(&mut renderer, &plain_mesh, [lit, lit, plain]);
	renderer.set_light(normalize([-1.0, 0.0, -2.0]), [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let add_reference = read(&mut renderer, &plain_mesh, [plain, plain, plain]);
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let front_reference = read(&mut renderer, &plain_mesh, [plain, plain, plain]);
	let error = unsafe { gl.get_error() };

	let base_color = [200.0, 184.0, 160.0];
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	let detail_plain_counts = count_differences(&plain_frame, &detail_plain);
	let off_first_counts = count_differences(&detail_plain, &off_first);
	let off_second_counts = count_differences(&detail_plain, &off_second);
	println!("  끈 값 (None, 길이 0, NaN, 배 0, 세기 0, 0 아래 세기): 칸마다 다른 화소 {} / {}, 무늬 칸만 다른 모형 {}", format_counts(off_first_counts), format_counts(off_second_counts), format_counts(detail_plain_counts));
	check(&mut check_count, off_first_counts.iter().all(|count| *count == 0) && off_second_counts.iter().all(|count| *count == 0), "끈 값은 주지 않은 그리기와 화소가 같음");
	check(&mut check_count, detail_plain_counts.iter().all(|count| *count == 0), "무늬 칸 값만 다른 모형도 끈 그리기는 화소가 같음");

	let offset_visible = count_differences(&detail_plain, &offset_on);
	let offset_reference_counts = count_differences(&offset_reference, &offset_on);
	let offset_half_counts = count_differences(&detail_plain, &offset_half);
	println!("  꼭짓점 그늘 문턱: 끈 그리기와 다른 화소 {}, shade_offset 0.3, -0.3, -0.2 견줌 {}, 채널 Z (0.5) {}", format_counts(offset_visible), format_counts(offset_reference_counts), format_counts(offset_half_counts));
	check(&mut check_count, offset_visible.iter().all(|count| *count > 200), &format!("꼭짓점 그늘 문턱이 그늘 경계를 옮김 ({})", format_counts(offset_visible)));
	check(&mut check_count, offset_reference_counts.iter().all(|count| *count == 0), "채널 X, Y, W 는 shade_offset (c x 2 - 1) x 배 와 화소가 같음");
	check(&mut check_count, offset_half_counts.iter().all(|count| *count == 0), "채널 값 0.5 는 문턱을 옮기지 않음");

	let diffuse_visible = count_differences(&detail_plain, &diffuse_on);
	let diffuse_half = count_differences(&diffuse_half_reference, &diffuse_on);
	let diffuse_off = count_differences(&detail_plain, &diffuse_one);
	let diffuse_range = read_sphere_range(&detail_plain, &diffuse_on, 0);
	println!("  꼭짓점 확산 세기: 끈 그리기와 다른 화소 {}, k 0.5 두 꼴 견줌 {}, 채널 X (1) {}, k 0 의 구 화소 {} 범위 {} ~ {} (셈 {})", format_counts(diffuse_visible), format_counts(diffuse_half), format_counts(diffuse_off), diffuse_range.sphere_count, format_pixel(diffuse_range.minimum), format_pixel(diffuse_range.maximum), format_pixel(base_color));
	check(&mut check_count, diffuse_visible.iter().all(|count| *count > 200), &format!("꼭짓점 확산 세기가 해 확산을 바꿈 ({})", format_counts(diffuse_visible)));
	check(&mut check_count, diffuse_half.iter().all(|count| *count == 0), "채널 Z 세기 1 과 채널 Y 세기 0.5 는 둘 다 k = 0.5 라 화소가 같음");
	check(&mut check_count, diffuse_off.iter().all(|count| *count == 0), "채널 값 1 세기 1 은 k = 1 이라 화소가 같음");
	check(&mut check_count, diffuse_range.sphere_count > 2000 && is_near(diffuse_range.minimum, base_color) && is_near(diffuse_range.maximum, base_color), "k = 0 이면 옆 해에도 구 화소가 모두 바탕색 c");

	let world_override_counts = count_differences(&world_reference, &world_override);
	let world_visible = count_differences(&plain_frame, &world_override);
	println!("  해 방향 덮기 월드 Replace (하이라이트, 림 켬): 장면 해 견줌 {}, 덮지 않은 그리기와 다른 화소 {}", format_counts(world_override_counts), format_counts(world_visible));
	check(&mut check_count, world_override_counts[0] == 0 && world_override_counts[1] == 0, "월드 공간 덮기는 장면 해를 그 방향으로 둔 그리기와 화소가 같음");
	check(&mut check_count, world_visible[0] > 200 && world_visible[1] > 200, "덮기가 해 방향을 바꿈");
	let object_override_counts = count_differences(&object_reference, &object_override);
	let object_as_world_counts = count_differences(&object_as_world, &object_override);
	println!("  모형 공간: 월드로 옮긴 방향 견줌 {}, 같은 방향을 월드로 준 그리기와 다른 화소 {}", format_counts(object_override_counts), format_counts(object_as_world_counts));
	check(&mut check_count, object_override_counts.iter().all(|count| *count == 0), "모형 공간 덮기는 모형 행렬 3x3 을 곱한 월드 방향과 화소가 같음");
	check(&mut check_count, object_as_world_counts[0] > 200 && object_as_world_counts[1] > 200 && object_as_world_counts[2] == 0, "돌린 모형은 밝은 쪽이 모형을 따라 돌고, 돌리지 않은 모형은 월드와 같음");
	let view_override_counts = count_differences(&view_reference, &view_override);
	println!("  카메라 공간 (뒤에서 보는 카메라): 월드로 옮긴 방향 견줌 {}", format_counts(view_override_counts));
	check(&mut check_count, view_override_counts.iter().all(|count| *count == 0), "카메라 공간 덮기는 보기 돌림의 전치를 곱한 월드 방향과 화소가 같음");
	let add_override_counts = count_differences(&add_reference, &add_override);
	let add_zero_counts = count_differences(&plain_frame, &add_override);
	println!("  Add: 장면 해 + 덮을 방향의 해 견줌 {}, 더해 0 인 칸과 덮지 않은 그리기 {}", format_counts(add_override_counts), format_counts(add_zero_counts));
	check(&mut check_count, add_override_counts[0] == 0, "Add 는 normalize(장면 해 + 덮을 방향) 의 해와 화소가 같음");
	check(&mut check_count, add_zero_counts[1] == 0, "더해 길이 0 이면 장면 해 그대로");
	let front_override_counts = count_differences(&front_reference, &front_override);
	let front_center = read_pixel(&front_override, 240, 100);
	println!("  해를 앞에서 덮은 칸 견줌 {}, 가운데 화소 {} (셈 {})", format_counts(front_override_counts), format_pixel(front_center), format_pixel(base_color));
	check(&mut check_count, front_override_counts[1] == 0, "카메라 공간 앞 덮기는 장면 해를 앞에 둔 그리기와 같음");
	check(&mut check_count, is_near(front_center, base_color), "앞에서 해를 받는 가운데 화소는 바탕색 c");
	println!("  두 엔진 견줄 화소: 월드 덮기 가운데 {}, 문턱 -0.3 가운데 {}", format_pixel(read_pixel(&world_override, 240, 100)), format_pixel(read_pixel(&offset_on, 240, 100)));
	for mesh in [plain_mesh, detail_mesh] {
		renderer.delete_mesh(gl, mesh);
	}
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 해 방향 덮기와 꼭짓점 그늘 찍기 시험 통과 ({} 검사)", check_count);
}
