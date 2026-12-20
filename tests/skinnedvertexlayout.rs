//==============================================================================
//! 스킨 모형 꼭짓점 꼴의 찍기 시험. (원본 tests/graphics3d/skinnedvertexlayoutchrome.test.mjs 와 같은 장면, 같은 셰이더, 같은 검사)
//! - SkinnedModel 드로어블의 버텍스 어레이는 엔진 표준 꼭짓점 꼴(ATTRIBUTE_LOCATIONS_3D: 0 위치, 1 노멀, 5 관절 vec4, 6 가중치, 12 UV 와 2 번 UV)이다.
//!   옛 꼴(0 위치, 1 노멀, 2 vertexTextureCoordinate, 3 관절 uvec4, 4 가중치)로 쓴 사용자 정점 셰이더는 그 꼴의 버텍스 어레이를 따로 지어 그린다.
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)의 160 x 120 프레임버퍼에 예제 ancientmountain 의 fox.glb (걷기 0.4 초)를 그려
//!   엔진 렌더러, 옛 꼴 정점 셰이더(자리를 적은 것과 적지 않은 것), 모형을 다른 렌더러로 읽은 것(자산이 다른 꼴의 버텍스 어레이를 나중에 지음)이 바이트까지 같은지 본다.
//! - TEXCOORD_0, TEXCOORD_1 이 있고 노멀이 없는 사각형 GLB 를 지어 표준 꼴 사용자 정점 셰이더로 vertexUv 의 zw(2 번 UV)를 색으로 그린다. (평평한 노멀 풀기 길)
//!   2 번 UV 가 없으면 zw 는 (0, 1) 이다. (툰 메시와 같다)
//! - FBX 지오메트리에 UV 레이어가 둘이면 두 번째 것이 second_texture_coordinates 다.
//! - 엔진 프로그램의 꼴은 표준(None), 옛 꼴 프로그램의 꼴 열쇠는 이름과 자리와 정수 표시다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test skinnedvertexlayout
//==============================================================================
use vanilla::graphics3d::fbxloader::{FbxLoader, FbxNodeRecord, FbxPropertyValue};
use vanilla::{Engine, EngineConfiguration, GlContext, Matrix4, SkinnedModel, SkinnedModelRenderer, Vector3, JOINT_BLOCK_GLSL, MORPH_GLSL};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;

/// 옛 꼴 정점 셰이더의 몸. (v0.4.2 엔진 스키닝 정점 셰이더 글 그대로, 어트리뷰트 선언 뒤)
const OLD_VERTEXSHADER_BODY_HEAD: &str = "uniform mat4 modelMatrix;
uniform mat4 viewProjectionMatrix;
uniform mat4 lightViewProjectionMatrix;
";
const OLD_VERTEXSHADER_BODY_TAIL: &str = "
void main() {
	vec3 safeNormal = dot(vertexNormal, vertexNormal) < 0.0001 ? vec3(0.0, 1.0, 0.0) : vertexNormal;
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = safeNormal;
	applyMorphTargets(morphedPosition, morphedNormal);
	mat4 skinMatrix = vertexWeights.x * jointMatrices[vertexJoints.x]
		+ vertexWeights.y * jointMatrices[vertexJoints.y]
		+ vertexWeights.z * jointMatrices[vertexJoints.z]
		+ vertexWeights.w * jointMatrices[vertexJoints.w];
	vec4 skinnedPosition = modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
	worldPosition = skinnedPosition.xyz;
	worldNormal = normalize(mat3(modelMatrix) * mat3(skinMatrix) * normalize(morphedNormal));
	fragmentTextureCoordinate = vertexTextureCoordinate;
	lightSpacePosition = lightViewProjectionMatrix * skinnedPosition;
	gl_Position = viewProjectionMatrix * skinnedPosition;
}";

/// 2 번 UV 를 그리는 표준 꼴 정점 셰이더.
const UV_VERTEXSHADER_SOURCE: &str = "#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 12) in vec4 vertexUv;
uniform mat4 modelMatrix;
uniform mat4 viewProjectionMatrix;
out vec4 fragmentUv;
void main() {
	fragmentUv = vertexUv;
	gl_Position = viewProjectionMatrix * modelMatrix * vec4(vertexPosition, 1.0);
}";

/// 2 번 UV 를 그리는 조각 셰이더. (zw 를 빨강 초록, x 를 파랑)
const UV_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 fragmentUv;
out vec4 outputColor;
void main() {
	outputColor = vec4(fragmentUv.z, fragmentUv.w, fragmentUv.x, 1.0);
}";

//==============================================================================
/// 옛 꼴 정점 셰이더 글. (자리를 적을지)
//==============================================================================
fn read_old_vertex_shader_source(is_placed: bool) -> String {
	let attribute_text = if is_placed {
		"layout(location = 0) in vec3 vertexPosition;\nlayout(location = 1) in vec3 vertexNormal;\nlayout(location = 2) in vec2 vertexTextureCoordinate;\nlayout(location = 3) in uvec4 vertexJoints;\nlayout(location = 4) in vec4 vertexWeights;\n"
	}
	else {
		"in vec3 vertexPosition;\nin vec3 vertexNormal;\nin vec2 vertexTextureCoordinate;\nin uvec4 vertexJoints;\nin vec4 vertexWeights;\n"
	};
	format!("#version 300 es\n{}{}{}\nout vec3 worldPosition;\nout vec3 worldNormal;\nout vec2 fragmentTextureCoordinate;\nout vec4 lightSpacePosition;\n{}{}", attribute_text, OLD_VERTEXSHADER_BODY_HEAD, JOINT_BLOCK_GLSL, MORPH_GLSL, OLD_VERTEXSHADER_BODY_TAIL)
}

//==============================================================================
/// 그리는 곳. (색 텍스처와 깊이 렌더버퍼를 단 프레임버퍼)
//==============================================================================
struct CaptureTarget {
	framebuffer: glow::Framebuffer,
}

//==============================================================================
/// 그리는 곳 짓기.
//==============================================================================
fn create_target(gl: &GlContext) -> CaptureTarget {
	unsafe {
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
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		CaptureTarget { framebuffer }
	}
}

//==============================================================================
/// 그린 것 읽기. (화소와 GL 오류)
//==============================================================================
fn read_target(gl: &GlContext, target: &CaptureTarget) -> (Vec<u8>, u32) {
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	let error = unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.get_error()
	};
	(pixels, error)
}

//==============================================================================
/// 여우 한 장. (예제 glb_test 의 여우를 옆에서 가까이, 원본 readFoxFrame)
//==============================================================================
fn read_fox_frame(gl: &GlContext, target: &CaptureTarget, renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel) -> (Vec<u8>, u32) {
	let view_matrix = Matrix4::create_look_at(Vector3::create(110.0, 50.0, 0.0), Vector3::create(0.0, 40.0, 0.0), Vector3::up());
	let mut view_projection_matrix = Matrix4::create_perspective(std::f64::consts::PI / 3.0, WIDTH as f64 / HEIGHT as f64, 0.1, 2000.0);
	view_projection_matrix.multiply(&view_matrix);
	let identity_matrix = Matrix4::create_identity();
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.enable(glow::DEPTH_TEST);
		gl.enable(glow::CULL_FACE);
		gl.clear_color(0.16, 0.2, 0.26, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.set_sun_direction(0.45, 0.76, 0.47);
	renderer.set_fog_range(300.0, 800.0);
	renderer.draw(gl, skinned_model, view_projection_matrix.get_elements(), identity_matrix.get_elements(), 110.0, 50.0, 0.0);
	read_target(gl, target)
}

//==============================================================================
/// 여우 읽기. (걷기 0.4 초)
//==============================================================================
fn load_fox(gl: &GlContext, renderer: &SkinnedModelRenderer) -> SkinnedModel {
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/assets/ancientmountain/fox.glb")).expect("시험 실패: 여우 파일");
	let mut skinned_model = SkinnedModel::load_from_bytes(gl, &model_bytes, renderer).expect("시험 실패: 여우 모형");
	skinned_model.play_animation("Walk", 0.0);
	skinned_model.update(0.4);
	skinned_model
}

//==============================================================================
/// 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks_exact(4).zip(second.chunks_exact(4)).filter(|(first_pixel, second_pixel)| first_pixel != second_pixel).count()
}

//==============================================================================
/// 바탕색이 아닌 화소 수. (바탕 (41, 51, 66))
//==============================================================================
fn count_lit(pixels: &[u8]) -> usize {
	pixels.chunks_exact(4).filter(|pixel| pixel[0] != 41 || pixel[1] != 51 || pixel[2] != 66).count()
}

//==============================================================================
/// 2 번 UV 사각형 GLB. (화면을 덮는 사각형, 노멀 없음, UV (0.5, 0.5), 2 번 UV (0.25, 0.75), 번호 0 1 2 0 2 3, 원본 buildQuadGlb)
//==============================================================================
fn build_quad_glb(has_second_uv: bool) -> Vec<u8> {
	let positions: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0];
	let first_uvs = [0.5f32; 8];
	let second_uvs: [f32; 8] = [0.25, 0.75, 0.25, 0.75, 0.25, 0.75, 0.25, 0.75];
	let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
	let mut binary: Vec<u8> = Vec::with_capacity(124);
	binary.extend(positions.iter().flat_map(|value| value.to_le_bytes()));
	binary.extend(first_uvs.iter().flat_map(|value| value.to_le_bytes()));
	binary.extend(second_uvs.iter().flat_map(|value| value.to_le_bytes()));
	binary.extend(indices.iter().flat_map(|value| value.to_le_bytes()));
	let attributes = if has_second_uv {
		"{\"POSITION\":0,\"TEXCOORD_0\":1,\"TEXCOORD_1\":2}"
	}
	else {
		"{\"POSITION\":0,\"TEXCOORD_0\":1}"
	};
	let mut json_text = format!("{{\"asset\":{{\"version\":\"2.0\"}},\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\"meshes\":[{{\"primitives\":[{{\"attributes\":{},\"indices\":3}}]}}],\"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":4,\"type\":\"VEC3\",\"min\":[-1,-1,0],\"max\":[1,1,0]}},{{\"bufferView\":1,\"componentType\":5126,\"count\":4,\"type\":\"VEC2\"}},{{\"bufferView\":2,\"componentType\":5126,\"count\":4,\"type\":\"VEC2\"}},{{\"bufferView\":3,\"componentType\":5123,\"count\":6,\"type\":\"SCALAR\"}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":48}},{{\"buffer\":0,\"byteOffset\":48,\"byteLength\":32}},{{\"buffer\":0,\"byteOffset\":80,\"byteLength\":32}},{{\"buffer\":0,\"byteOffset\":112,\"byteLength\":12}}],\"buffers\":[{{\"byteLength\":124}}]}}", attributes);
	while json_text.len() % 4 != 0 {
		json_text.push(' ');
	}
	let total_length = 12 + 8 + json_text.len() + 8 + 124;
	let mut glb: Vec<u8> = Vec::with_capacity(total_length);
	glb.extend(0x46546c67u32.to_le_bytes());
	glb.extend(2u32.to_le_bytes());
	glb.extend((total_length as u32).to_le_bytes());
	glb.extend((json_text.len() as u32).to_le_bytes());
	glb.extend(0x4e4f534au32.to_le_bytes());
	glb.extend(json_text.as_bytes());
	glb.extend(124u32.to_le_bytes());
	glb.extend(0x004e4942u32.to_le_bytes());
	glb.extend(&binary);
	glb
}

//==============================================================================
/// 사각형 가운데 화소. (원본 readQuadCenter)
//==============================================================================
fn read_quad_center(gl: &GlContext, target: &CaptureTarget, renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel) -> ([u8; 4], u32) {
	let identity_matrix = Matrix4::create_identity();
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.disable(glow::CULL_FACE);
		gl.disable(glow::DEPTH_TEST);
		gl.clear_color(0.0, 0.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.draw(gl, skinned_model, identity_matrix.get_elements(), identity_matrix.get_elements(), 0.0, 0.0, 0.0);
	let (pixels, error) = read_target(gl, target);
	let pixel_offset = ((HEIGHT / 2) * WIDTH + WIDTH / 2) * 4;
	([pixels[pixel_offset], pixels[pixel_offset + 1], pixels[pixel_offset + 2], pixels[pixel_offset + 3]], error)
}

//==============================================================================
/// FBX 노드 레코드 하나.
//==============================================================================
fn record(name: &str, properties: Vec<FbxPropertyValue>, children: Vec<FbxNodeRecord>) -> FbxNodeRecord {
	FbxNodeRecord {
		name: String::from(name),
		properties,
		children,
	}
}

//==============================================================================
/// FBX 지오메트리의 두 UV 레이어. (삼각형 하나, 2 번 UV 는 IndexToDirect, uv_layer_count 만큼 레이어를 둔다)
//==============================================================================
fn read_fbx_geometry(uv_layer_count: usize) -> vanilla::graphics3d::fbxloader::FbxGeometry {
	let first_uv_layer = record("LayerElementUV", vec![FbxPropertyValue::Int32(0)], vec![
		record("MappingInformationType", vec![FbxPropertyValue::String(String::from("ByPolygonVertex"))], Vec::new()),
		record("ReferenceInformationType", vec![FbxPropertyValue::String(String::from("Direct"))], Vec::new()),
		record("UV", vec![FbxPropertyValue::Float64array(vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6])], Vec::new()),
	]);
	let second_uv_layer = record("LayerElementUV", vec![FbxPropertyValue::Int32(1)], vec![
		record("MappingInformationType", vec![FbxPropertyValue::String(String::from("ByPolygonVertex"))], Vec::new()),
		record("ReferenceInformationType", vec![FbxPropertyValue::String(String::from("IndexToDirect"))], Vec::new()),
		record("UV", vec![FbxPropertyValue::Float64array(vec![0.7, 0.8, 0.9, 1.0])], Vec::new()),
		record("UVIndex", vec![FbxPropertyValue::Int32array(vec![1, 0, 1])], Vec::new()),
	]);
	let mut children = vec![
		record("Vertices", vec![FbxPropertyValue::Float64array(vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])], Vec::new()),
		record("PolygonVertexIndex", vec![FbxPropertyValue::Int32array(vec![0, 1, -3])], Vec::new()),
		first_uv_layer,
	];
	if uv_layer_count > 1 {
		children.push(second_uv_layer);
	}
	let geometry = record("Geometry", vec![FbxPropertyValue::Int64(100)], children);
	let objects = record("Objects", Vec::new(), vec![geometry]);
	let connections = record("Connections", Vec::new(), Vec::new());
	let scene_data = FbxLoader::new().interpret(&[objects, connections]).expect("시험 실패: FBX 해석");
	scene_data.geometry_by_id.get(100).expect("시험 실패: 지오메트리").clone()
}

//==============================================================================
/// 값을 소수 한 자리로. (원본 Math.round(value * 10) / 10)
//==============================================================================
fn round_tenth(values: &[f64]) -> Vec<f64> {
	values.iter().map(|value| (value * 10.0).round() / 10.0).collect()
}

//==============================================================================
fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let target = create_target(gl);
	let mut check_count = 0u32;
	let mut check = |condition: bool, message: String| {
		check_count += 1;
		assert!(condition, "시험 실패: {}", message);
	};
	let mut error_list = Vec::new();

	// 여우. (엔진 렌더러, 옛 꼴 렌더러, 자리를 적지 않은 옛 꼴 렌더러)
	let mut standard_renderer = SkinnedModelRenderer::new(gl, None, None).expect("시험 실패: 엔진 렌더러");
	let mut old_renderer = SkinnedModelRenderer::new(gl, None, Some(&read_old_vertex_shader_source(true))).expect("시험 실패: 옛 꼴 렌더러");
	let mut unplaced_renderer = SkinnedModelRenderer::new(gl, None, Some(&read_old_vertex_shader_source(false))).expect("시험 실패: 자리를 적지 않은 옛 꼴 렌더러");
	let mut standard_model = load_fox(gl, &standard_renderer);
	let mut old_model = load_fox(gl, &old_renderer);
	let (standard_pixels, error) = read_fox_frame(gl, &target, &mut standard_renderer, &mut standard_model);
	error_list.push(error);
	let (old_pixels, error) = read_fox_frame(gl, &target, &mut old_renderer, &mut old_model);
	error_list.push(error);
	let (cross_pixels, error) = read_fox_frame(gl, &target, &mut old_renderer, &mut standard_model);
	error_list.push(error);
	let (unplaced_pixels, error) = read_fox_frame(gl, &target, &mut unplaced_renderer, &mut standard_model);
	error_list.push(error);
	let (old_model_standard_pixels, error) = read_fox_frame(gl, &target, &mut standard_renderer, &mut old_model);
	error_list.push(error);
	let standard_layout = SkinnedModel::read_vertex_layout(gl, &standard_renderer.get_shader_program());
	let depth_layout = SkinnedModel::read_vertex_layout(gl, standard_renderer.get_depth_shader_program());
	let old_layout = SkinnedModel::read_vertex_layout(gl, &old_renderer.get_shader_program());
	let unplaced_layout = SkinnedModel::read_vertex_layout(gl, &unplaced_renderer.get_shader_program());

	// 2 번 UV 사각형.
	let mut uv_renderer = SkinnedModelRenderer::new(gl, Some(UV_FRAGMENTSHADER_SOURCE), Some(UV_VERTEXSHADER_SOURCE)).expect("시험 실패: 2 번 UV 렌더러");
	let mut second_uv_model = SkinnedModel::load_from_bytes(gl, &build_quad_glb(true), &uv_renderer).expect("시험 실패: 2 번 UV 사각형");
	let mut first_uv_only_model = SkinnedModel::load_from_bytes(gl, &build_quad_glb(false), &uv_renderer).expect("시험 실패: UV 하나 사각형");
	let (second_uv_color, error) = read_quad_center(gl, &target, &mut uv_renderer, &mut second_uv_model);
	error_list.push(error);
	let (first_uv_only_color, error) = read_quad_center(gl, &target, &mut uv_renderer, &mut first_uv_only_model);
	error_list.push(error);
	let second_uv_read = second_uv_model.get_drawable_list()[0].mesh_description.second_texture_coordinates.clone();
	let uv_layout = SkinnedModel::read_vertex_layout(gl, &uv_renderer.get_shader_program());

	// FBX UV 레이어 둘.
	let fbx_geometry = read_fbx_geometry(2);
	let single_uv_geometry = read_fbx_geometry(1);

	println!("오류 {:?}, 여우 화소 {}, 옛 꼴과 다름 {}, 엇갈림 {}, 자리 없음 {}, 옛 꼴 모형을 엔진 렌더러로 {}, 2 번 UV 색 {:?}, UV 하나 색 {:?}", error_list, count_lit(&standard_pixels), count_different(&old_pixels, &standard_pixels), count_different(&cross_pixels, &standard_pixels), count_different(&unplaced_pixels, &standard_pixels), count_different(&old_model_standard_pixels, &standard_pixels), second_uv_color, first_uv_only_color);
	check(error_list.iter().all(|error| *error == 0), format!("GL 오류 없음 ({:?})", error_list));
	check(count_lit(&standard_pixels) > 1000, format!("여우가 그려짐 ({})", count_lit(&standard_pixels)));
	check(standard_layout.is_none() && depth_layout.is_none(), String::from("엔진 본 패스와 깊이 프로그램은 표준 꼴"));
	let old_layout_key = old_layout.as_ref().map(|vertex_layout| vertex_layout.key.clone());
	check(old_layout_key.as_deref() == Some("vertexPosition=0,vertexNormal=1,vertexTextureCoordinate=2,vertexJoints=3i,vertexWeights=4"), format!("옛 꼴 프로그램의 꼴 열쇠 ({:?})", old_layout_key));
	let unplaced_names = unplaced_layout.as_ref().map(|vertex_layout| vertex_layout.attribute_list.iter().map(|attribute| format!("{}{}", attribute.name, if attribute.is_integer { "i" } else { "" })).collect::<Vec<String>>().join(","));
	check(unplaced_names.as_deref() == Some("vertexPosition,vertexNormal,vertexTextureCoordinate,vertexJointsi,vertexWeights"), format!("자리를 적지 않은 옛 꼴 프로그램도 이름으로 찾음 ({:?})", unplaced_names));
	check(count_different(&old_pixels, &standard_pixels) == 0, format!("옛 꼴 정점 셰이더 렌더러가 읽은 모형이 엔진 렌더러와 바이트까지 같음 ({})", count_different(&old_pixels, &standard_pixels)));
	check(count_different(&cross_pixels, &standard_pixels) == 0, format!("엔진 렌더러가 읽은 모형을 옛 꼴 렌더러로 그려도 같음 ({})", count_different(&cross_pixels, &standard_pixels)));
	check(count_different(&unplaced_pixels, &standard_pixels) == 0, format!("자리를 적지 않은 옛 꼴 정점 셰이더도 같음 ({})", count_different(&unplaced_pixels, &standard_pixels)));
	check(count_different(&old_model_standard_pixels, &standard_pixels) == 0, format!("옛 꼴 렌더러가 읽은 모형을 엔진 렌더러로 그려도 같음 ({})", count_different(&old_model_standard_pixels, &standard_pixels)));
	check(uv_layout.is_none(), String::from("vertexUv 를 12 에 둔 사용자 정점 셰이더는 표준 꼴"));
	check(second_uv_color[0].abs_diff(64) <= 1 && second_uv_color[1].abs_diff(191) <= 1 && second_uv_color[2].abs_diff(128) <= 1, format!("2 번 UV 가 vertexUv 의 zw 로 읽힘 ({:?})", second_uv_color));
	check(first_uv_only_color[0] == 0 && first_uv_only_color[1] == 255 && first_uv_only_color[2].abs_diff(128) <= 1, format!("2 번 UV 가 없으면 zw 는 (0, 1) ({:?})", first_uv_only_color));
	check(second_uv_read.as_ref().is_some_and(|second_uv| second_uv[0] == 0.25 && second_uv[1] == 0.75), format!("GLB TEXCOORD_1 을 second_texture_coordinates 로 읽음 (평평한 노멀 풀기 뒤, {:?})", second_uv_read.as_ref().map(|second_uv| &second_uv[0..2])));
	let fbx_second_uv = fbx_geometry.second_texture_coordinates.as_deref().map(round_tenth);
	check(fbx_second_uv == Some(vec![0.9, 1.0, 0.7, 0.8, 0.9, 1.0]), format!("FBX 두 번째 UV 레이어 ({:?})", fbx_second_uv));
	check(round_tenth(&fbx_geometry.texture_coordinates) == vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6], format!("FBX 첫 UV 레이어는 그대로 ({:?})", fbx_geometry.texture_coordinates));
	check(single_uv_geometry.second_texture_coordinates.is_none(), String::from("UV 레이어가 하나면 2 번 UV 는 None"));

	standard_model.destroy(gl);
	old_model.destroy(gl);
	second_uv_model.destroy(gl);
	first_uv_only_model.destroy(gl);
	println!("skinnedvertexlayout 통과 ({} 건 확인)", check_count);
}
