//==============================================================================
//! 정적 GLB 읽기가 glTF 재질의 면과 알파와 꼭짓점 색을 따르는지(ToonGlbReadOptions 의 is_material_followed, 재질 범위의 draw_options)와 그리기 꼴 cull_mode, is_alpha_ignored 의 찍기 시험. (원본 tests/graphics3d/glbmaterialfollowchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 판 열여섯이 든 모형(tests/assets/skinnedmaterial.glb)을 160 x 160 프레임버퍼에 두 길로 그려 화소를 견준다. (직교, 월드 1 이 40 화소, 판은 32 x 32 화소)
//!   정적 길은 재질 범위마다 draw_options 를 그대로 툰으로, 스킨 모형 길은 add_skinned_model 의 파일 재질(LitMaterial)로 그린다. 바탕빛 1 에서는 두 셰이딩 모두 바탕색 그대로다.
//! - 툰의 꼭짓점 색은 Lit 과 둘이 다르다. 알파를 읽지 않고(ColorMask, ColorBlend), 꼭짓점마다 색이 다르면 사이를 sRGB 로 잇는다(ColorOpaque, ColorFlat, Lit 은 선형). 그 판 넷의 색은 툰 재질로 그린 스킨 모형과 견준다.
//! - 문턱으로 남긴 화소가 판에 적는 알파는 견주지 않는다. (정적 길은 텍스처의 알파, 스킨 모형은 거기에 바탕색의 알파를 곱한 값)
//! - 해를 켠 툰끼리의 화소, 투명한 판의 알파, 해 그림자, 선의 판, 바깥선 껍데기, 그림자 다시 그리기도 본다. (미리 짓기는 src/graphics3d/linesurfacetests.rs)
//! - GL 오류가 없다. 찍는 줄은 원본 시험과 같은 값이다. GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test glbmaterialfollow
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{
	create_box_geometry, decode_glb_image, read_glb_arrays, read_glb_arrays_with_options, read_glb_images, read_glb_node_arrays_with_options, write_skin_pose, CullMode, DrawQueue3D, DrawableKey3D, DrawableOptions3D, Engine, EngineConfiguration, GlContext, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder,
	OutlineWidthUnit, ScreenOutline, ShadowFilter, ShadowMap, SkinnedModel, ToonBlendMode, ToonDrawOptions, ToonGlbReadOptions, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonMeshArrays, ToonMeshPiece, ToonPartOptions, ToonRangeDrawOptions, ToonRenderer, ToonTextureOptions, ToonVertexColorUsage, Vector3,
};

const SIZE: usize = 160;
const CELL: usize = 40;
const PLATE: usize = 32;
const FULL: usize = PLATE * PLATE;
const HALF: usize = FULL / 2;
const NAME_LIST: [&str; 16] = ["Opaque", "Mask", "MaskFactor", "MaskAll", "MaskZero", "Blend", "DoubleBack", "SingleBack", "MirrorNode", "ColorOpaque", "ColorMask", "ColorShort", "NoMaterial", "ColorBlend", "ColorFlat", "MirrorSkin"];
const EXPECTED_COUNT_LIST: [usize; 16] = [FULL, HALF, HALF, 0, FULL, FULL, FULL, 0, FULL, FULL, FULL, FULL, 0, FULL, FULL, FULL];
/// 꼭짓점 색의 알파를 쓰는 판. (툰은 읽지 않는다)
const VERTEX_ALPHA_LIST: [&str; 2] = ["ColorMask", "ColorBlend"];
/// 색을 툰끼리만 견줄 판.
const TOON_COLOR_LIST: [&str; 4] = ["ColorMask", "ColorBlend", "ColorOpaque", "ColorFlat"];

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
/// 이름의 판 번호.
//==============================================================================
fn find_plate(name: &str) -> usize {
	NAME_LIST.iter().position(|plate_name| *plate_name == name).expect("판 이름")
}

//==============================================================================
/// 판 안의 화소 하나. (plate_index 는 왼쪽 위부터, column 과 row 는 판의 왼쪽 아래부터)
//==============================================================================
fn read_plate_pixel(pixels: &[u8], plate_index: usize, column: usize, row: usize) -> [u8; 4] {
	let x = plate_index % 4 * CELL + (CELL - PLATE) / 2 + column;
	let y = (3 - plate_index / 4) * CELL + (CELL - PLATE) / 2 + row;
	let offset = (y * SIZE + x) * 4;
	[pixels[offset], pixels[offset + 1], pixels[offset + 2], pixels[offset + 3]]
}

//==============================================================================
/// 판에서 조건에 맞는 화소 수.
//==============================================================================
fn count_plate(pixels: &[u8], plate_index: usize, accept: impl Fn(&[u8; 4]) -> bool) -> usize {
	(0..FULL).filter(|index| accept(&read_plate_pixel(pixels, plate_index, index % PLATE, index / PLATE))).count()
}

//==============================================================================
/// 검정이 아닌 화소인지.
//==============================================================================
fn is_covered(pixel: &[u8; 4]) -> bool {
	pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 0
}

/// 그리는 자리. (컨텍스트, 렌더러, 프레임버퍼, 선의 판을 읽을 프레임버퍼, 보기와 투영)
struct Stage<'g> {
	gl: &'g GlContext,
	renderer: ToonRenderer,
	framebuffer: GlFramebuffer,
	plate_framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Stage<'_> {
	//==============================================================================
	/// 프레임버퍼를 묶고 검게 비운다. (alpha 는 비우는 알파)
	//==============================================================================
	fn clear(&self, alpha: f32) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, alpha);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 프레임버퍼 하나의 화소 읽기.
	//==============================================================================
	fn read(&self, framebuffer: GlFramebuffer) -> Vec<u8> {
		let mut pixels = vec![0u8; SIZE * SIZE * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			self.gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 텍스처 하나의 화소 읽기.
	//==============================================================================
	fn read_texture(&self, texture: GlTexture) -> Vec<u8> {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.plate_framebuffer));
			self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		}
		self.read(self.plate_framebuffer)
	}

	//==============================================================================
	/// 줄 하나 그리고 읽기.
	//==============================================================================
	fn draw_queue(&mut self, queue: &DrawQueue3D, alpha: f32) -> Vec<u8> {
		self.clear(alpha);
		queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		self.read(self.framebuffer)
	}
}

//==============================================================================
/// 칸(40 x 40)마다 두 화면의 가장 큰 채널 차이.
//==============================================================================
fn read_difference_list(pixels: &[u8], other_pixels: &[u8], channel_count: usize) -> Vec<i32> {
	(0..16).map(|plate_index| {
		(0..CELL * CELL).flat_map(|index| {
			let offset = (((3 - plate_index / 4) * CELL + index / CELL) * SIZE + plate_index % 4 * CELL + index % CELL) * 4;
			(0..channel_count).map(move |channel| (pixels[offset + channel] as i32 - other_pixels[offset + channel] as i32).abs())
		}).max().unwrap_or(0)
	}).collect()
}

//==============================================================================
/// 수 목록의 글. (쉼표로 잇는다)
//==============================================================================
fn join_list<T: ToString>(list: &[T]) -> String {
	list.iter().map(|value| value.to_string()).collect::<Vec<String>>().join(", ")
}

//==============================================================================
/// 화면 전체에서 검정이 아닌 화소 수.
//==============================================================================
fn count_covered(pixels: &[u8]) -> usize {
	pixels.chunks_exact(4).filter(|pixel| pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 0).count()
}

//==============================================================================
/// 판 하나 짓기. (is_back 이면 카메라에 뒷면을 보인다)
//==============================================================================
fn create_plate(gl: &GlContext, renderer: &mut ToonRenderer, is_back: bool) -> ToonMesh {
	let normal_z = if is_back { -1.0 } else { 1.0 };
	let indices: [u32; 6] = if is_back { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
	let mut builder = MeshBuilder::new();
	builder.add_triangles(&[-0.4, -0.4, 0.0, 0.4, -0.4, 0.0, 0.4, 0.4, 0.0, -0.4, 0.4, 0.0], &[0.0, 0.0, normal_z, 0.0, 0.0, normal_z, 0.0, 0.0, normal_z, 0.0, 0.0, normal_z], &indices, &Matrix4::create_identity(), [0.9, 0.6, 0.3], 0.0, false, None, None);
	renderer.create_mesh(gl, &builder.read_arrays()).expect("판")
}

//==============================================================================
/// 스킨 모형 하나를 담은 줄. (드로어블마다의 꼴을 주지 않으면 파일의 재질)
//==============================================================================
fn create_skinned_queue<'a>(model: &'a SkinnedModel, drawable_options_list: &[DrawableOptions3D<'a>]) -> DrawQueue3D<'a> {
	let mut queue = DrawQueue3D::new();
	queue.add_skinned_model(model, &Matrix4::create_identity(), ToonDrawOptions::default(), drawable_options_list);
	queue
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let mut check_count = 0u32;
	let (framebuffer, plate_framebuffer) = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, SIZE as i32, SIZE as i32);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		(framebuffer, gl.create_framebuffer().unwrap())
	};
	let identity = Matrix4::create_identity();
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/skinnedmaterial.glb")).expect("모형 파일");
	let mut model = SkinnedModel::load_from_bytes_without_renderer(gl, &glb_bytes).expect("모형");
	model.update(0.0);
	let mut stage = Stage {
		gl,
		renderer: ToonRenderer::new(gl).expect("렌더러"),
		framebuffer,
		plate_framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 20.0),
	};
	let set_ambient_light = |renderer: &mut ToonRenderer| renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [1.0; 3], [1.0; 3]);
	let set_sun_light = |renderer: &mut ToonRenderer| renderer.set_light([0.3, -0.2, -1.0], [0.9, 0.8, 0.7], [0.3, 0.3, 0.4], [0.2, 0.15, 0.1]);

	// 정적 길. (재질 범위마다 draw_options 에 바탕 텍스처만 더한다, 뼈대에 딸린 판은 자세의 관절 행렬과 뒤집힘도)
	let followed = ToonGlbReadOptions { is_material_followed: true, ..ToonGlbReadOptions::default() };
	let color_space = Some(stage.renderer.get_color_space());
	let arrays = read_glb_arrays_with_options(&glb_bytes, None, color_space, Some(&followed)).expect("배열");
	let texture_list: Vec<GlTexture> = read_glb_images(&glb_bytes).expect("그림").iter().map(|image| {
		let (width, height, pixels) = decode_glb_image(image).expect("그림 풀기");
		stage.renderer.create_texture(gl, width, height, &pixels, ToonTextureOptions::default()).expect("텍스처")
	}).collect();
	let mesh = stage.renderer.create_mesh(gl, &arrays).expect("모형 올리기");
	let skeleton = arrays.skeleton.as_ref().expect("뼈대");
	let mut joint_matrices = vec![0.0f32; skeleton.joints.len() * 16];
	write_skin_pose(skeleton, "", 0.0, &mut joint_matrices, None, None, None);
	let static_options_list: Vec<ToonDrawOptions> = arrays.material_ranges.iter().map(|material_range| {
		let is_skinned = material_range.node_name == "MirrorSkin";
		ToonDrawOptions {
			base_color_texture: material_range.base_color_image.map(|image_index| texture_list[image_index]),
			joint_matrices: if is_skinned { Some(&joint_matrices) } else { None },
			is_mirrored: if is_skinned { Some(true) } else { None },
			..material_range.draw_options.expect("그리기 꼴").read_draw_options()
		}
	}).collect();
	// 스킨 모형을 같은 꼴의 툰으로. (바탕색은 틴트, 꼭짓점 색은 모형의 것)
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("toon"), ..ToonMaterialChunks::default() });
	let skinned_toon_options_list: Vec<DrawableOptions3D> = arrays.material_ranges.iter().zip(static_options_list.iter()).enumerate().map(|(range_index, (material_range, static_options))| {
		let [red, green, blue, _] = material_range.base_color_factor.map(|value| value.powf(1.0 / 2.2));
		DrawableOptions3D { drawable: DrawableKey3D::Index(range_index), options: ToonDrawOptions { index_start: 0, index_count: 0, joint_matrices: None, is_mirrored: None, material: Some(&toon_material), tint_color: [red, green, blue, 1.0], ..*static_options } }
	}).collect();
	let create_static_queue = |change: &dyn Fn(ToonDrawOptions<'_>) -> ToonDrawOptions<'_>| {
		let mut queue = DrawQueue3D::new();
		for options in static_options_list.iter() {
			queue.add_mesh(&mesh, &identity, change(*options));
		}
		queue
	};

	// 1. 읽은 그리기 꼴.
	{
		let read_options = |name: &str| arrays.material_ranges[find_plate(name)].draw_options.unwrap();
		check(&mut check_count, arrays.material_ranges.len() == 16 && arrays.material_ranges.iter().enumerate().all(|(index, material_range)| material_range.node_name == NAME_LIST[index] && read_options(NAME_LIST[index]).index_start == material_range.index_start && read_options(NAME_LIST[index]).index_count == material_range.index_count && !read_options(NAME_LIST[index]).has_outline), "재질 범위마다 그 자리의 draw_options");
		check(&mut check_count, read_options("Opaque") == ToonRangeDrawOptions { index_start: 0, index_count: 6, is_alpha_ignored: true, ..ToonRangeDrawOptions::default() }, "OPAQUE 의 꼴");
		check(&mut check_count, read_options("Mask").alpha_cutoff == 0.5 && (read_options("MaskFactor").alpha_cutoff - 0.6).abs() < 1e-9 && read_options("MaskAll").alpha_cutoff > 1.0 && read_options("MaskZero").alpha_cutoff == 0.0 && read_options("MaskZero").is_alpha_ignored, "MASK 의 문턱 (바탕색의 알파로 나눈 값)");
		check(&mut check_count, read_options("Blend").alpha == 0.5 && read_options("Blend").blend_mode == ToonBlendMode::Premultiplied && read_options("ColorBlend").alpha == 1.0 && read_options("ColorBlend").blend_mode == ToonBlendMode::Premultiplied, "BLEND 의 불투명도와 섞는 방식");
		check(&mut check_count, read_options("DoubleBack").cull_mode == CullMode::Off && read_options("SingleBack").cull_mode == CullMode::Back && read_options("NoMaterial").cull_mode == CullMode::Back, "면 버리기");
		// 켜지 않으면 전과 같은 배열이다.
		let plain_arrays = read_glb_arrays(&glb_bytes, None, color_space).unwrap();
		let off_arrays = read_glb_arrays_with_options(&glb_bytes, None, color_space, Some(&ToonGlbReadOptions::default())).unwrap();
		check(&mut check_count, plain_arrays.material_ranges.iter().all(|material_range| material_range.draw_options.is_none()) && plain_arrays.vertex_data == off_arrays.vertex_data && plain_arrays.index_data == off_arrays.index_data, "켜지 않은 읽기는 그대로");
		let color_arrays = read_glb_arrays_with_options(&glb_bytes, None, color_space, Some(&ToonGlbReadOptions { vertex_color_usage: ToonVertexColorUsage::BaseColor, ..ToonGlbReadOptions::default() })).unwrap();
		let changed_index_count = color_arrays.index_data.iter().zip(arrays.index_data.iter()).filter(|(index, other_index)| index != other_index).count();
		check(&mut check_count, color_arrays.vertex_data == arrays.vertex_data && plain_arrays.vertex_data != arrays.vertex_data && changed_index_count == 4, &format!("꼭짓점은 vertex_color_usage BaseColor 와 같고 뒤집힌 노드 하나의 감기만 다름 ({})", changed_index_count));
		let node_arrays = read_glb_node_arrays_with_options(&glb_bytes, None, color_space, Some(&followed)).unwrap();
		let double_options = node_arrays["DoubleBack"].arrays.material_ranges[0].draw_options.unwrap();
		check(&mut check_count, double_options.cull_mode == CullMode::Off && double_options.index_start == 0 && node_arrays["Blend"].arrays.material_ranges[0].draw_options.unwrap().alpha == 0.5, "노드마다 읽은 배열에도 draw_options");
		let combined_arrays = MeshBuilder::combine(&[ToonMeshPiece { arrays: &arrays, offset: [0.0; 3] }, ToonMeshPiece { arrays: &arrays, offset: [5.0, 0.0, 0.0] }]);
		check(&mut check_count, combined_arrays.material_ranges.len() == 32 && combined_arrays.material_ranges.iter().all(|material_range| material_range.draw_options.unwrap().index_start == material_range.index_start) && read_options("Mask").index_start == 6, "이은 배열의 draw_options 는 옮긴 자리를 가리킴");
		// 배열은 다른 스레드로 넘길 수 있다. (읽기를 뒤에서 하는 게임)
		fn is_sendable<T: Send + Sync>(_value: &T) -> bool {
			true
		}
		check(&mut check_count, is_sendable::<ToonMeshArrays>(&arrays), "배열은 스레드를 넘긴다");
	}

	// 2. 바탕빛 1 에서 파일 재질로 그린 스킨 모형과 같은 화소. (툰의 꼭짓점 색이 다른 판 넷은 툰 재질의 스킨 모형과)
	set_ambient_light(&mut stage.renderer);
	let static_queue = create_static_queue(&|options| options);
	let static_pixels = stage.draw_queue(&static_queue, 1.0);
	let skinned_pixels = stage.draw_queue(&create_skinned_queue(&model, &[]), 1.0);
	let skinned_toon_pixels = stage.draw_queue(&create_skinned_queue(&model, &skinned_toon_options_list), 1.0);
	let covered_count_list: Vec<usize> = (0..16).map(|plate_index| count_plate(&static_pixels, plate_index, is_covered)).collect();
	let body_difference_list = read_difference_list(&static_pixels, &skinned_pixels, 3);
	let toon_difference_list = read_difference_list(&static_pixels, &skinned_toon_pixels, 4);
	println!("덮은 화소: {}", NAME_LIST.iter().zip(covered_count_list.iter()).map(|(name, count)| format!("{} {}", name, count)).collect::<Vec<String>>().join(", "));
	println!("파일 재질의 스킨 모형과 차이: {}", join_list(&body_difference_list));
	println!("툰 재질의 스킨 모형과 차이: {}", join_list(&toon_difference_list));
	for (plate_index, name) in NAME_LIST.iter().enumerate() {
		check(&mut check_count, covered_count_list[plate_index] == EXPECTED_COUNT_LIST[plate_index], &format!("{}: 덮은 화소 {} (바란 것 {})", name, covered_count_list[plate_index], EXPECTED_COUNT_LIST[plate_index]));
		check(&mut check_count, toon_difference_list[plate_index] <= 1, &format!("{}: 툰 재질의 스킨 모형과 같은 화소 ({})", name, toon_difference_list[plate_index]));
		if !TOON_COLOR_LIST.contains(name) {
			check(&mut check_count, body_difference_list[plate_index] <= 1, &format!("{}: 파일 재질의 스킨 모형과 같은 화소 ({})", name, body_difference_list[plate_index]));
		}
	}
	// 렌더러를 바로 불러도 같다.
	stage.clear(1.0);
	stage.renderer.begin_frame_with_matrices(gl, &stage.view_matrix, &stage.projection_matrix);
	for options in static_options_list.iter() {
		stage.renderer.draw_mesh(gl, &mesh, &identity, *options);
	}
	stage.renderer.end_frame(gl);
	let direct_pixels = stage.read(stage.framebuffer);
	check(&mut check_count, read_difference_list(&direct_pixels, &static_pixels, 4).iter().all(|difference| *difference == 0), "ToonRenderer::draw_mesh 로 바로 그려도 같은 화소");

	// 3. 해를 켠 툰끼리. (뒷면의 노멀을 뒤집어 앞면과 같은 빛을 받는다)
	set_sun_light(&mut stage.renderer);
	let sun_pixels = stage.draw_queue(&static_queue, 1.0);
	let sun_difference_list = read_difference_list(&sun_pixels, &stage.draw_queue(&create_skinned_queue(&model, &skinned_toon_options_list), 1.0), 4);
	let sun_color_list = ["Opaque", "DoubleBack", "MirrorNode", "MirrorSkin"].map(|name| read_plate_pixel(&sun_pixels, find_plate(name), 16, 16));
	println!("해를 켠 툰끼리 차이: {}", join_list(&sun_difference_list));
	println!("해를 켠 색: {}", sun_color_list.map(|color| format!("{}/{}/{}", color[0], color[1], color[2])).join(", "));
	check(&mut check_count, sun_difference_list.iter().all(|difference| *difference <= 1), &format!("해를 켜도 툰 재질의 스킨 모형과 같은 화소 ({:?})", sun_difference_list));
	check(&mut check_count, is_covered(&sun_color_list[0]) && sun_color_list.iter().all(|color| (0..3).all(|channel| (color[channel] as i32 - sun_color_list[0][channel] as i32).abs() <= 1)), &format!("뒷면과 뒤집은 판이 앞면과 같은 빛을 받음 ({:?})", sun_color_list));
	set_ambient_light(&mut stage.renderer);

	// 4. 투명한 판의 알파. (OPAQUE 는 텍스처의 알파와 상관없이 1)
	{
		let target_pixels = stage.draw_queue(&static_queue, 0.0);
		let target_difference_list = read_difference_list(&target_pixels, &stage.draw_queue(&create_skinned_queue(&model, &[]), 0.0), 4);
		let read_texture_pixels = stage.draw_queue(&create_static_queue(&|options| ToonDrawOptions { is_alpha_ignored: false, ..options }), 0.0);
		let ignored_count = count_plate(&target_pixels, 0, |pixel| pixel[3] == 255);
		let read_count = count_plate(&read_texture_pixels, 0, |pixel| pixel[3] == 255);
		let faded_pixels = stage.draw_queue(&create_static_queue(&|options| ToonDrawOptions { alpha: 0.5, ..options }), 0.0);
		let faded_count = count_plate(&faded_pixels, 0, |pixel| (pixel[3] as i32 - 128).abs() <= 1);
		println!("투명한 판의 차이: {}, 알파 1 화소 {} / 텍스처의 알파를 읽으면 {}, 흐린 화소 {}", join_list(&target_difference_list), ignored_count, read_count, faded_count);
		for (plate_index, name) in NAME_LIST.iter().enumerate() {
			if !TOON_COLOR_LIST.contains(name) && *name != "MaskFactor" {
				check(&mut check_count, target_difference_list[plate_index] <= 1, &format!("{}: 투명한 판에서도 같은 화소 ({})", name, target_difference_list[plate_index]));
			}
		}
		check(&mut check_count, ignored_count == FULL && read_count == HALF && faded_count == FULL, &format!("is_alpha_ignored ({}, {}, {})", ignored_count, read_count, faded_count));
	}

	// 5. 해 그림자와 선의 판.
	{
		let mut shadow_map = ShadowMap::new(gl, 640).expect("그림자 판");
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0), 2.0, 5.0, 20.0);
		stage.renderer.set_shadow_filter(ShadowFilter::Hard);
		let mut wall_builder = MeshBuilder::new();
		wall_builder.add_part(&create_box_geometry(8.0, 8.0, 0.1), &Matrix4::create_translation(0.0, 0.0, -1.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let wall_mesh = stage.renderer.create_mesh(gl, &wall_builder.read_arrays()).expect("벽");
		let wall_material = LitMaterial::new_with_options(LitMaterialOptions::default());
		stage.renderer.set_light([0.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
		let mut wall_queue = DrawQueue3D::new();
		wall_queue.add_mesh(&wall_mesh, &identity, ToonDrawOptions { mesh_material: Some(&wall_material), ..ToonDrawOptions::default() });
		let draw_wall = |stage: &mut Stage, caster_queue: &DrawQueue3D| {
			caster_queue.draw_shadows(gl, &mut stage.renderer, &shadow_map);
			stage.renderer.set_shadow(Some(&shadow_map), 1.0);
			let pixels = stage.draw_queue(&wall_queue, 1.0);
			stage.renderer.set_shadow(None, 0.0);
			pixels
		};
		let static_wall_pixels = draw_wall(&mut stage, &static_queue);
		let wall_difference_list = read_difference_list(&static_wall_pixels, &draw_wall(&mut stage, &create_skinned_queue(&model, &[])), 4);
		let shadow_count_list: Vec<usize> = (0..16).map(|plate_index| count_plate(&static_wall_pixels, plate_index, |pixel| !is_covered(pixel))).collect();
		println!("그림자가 진 화소: {}", join_list(&shadow_count_list));
		println!("그림자 화면의 차이: {}", join_list(&wall_difference_list));
		let expected_count = |plate_index: usize| if NAME_LIST[plate_index] == "Blend" || NAME_LIST[plate_index] == "ColorBlend" { 0 } else { EXPECTED_COUNT_LIST[plate_index] };
		for (plate_index, name) in NAME_LIST.iter().enumerate() {
			check(&mut check_count, shadow_count_list[plate_index] == expected_count(plate_index), &format!("{}: 그림자가 진 화소 {} (바란 것 {})", name, shadow_count_list[plate_index], expected_count(plate_index)));
			if !VERTEX_ALPHA_LIST.contains(name) {
				check(&mut check_count, wall_difference_list[plate_index] == 0, &format!("{}: 스킨 모형의 그림자와 같음 ({})", name, wall_difference_list[plate_index]));
			}
		}
		// cull_mode 만 바꿔도 그림자를 다시 그린다. (움직이지 않는 드리우개로 굳은 뒤)
		let back_index = find_plate("SingleBack");
		let mut back_queue = DrawQueue3D::new();
		back_queue.add_mesh(&mesh, &identity, static_options_list[back_index]);
		let mut changed_queue = DrawQueue3D::new();
		changed_queue.add_mesh(&mesh, &identity, ToonDrawOptions { cull_mode: Some(CullMode::Off), ..static_options_list[back_index] });
		let mut cached_count = 0;
		for _ in 0..40 {
			cached_count = count_plate(&draw_wall(&mut stage, &back_queue), back_index, |pixel| !is_covered(pixel));
		}
		let changed_count = count_plate(&draw_wall(&mut stage, &changed_queue), back_index, |pixel| !is_covered(pixel));
		println!("cullMode 를 바꾼 그림자: {} 에서 {}", cached_count, changed_count);
		check(&mut check_count, cached_count == 0 && changed_count == FULL, &format!("cull_mode 를 바꾸면 그림자를 다시 그림 ({}, {})", cached_count, changed_count));
		stage.renderer.set_shadow_filter(ShadowFilter::Pcf3x3);
		set_ambient_light(&mut stage.renderer);
		let read_line_pixels = |stage: &mut Stage, is_static: bool| {
			let mut outline = ScreenOutline::new(gl).expect("바깥선");
			outline.set_width(0.0, OutlineWidthUnit::Pixel);
			outline.set_crease(60.0, 0.0, 0.0);
			let mut queue = DrawQueue3D::new();
			queue.set_screen_outline(Some(&mut outline));
			if is_static {
				for options in static_options_list.iter() {
					queue.add_mesh(&mesh, &identity, ToonDrawOptions { line_id: Some(9), ..*options });
				}
			}
			else {
				queue.add_skinned_model(&model, &identity, ToonDrawOptions { line_id: Some(9), ..ToonDrawOptions::default() }, &[]);
			}
			stage.draw_queue(&queue, 1.0);
			drop(queue);
			let line_texture = outline.get_line_target().expect("선의 판").line_texture;
			stage.read_texture(line_texture)
		};
		let static_line_pixels = read_line_pixels(&mut stage, true);
		let line_difference_list = read_difference_list(&static_line_pixels, &read_line_pixels(&mut stage, false), 4);
		let line_count_list: Vec<usize> = (0..16).map(|plate_index| count_plate(&static_line_pixels, plate_index, |pixel| pixel[2] == 9 && (pixel[0] as i32 - 128).abs() <= 1 && pixel[1] == 255)).collect();
		println!("선의 판이 덮은 화소: {}", join_list(&line_count_list));
		println!("선의 판의 차이: {}", join_list(&line_difference_list));
		for (plate_index, name) in NAME_LIST.iter().enumerate() {
			check(&mut check_count, line_count_list[plate_index] == expected_count(plate_index), &format!("{}: 선의 판이 덮고 노멀이 보이는 쪽인 화소 {} (바란 것 {})", name, line_count_list[plate_index], expected_count(plate_index)));
			if !VERTEX_ALPHA_LIST.contains(name) {
				check(&mut check_count, line_difference_list[plate_index] <= 1, &format!("{}: 스킨 모형의 선의 판과 같음 ({})", name, line_difference_list[plate_index]));
			}
		}
	}

	// 6. 면 버리기를 고르는 차례와 바깥선 껍데기. (그리기 꼴이 먼저, 없으면 재질의 것, 껍데기는 상관없다)
	{
		let front_mesh = create_plate(gl, &mut stage.renderer, false);
		let back_mesh = create_plate(gl, &mut stage.renderer, true);
		let toon_off = ToonMaterial::new(ToonMaterialChunks { name: String::from("cull"), ..ToonMaterialChunks::default() });
		toon_off.get_material_base().set_cull_mode(CullMode::Off);
		let lit_back = LitMaterial::new_with_options(LitMaterialOptions::default());
		let lit_off = LitMaterial::new_with_options(LitMaterialOptions { cull_mode: CullMode::Off, ..LitMaterialOptions::default() });
		let mirror_matrix = Matrix4::create_scale(-1.0, 1.0, 1.0);
		let base = ToonDrawOptions::default();
		let case_list: [(&str, &ToonMesh, ToonDrawOptions, usize, &Matrix4); 12] = [
			("앞면 back", &front_mesh, base, FULL, &identity),
			("뒷면 back", &back_mesh, base, 0, &identity),
			("뒷면 off", &back_mesh, ToonDrawOptions { cull_mode: Some(CullMode::Off), ..base }, FULL, &identity),
			("앞면 off", &front_mesh, ToonDrawOptions { cull_mode: Some(CullMode::Off), ..base }, FULL, &identity),
			("뒷면 front", &back_mesh, ToonDrawOptions { cull_mode: Some(CullMode::Front), ..base }, FULL, &identity),
			("앞면 front", &front_mesh, ToonDrawOptions { cull_mode: Some(CullMode::Front), ..base }, 0, &identity),
			("툰 재질 off", &back_mesh, ToonDrawOptions { material: Some(&toon_off), ..base }, FULL, &identity),
			("툰 재질 off 를 꼴이 back 으로", &back_mesh, ToonDrawOptions { material: Some(&toon_off), cull_mode: Some(CullMode::Back), ..base }, 0, &identity),
			("Lit 재질 back 을 꼴이 off 로", &back_mesh, ToonDrawOptions { mesh_material: Some(&lit_back), cull_mode: Some(CullMode::Off), ..base }, FULL, &identity),
			("Lit 재질 off 를 꼴이 back 으로", &back_mesh, ToonDrawOptions { mesh_material: Some(&lit_off), cull_mode: Some(CullMode::Back), ..base }, 0, &identity),
			("거울 행렬의 앞면 back", &front_mesh, base, FULL, &mirror_matrix),
			("거울 행렬의 뒷면 off", &back_mesh, ToonDrawOptions { cull_mode: Some(CullMode::Off), ..base }, FULL, &mirror_matrix),
		];
		let mut count_list = Vec::new();
		for (name, case_mesh, options, expected_count, matrix) in case_list.iter() {
			let mut queue = DrawQueue3D::new();
			queue.add_mesh(case_mesh, matrix, *options);
			let count = count_covered(&stage.draw_queue(&queue, 1.0));
			count_list.push(count);
			check(&mut check_count, count == *expected_count, &format!("{}: {} (바란 것 {})", name, count, expected_count));
		}
		println!("면 버리기마다 덮은 화소: {}", join_list(&count_list));
		// 앞면만 그리는 것과 양면을 그리는 것이 섞여도 자동 인스턴싱이 묶지 않는다.
		let mut mixed_queue = DrawQueue3D::new();
		mixed_queue.add_mesh(&back_mesh, &Matrix4::create_translation(-1.0, 0.0, 0.0), base);
		mixed_queue.add_mesh(&back_mesh, &Matrix4::create_translation(1.0, 0.0, 0.0), ToonDrawOptions { cull_mode: Some(CullMode::Off), ..base });
		let mixed_pixels = stage.draw_queue(&mixed_queue, 1.0);
		let [left_count, right_count] = [false, true].map(|is_right| mixed_pixels.chunks_exact(4).enumerate().filter(|(index, pixel)| (index % SIZE >= SIZE / 2) == is_right && pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 0).count());
		check(&mut check_count, left_count == 0 && right_count == FULL, &format!("섞인 줄 ({}, {})", left_count, right_count));
		let mut shell_builder = MeshBuilder::new();
		shell_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &identity, "#c08060", ToonPartOptions { outline_width: 0.1, ..ToonPartOptions::default() });
		let shell_mesh = stage.renderer.create_mesh(gl, &shell_builder.read_arrays()).expect("껍데기");
		set_sun_light(&mut stage.renderer);
		stage.renderer.set_outline_color([0.2, 0.9, 0.4, 1.0]);
		let [shell_pixels, shell_off_pixels] = [None, Some(CullMode::Off)].map(|cull_mode| {
			let mut queue = DrawQueue3D::new();
			queue.add_mesh(&shell_mesh, &Matrix4::create_rotation_y(0.6), ToonDrawOptions { is_body_drawn: false, cull_mode, ..base });
			stage.draw_queue(&queue, 1.0)
		});
		check(&mut check_count, count_covered(&shell_pixels) > 1000 && shell_pixels == shell_off_pixels, &format!("바깥선 껍데기는 cull_mode 와 상관없음 ({})", count_covered(&shell_pixels)));
	}
	let gl_error = unsafe { gl.get_error() };
	check(&mut check_count, gl_error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", gl_error));
	println!("glbmaterialfollow 통과 ({} 건 확인)", check_count);
}
