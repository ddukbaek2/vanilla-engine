//==============================================================================
//! 툰 머티리얼과 인스턴스 꼴. (vanilla.js graphics3d/toon/toonmaterial.js)
//! - ToonMaterial: ToonRenderer 의 몸 셰이더에 끼울 셰이더 조각, 게임마다의 확장 자리.
//!   번호, 이름, 조각과 재질 상태(그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 간접광, 안개)는 담은 MaterialBase(get_material_base)가 든다. 툰 그리기는 이 가운데 그리기 차례, 면 버리기, 깊이 비교, 스텐실, 그림자 드리움을 읽는다. (그리기 꼴의 render_queue, cull_mode, depth_compare, stencil_state 가 먼저고, 그림자는 재질과 꼴이 둘 다 켜야 드리운다)
//!   엔진의 표준 기능(텍스처, 빛, 틴트, 섞기)으로 되지 않는 무늬나 연출만 조각으로 넣는다. 조각이 없는 칸은 엔진의 빈 함수가 들어간다.
//!   - uniform_chunk: 조각 셰이더의 맨 위 칸에 들어간다. 유니폼, 상수, 함수, 정점 조각이 내보낸 in 을 적는다.
//!   - surface_chunk: void applySurface(inout ToonSurface surface) 를 정의한다. 엔진이 꼭짓점 색, 텍스처, 데칼을 셈한 뒤, 틴트와 빛 전에 부른다.
//!     ToonSurface { vec3 baseColor (감마 색 공간은 sRGB, 선형 색 공간은 선형, sRGB 색을 섞을 때는 toSurfaceColor 로 바꿔 넣는다), float alpha, vec3 emission (선형), vec3 normal (월드, 단위), float glow (꼭짓점 빛남), bool isUnlit,
//!                   vec4 detail (꼭짓점 무늬 번호와 무늬 색), vec2 uv, vec2 uv1 (2 번 UV, 없으면 (0, 1)), vec3 localPosition (모형 좌표), vec3 worldPosition, vec3 viewDirection (면에서 카메라 쪽, 단위),
//!                 float shadeOffset (빛을 받는 몫에 더할 값, 그늘 경계를 옮김), float specularMask (하이라이트 배), float rimMask (림 빛 배), float matcapMask (매트캡 세기 배, 그리기 꼴 mask_texture 의 B, 없으면 1) }
//!     칸은 surface.uv 처럼 하나씩 읽고 고친다. 고친 자리, UV, 노멀, 보는 쪽은 뒤의 빛 셈이 그대로 따른다. 표면을 다른 변수에 베끼거나 값으로 받은 표면을 고치면 일부 안드로이드 GPU 에서 이 칸들이 16 비트로 줄어 무늬와 그림자가 거칠어진다.
//!     (그 GPU 는 조각 셰이더의 구조체를 16 비트로 담아 엔진이 이 칸들을 구조체 밖에 둔다. 베낀 조각은 구조체 그대로 짓는다, surfacefield.rs)
//!   - light_chunk: void applyLight(ToonSurface surface, inout ToonLighting lighting) 를 정의한다. 엔진이 해, 바탕빛, 채움, 점광과 스포트라이트, 하이라이트, 림을 모은 뒤 합치기 전에 부른다.
//!     ToonLighting { vec3 irradiance (바탕색에 곱할 빛, 그늘 램프를 거친 것), vec3 specular (더할 하이라이트), vec3 rim (더할 림 빛), float shadow (0 ~ 1), float sunLevel (해를 받는 밝기 단계 0 ~ 1) }
//!   합치기는 max(바탕색 x irradiance, 바탕색 x minimumBrightness) + specular x specularMask + rim x rimMask + 빛남 이다. (minimumBrightness 는 그리기 꼴 minimum_brightness, 기본 0)
//!   - vertex_chunk: 정점 셰이더(몸, 바깥선, 그림자 깊이 셋 모두)의 맨 위 칸에 들어가고 void applyVertex(inout ToonVertex vertex) 를 정의한다. 월드로 옮기기 전에 부른다.
//!     ToonVertex { vec3 localPosition, vec3 localNormal, vec3 color, vec2 material, vec4 detail, vec2 uv, vec2 uv1, vec4 tint, vec4 emissive, mat4 modelMatrix }
//!     인스턴스 꼴(ToonInstanceLayout)의 사용자 어트리뷰트는 그 이름의 in 으로 읽는다. 셋 모두에 들어가므로 몸에만 있는 out 은 쓰지 않는다. (꼭짓점 어트리뷰트 이름 대신 vertex 의 칸을 쓴다)
//!     노멀은 mat3(modelMatrix) 로 옮긴다. 크기가 고르지 않으면 localNormal 을 그 크기의 제곱으로 나눠 둔다.
//!   - 셰이더에는 엔진의 toLinear(vec3) (sRGB 를 선형으로, 감마 색 공간은 pow 2.2, 선형 색 공간은 sRGB 표준 곡선), toSurfaceColor(vec3) (sRGB 를 baseColor 의 공간으로) 와 RECIPROCAL_PI 가 있다.
//!     선형 색 공간(ColorSpace::Linear)이면 소스에 #define VANILLA_COLOR_SPACE_LINEAR 1 이 있고 엔진이 묶는 색 텍스처는 GPU 가 선형으로 풀어 준다. (ToonTextureOptions 의 is_color_data)
//!   - 텍스처는 그리기의 textures([(유니폼 이름, 텍스처)])로 넘긴다. 엔진이 쓰지 않는 유닛(8 부터, TOON_MAXIMUM_MATERIAL_TEXTURES 개까지)을 차례로 묶고 그 이름의 sampler2D 유니폼에 유닛을 넣는다.
//!   - 그리기마다 다른 유니폼은 on_before_draw(program, gl, ToonProgramKind) 에서 쓴다. 엔진의 유니폼은 엔진이 다시 쓰므로 머티리얼의 것만 쓴다.
//! - ToonInstanceLayout: 인스턴스 하나의 어트리뷰트 차례. (ToonRenderer::create_instance_buffer 와 draw_mesh_instance_buffer 가 쓴다)
//!   어트리뷰트마다 (이름, 크기). 이름이 instanceMatrix(16) 면 모형 행렬, instanceTint(4) 면 곱하는 색으로 엔진이 읽는다.
//!   instanceMatrix 는 아핀 3x4 로 읽고 아래 줄 네 칸(원소 3, 7, 11, 15)은 그 인스턴스의 빛남(sRGB r, g, b 와 선형 세기, vertex.emissive)이다. Matrix4 원소를 그대로 담으면 빛남이 없다.
//!   instanceLineId(1) 는 화면 공간 바깥선의 인스턴스마다 선 번호다. (ToonScreenOutline::draw_mesh_instance_buffer, ToonDrawQueue::add_mesh_instance_buffer)
//!   사용자 어트리뷰트의 마지막 자리(TOON_INSTANCE_LINE_ID_LOCATION)를 쓰므로 이것이 있으면 사용자 어트리뷰트는 하나 적게 넣는다. 정점 조각도 그 이름으로 읽을 수 있다.
//!   그 밖의 이름은 사용자 어트리뷰트다. TOON_MAXIMUM_INSTANCE_ATTRIBUTES 개까지, 크기 1 ~ 4. 정점 조각이 그 이름의 in 으로 읽는다. (자리 13 부터)
//!   instanceMatrix 가 없으면 모형 행렬은 단위 행렬이다. 정점 조각이 vertex.modelMatrix 를 지어 넣는다. instanceTint 가 없으면 틴트는 1 이다.
//! - 원본은 머티리얼을 꼴 객체({ uniformChunk, ... })로 짓는다. 러스트 판은 ToonMaterialChunks 를 넘긴다.
//!
//! # 예제
//! 표면 조각으로 줄무늬를 넣고 텍스처와 유니폼을 그리기마다 넘기기
//! ```rust,no_run
//! use vanilla::{create_box_geometry, GlContext, Matrix4, MeshBuilder, ShaderProgram, ToonDrawOptions, ToonMaterialChunks, ToonPartOptions, ToonProgramKind, ToonRenderer, ToonTextureOptions, Vector3};
//!
//! fn draw_stripe(gl: &vanilla::GlContext) -> Result<(), String> {
//! 	let mut renderer = ToonRenderer::new(gl)?;
//! 	let material = renderer.create_material(ToonMaterialChunks {
//! 		name: String::from("stripe"),
//! 		uniform_chunk: String::from("uniform sampler2D stripeTexture;\nuniform float stripeShift;\n"),
//! 		surface_chunk: String::from("void applySurface(inout ToonSurface surface) {
//! 			float stripe = texture(stripeTexture, vec2(surface.localPosition.y * 4.0 + stripeShift, 0.5)).r;
//! 			surface.baseColor *= mix(0.5, 1.0, stripe);
//! 		}"),
//! 		..ToonMaterialChunks::default()
//! 	});
//! 	let stripe_texture = renderer.create_texture(gl, 2, 1, &[255, 255, 255, 255, 0, 0, 0, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() })?;
//! 	let mut builder = MeshBuilder::new();
//! 	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#80c0e0", ToonPartOptions::default());
//! 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
//! 	let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 2.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
//! 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
//! 	let set_shift = |program: &ShaderProgram, gl: &vanilla::GlContext, _kind: ToonProgramKind| unsafe {
//! 		gl.uniform_1_f32(program.get_uniform_location(gl, "stripeShift").as_ref(), 0.25);
//! 	};
//! 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions {
//! 		material: Some(&material),
//! 		textures: &[("stripeTexture", stripe_texture)],
//! 		on_before_draw: Some(&set_shift),
//! 		..ToonDrawOptions::default()
//! 	});
//! 	renderer.end_frame(gl);
//! 	Ok(())
//! }
//! ```
//! <!-- image: toon-material.webp -->
//==============================================================================
use crate::graphics3d::toon::toonuvmotion::ToonUvMotion;
use crate::graphics3d::materialbase::{CullMode, MaterialBase};

pub use crate::graphics3d::renderer3d::{ToonInstanceAttribute, TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION, TOON_INSTANCE_LINE_ID_LOCATION, TOON_INSTANCE_LINE_ID_NAME, TOON_INSTANCE_MATRIX_NAME, TOON_INSTANCE_TINT_NAME, TOON_MAXIMUM_INSTANCE_ATTRIBUTES};
use crate::graphics3d::renderer3d::InstanceLayout3D;

//==============================================================================
/// 섞는 방식. (Alpha 는 곧은 알파 SRC_ALPHA, Premultiplied 는 미리 곱한 알파 ONE, Additive 는 더하기 ONE, ONE)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonBlendMode {
	/// 곧은 알파. (SRC_ALPHA, ONE_MINUS_SRC_ALPHA)
	#[default]
	Alpha,
	/// 미리 곱한 알파. (ONE, ONE_MINUS_SRC_ALPHA)
	Premultiplied,
	/// 더하기. (ONE, ONE)
	Additive,
}

//==============================================================================
/// 매트캡을 섞는 방식. (Multiply 는 색에 곱함, Add 는 색에 더함, 유니티 툰 셰이더의 MatCap 섞기와 같다)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonMatcapBlend {
	/// 색에 곱한다.
	#[default]
	Multiply,
	/// 색에 더한다.
	Add,
}

//==============================================================================
/// 그늘 색 텍스처를 쓰는 방식. (Multiply 는 그늘 쪽 바탕색에 텍셀을 곱함, Replace 는 그늘 쪽 바탕색을 텍셀로 바꿈, 원본 ToonShadeColorBlend)
/// - Multiply 는 길티기어 Xrd 의 틴트 텍스처(그늘에서 얼마나 어두워지는지), Replace 는 유니티 툰 셰이더의 1st Shade Map 과 lilToon 의 그늘 색 텍스처(그늘 색을 그림으로) 꼴이다.
/// - Replace 로 유니티 툰 셰이더처럼 쓰려면 그늘 램프의 그늘 단 색을 밝게 두어 텍스처 색이 그대로 보이게 한다.
///
/// # 예제
/// 그늘 쪽만 붉은 기를 곱하기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonShadeColorBlend, ToonTextureOptions, Vector3};
///
/// fn draw_tinted_shade(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let shade_color_texture = renderer.create_texture(gl, 1, 1, &[230, 150, 170, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() })?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { shade_color_texture: Some(shade_color_texture), shade_color_blend: ToonShadeColorBlend::Multiply, ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	renderer.delete_texture(gl, shade_color_texture);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonShadeColorBlend {
	/// 그늘 쪽 바탕색에 텍셀을 곱한다.
	#[default]
	Multiply,
	/// 그늘 쪽 바탕색을 텍셀로 바꾼다.
	Replace,
}

//==============================================================================
/// 바깥선 껍데기에 바탕색을 섞는 방식. (그리기 꼴 outline_base_color_mode, 몫은 outline_base_color_blend, 바탕색은 껍데기의 꼭짓점 색 x 바탕 텍스처 x 틴트, 원본 ToonOutlineBaseColorMode)
/// - Multiply 는 바깥선 색에 mix(1, 바탕색, 몫) 을 곱한다. (유니티 툰 셰이더의 Blend Base Color to Outline, 바탕색이 어두운 자리는 선도 어둡다)
/// - Replace 는 바깥선 색을 바탕색 x outline_base_color_scale 쪽으로 몫만큼 섞는다. (바탕색을 어둡게 한 색 선, 배 0.42 같은 값)
/// - https://docs.unity3d.com/Packages/com.unity.toonshader@0.16/manual/Outline.html "Outline color can be set directly or blended with the character's base colors."
///
/// # 예제
/// 바탕색을 0.42 배로 어둡게 한 색 선
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonOutlineBaseColorMode, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_colored_outline(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#e08060", ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { outline_base_color_blend: 1.0, outline_base_color_mode: ToonOutlineBaseColorMode::Replace, outline_base_color_scale: 0.42, ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	renderer.delete_mesh(gl, mesh);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonOutlineBaseColorMode {
	/// 바깥선 색에 mix(1, 바탕색, 몫) 을 곱한다. (기본)
	#[default]
	Multiply,
	/// 바깥선 색을 바탕색 x 배 쪽으로 몫만큼 섞는다.
	Replace,
}

//==============================================================================
/// 디졸브가 녹는 차례를 읽는 곳. (그리기 꼴 dissolve_mode, 진행은 dissolve_amount, 값이 진행보다 작은 곳부터 녹는다, 원본 ToonDissolveMode)
/// - Mask 는 컨트롤 텍스처(control_texture)의 A, Uv 는 텍스처 좌표를 dissolve_origin 에서 dissolve_direction 쪽으로 잰 몫, Position 은 모형의 처음 자리(모프와 뼈대를 걸기 전)로 잰 몫이다.
/// - lilToon Dissolve (<https://lilxyzw.github.io/lilToon/ja_JP/advanced/dissolve.html>) "出現・退場アニメーションや変身エフェクト、部分的に溶ける表現"
///
/// # 예제
/// 아래부터 위로 반쯤 녹은 모형
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDissolveMode, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_dissolving(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#e08060", ToonPartOptions::default());
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.5, dissolve_origin: [0.0, -0.5, 0.0], dissolve_direction: [0.0, 1.0, 0.0], dissolve_noise_strength: 0.2, ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	renderer.delete_mesh(gl, mesh);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonDissolveMode {
	/// 끔. (기본)
	#[default]
	None,
	/// 컨트롤 텍스처의 A.
	Mask,
	/// 텍스처 좌표.
	Uv,
	/// 모형의 처음 자리.
	Position,
}

//==============================================================================
/// 해 방향 덮기(그리기 꼴 sun_direction_override)의 방향을 읽는 공간. (Object 는 모형 행렬, View 는 카메라, World 는 월드 그대로, 원본 ToonSunDirectionSpace)
/// - Object 는 모형이 돌면 빛도 같이 돌아 모형의 같은 쪽이 늘 밝고, View 는 카메라가 돌아도 화면의 같은 쪽이 밝다. (lilToon 의 オブジェクトの向きに追従, 길티기어 Xrd 의 캐릭터마다 빛 방향)
///
/// # 예제
/// 모형을 돌려도 모형의 왼쪽 위가 밝게
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonSunDirectionSpace, Vector3};
///
/// fn draw_object_lit(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_rotation_y(1.2), ToonDrawOptions { sun_direction_override: Some([1.0, -1.0, -0.5]), sun_direction_space: ToonSunDirectionSpace::Object, ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonSunDirectionSpace {
	/// 모형 행렬의 3x3 을 곱한다. (원본 "object")
	#[default]
	Object,
	/// 보기 회전의 역(전치)을 곱한다. (카메라 공간의 방향, 원본 "view")
	View,
	/// 월드 방향 그대로. (원본 "world")
	World,
}

//==============================================================================
/// 해 방향 덮기를 장면 해 방향과 합치는 방식. (Replace 는 덮은 방향으로 바꿈, Add 는 장면 해 방향에 더해 정규화, 원본 ToonSunDirectionBlend)
/// - Replace 는 유니티 툰 셰이더의 내장 빛 방향(_Is_BLD), Add 는 lilToon 의 ライト方向のオーバーライド 꼴이다.
///
/// # 예제
/// 장면 해에 위쪽 빛을 조금 더하기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonSunDirectionBlend, ToonSunDirectionSpace, Vector3};
///
/// fn draw_added_sun(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { sun_direction_override: Some([0.0, -0.5, 0.0]), sun_direction_space: ToonSunDirectionSpace::World, sun_direction_blend: ToonSunDirectionBlend::Add, ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonSunDirectionBlend {
	/// 덮은 방향으로 바꾼다. (원본 "replace")
	#[default]
	Replace,
	/// 장면 해 방향(길이 1)에 덮은 방향(준 길이가 무게)을 더해 정규화한다. (원본 "add")
	Add,
}

//==============================================================================
/// 꼭짓점 무늬 칸(vertexDetail, vec4)의 채널. (그리기 꼴 vertex_shade_offset_channel, vertex_diffuse_channel 이 고른다, 원본 ToonVertexDetailChannel)
///
/// # 예제
/// 무늬 칸 x 로 그늘 문턱을 옮기고 y 로 확산 세기를 줄이기
/// ```rust,no_run
/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonVertexDetailChannel, Vector3};
///
/// fn draw_vertex_shaded(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_sphere_geometry(0.5, 24, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { detail: [0.7, 0.4, 0.0, 0.0], ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { vertex_shade_offset_channel: Some(ToonVertexDetailChannel::X), vertex_diffuse_channel: Some(ToonVertexDetailChannel::Y), ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToonVertexDetailChannel {
	/// 무늬 칸 첫째. (GLB 의 ToonVertexColorUsage::Detail 이면 COLOR_0 의 R, 원본 "x")
	X,
	/// 둘째. (G, 원본 "y")
	Y,
	/// 셋째. (B, 원본 "z")
	Z,
	/// 넷째. (A, 원본 "w")
	W,
}

impl ToonVertexDetailChannel {
	//==============================================================================
	/// 채널 번호. (X 0, Y 1, Z 2, W 3, 셰이더의 vertexShadeSettings 에 올리는 값, 원본 readVertexDetailChannelIndex)
	//==============================================================================
	pub(crate) fn get_index(self) -> usize {
		match self {
			ToonVertexDetailChannel::X => 0,
			ToonVertexDetailChannel::Y => 1,
			ToonVertexDetailChannel::Z => 2,
			ToonVertexDetailChannel::W => 3,
		}
	}
}

//==============================================================================
/// 머리카락 결 접선의 UV 쪽. (V 는 UV 의 v 쪽, U 는 u 쪽, 원본 그리기 꼴 hairTangentAxis 의 "v", "u")
/// - 접선은 노멀 맵과 같은 화면 미분 틀에서 읽으니 모형에 접선 어트리뷰트가 없어도 된다. 머리카락 결이 v 를 따라 내려가는 UV 면 V(기본), u 를 따라가면 U 다.
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonHairTangentAxis {
	/// UV 의 v 쪽 접선. (원본 "v")
	#[default]
	V,
	/// UV 의 u 쪽 접선. (원본 "u")
	U,
}

//==============================================================================
/// 인스턴스 버퍼의 쓰임. (Static 은 한 번 올리고 오래 그림, Dynamic 은 자주 고침)
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToonBufferUsage {
	/// 한 번 올려 오래 쓴다. (STATIC_DRAW)
	#[default]
	Static,
	/// 자주 고친다. (DYNAMIC_DRAW)
	Dynamic,
}

//==============================================================================
/// 머티리얼의 셰이더 조각. (빈 글이면 엔진의 빈 함수)
///
/// # 예제
/// 표면 조각만 준 머티리얼
/// ```rust
/// use vanilla::{ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks {
/// 	name: String::from("darken"),
/// 	surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.5; }"),
/// 	..ToonMaterialChunks::default()
/// });
/// assert_eq!(material.get_name(), "darken");
/// assert!(material.get_light_chunk().is_empty());
/// ```
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct ToonMaterialChunks {
	/// 이름. (알림 글에 쓴다)
	pub name: String,
	/// 유니폼 조각. (조각 셰이더의 맨 위 칸, 유니폼, 상수, 함수, 정점 조각이 내보낸 in)
	pub uniform_chunk: String,
	/// 표면 조각. (void applySurface(inout ToonSurface surface) 를 정의한다)
	pub surface_chunk: String,
	/// 빛 조각. (void applyLight(ToonSurface surface, inout ToonLighting lighting) 를 정의한다)
	pub light_chunk: String,
	/// 정점 조각. (정점 셰이더 셋의 맨 위 칸, void applyVertex(inout ToonVertex vertex) 를 정의한다)
	pub vertex_chunk: String,
}

//==============================================================================
/// 툰 머티리얼. (머리말 참고, 셰이더 조각과 번호)
///
/// # 예제
/// 빛 조각으로 림을 키우고 정점 조각으로 기울이기
/// ```rust,no_run
/// use vanilla::{ToonMaterialChunks, ToonRenderer};
///
/// fn prepare_lean_rim(gl: &vanilla::GlContext, renderer: &mut ToonRenderer) -> Result<(), String> {
/// 	let material = renderer.create_material(ToonMaterialChunks {
/// 		name: String::from("leanRim"),
/// 		light_chunk: String::from("void applyLight(ToonSurface surface, inout ToonLighting lighting) { lighting.rim *= 2.0; }"),
/// 		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.x += vertex.localPosition.y * 0.2; }"),
/// 		..ToonMaterialChunks::default()
/// 	});
/// 	if !renderer.prepare_material(gl, Some(&material), None, false) {
/// 		return Err(format!("shader failed: {}", material.get_name()));
/// 	}
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ToonMaterial {
	/// 번호, 이름, 조각과 재질 상태, 샘플러 수. (원본은 MaterialBase 를 상속한다, 면 버리기 처음 값 Back, 안개 받음 처음 값 false)
	material_base: MaterialBase,
	/// 텍스처 좌표의 움직임. (주지 않았으면 None)
	uv_motion: Option<ToonUvMotion>,
}

impl ToonMaterial {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `chunks`: 이름과 셰이더 조각. (빈 글인 칸은 엔진의 빈 함수)
	///
	/// # 돌려줌
	/// 새 머티리얼. (번호는 머티리얼마다 다르다)
	//==============================================================================
	pub fn new(chunks: ToonMaterialChunks) -> ToonMaterial {
		let material_base = MaterialBase::new(chunks);
		material_base.initialize_defaults(CullMode::Back, false);
		ToonMaterial { material_base, uv_motion: None }
	}

	//==============================================================================
	/// 재질 바탕 반환. (그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 간접광, 안개, 원본은 ToonMaterial 이 MaterialBase 를 상속해 바로 부른다)
	/// - 툰 그리기는 이 가운데 그리기 차례, 면 버리기, 깊이 비교, 스텐실, 그림자 드리움을 읽는다. (그리기 꼴의 render_queue, cull_mode, depth_compare, stencil_state 가 먼저고, 그림자는 재질과 꼴이 둘 다 켜야 드리운다)
	///
	/// # 돌려줌
	/// 이 머티리얼의 재질 바탕.
	///
	/// # 예제
	/// 툰 재질의 처음 값 읽기
	/// ```rust
	/// use vanilla::{CullMode, ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks::default());
	/// assert_eq!(material.get_material_base().get_cull_mode(), CullMode::Back);
	/// assert!(!material.get_material_base().get_receives_fog());
	/// assert_eq!(material.get_material_base().get_id(), material.get_id());
	/// ```
	//==============================================================================
	pub fn get_material_base(&self) -> &MaterialBase {
		&self.material_base
	}

	//==============================================================================
	/// 텍스처 좌표의 움직임 설정. (돌림과 움직임 마스크, 원본은 그리기 꼴의 uvMotion, 처음 값 None)
	/// - 그리기 꼴의 uv_transform 의 배를 건 UV 를 돌린 뒤 그 옮김을 더한다. 바탕색, 빛남, 노멀 맵, 마스크, 그늘 색, 컨트롤 텍스처, 해칭과, 껍데기 바깥선의 텍스처, 알파 시험 그림자와 선의 판의 알파 시험이 같이 움직인다.
	/// - 데칼, 라이트맵, 디졸브는 제 UV 그대로고 상자 투영에는 걸리지 않는다. 움직임을 든 재질의 그리기만 기능 비트 uvMotion 으로 그린다. (VRM MToon 의 UV Animation)
	/// - 셰이더를 고르는 것은 번호라, 베낀(clone) 재질끼리는 프로그램을 같이 쓰면서 저마다 다르게 움직일 수 있다.
	///
	/// # 인자
	/// - `uv_motion`: 움직임. (None 이면 끔)
	///
	/// # 예제
	/// 한 셰이더로 서로 다르게 도는 두 재질
	/// ```rust
	/// use vanilla::{ToonMaterial, ToonMaterialChunks, ToonUvMotion};
	///
	/// let mut left_material = ToonMaterial::new(ToonMaterialChunks::default());
	/// let mut right_material = left_material.clone();
	/// left_material.set_uv_motion(Some(ToonUvMotion { rotation: 0.5, ..ToonUvMotion::default() }));
	/// right_material.set_uv_motion(Some(ToonUvMotion { rotation: -0.5, ..ToonUvMotion::default() }));
	/// assert_eq!(left_material.get_id(), right_material.get_id());
	/// assert_eq!(right_material.get_uv_motion().map(|uv_motion| uv_motion.rotation), Some(-0.5));
	/// ```
	//==============================================================================
	pub fn set_uv_motion(&mut self, uv_motion: Option<ToonUvMotion>) {
		self.uv_motion = uv_motion;
	}

	//==============================================================================
	/// 텍스처 좌표의 움직임 반환.
	///
	/// # 돌려줌
	/// 움직임. (주지 않았으면 None)
	//==============================================================================
	pub fn get_uv_motion(&self) -> Option<ToonUvMotion> {
		self.uv_motion
	}

	//==============================================================================
	/// 번호 반환. (머티리얼마다 다르다)
	///
	/// # 돌려줌
	/// 머티리얼 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.material_base.get_id()
	}

	//==============================================================================
	/// 이름 반환. (알림 글에 쓴다)
	///
	/// # 돌려줌
	/// 이름. (주지 않았으면 빈 글)
	//==============================================================================
	pub fn get_name(&self) -> &str {
		self.material_base.get_name()
	}

	//==============================================================================
	/// 유니폼 조각 반환.
	///
	/// # 돌려줌
	/// 유니폼 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_uniform_chunk(&self) -> &str {
		self.material_base.get_uniform_chunk()
	}

	//==============================================================================
	/// 표면 조각 반환.
	///
	/// # 돌려줌
	/// 표면 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_surface_chunk(&self) -> &str {
		self.material_base.get_surface_chunk()
	}

	//==============================================================================
	/// 빛 조각 반환.
	///
	/// # 돌려줌
	/// 빛 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_light_chunk(&self) -> &str {
		self.material_base.get_light_chunk()
	}

	//==============================================================================
	/// 정점 조각 반환.
	///
	/// # 돌려줌
	/// 정점 조각. (없으면 빈 글)
	//==============================================================================
	pub fn get_vertex_chunk(&self) -> &str {
		self.material_base.get_vertex_chunk()
	}

	//==============================================================================
	/// 유니폼 조각이 선언한 샘플러 수. (원본 getSamplerCount, 몸 조각 셰이더의 샘플러 한도 TOON_MAXIMUM_SOLID_SAMPLERS 를 셀 때 렌더러가 쓴다, MaterialBase::get_sampler_count 와 같은 값)
	/// - 주석을 빼고 uniform 선언 가운데 형식이 sampler 인 것(sampler2D, samplerCube, isampler2D 같은 것)을 센다. 배열은 원소 수다.
	/// - 쓰지 않는 선언도 센다. (셰이더 컴파일러가 빼 줄지는 기기마다 달라 어느 기기에서나 같게 센다)
	///
	/// # 돌려줌
	/// 샘플러 수. (없으면 0)
	///
	/// # 예제
	/// 배열과 값 유니폼이 섞인 조각의 샘플러 세기
	/// ```rust
	/// use vanilla::{ToonMaterial, ToonMaterialChunks};
	///
	/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("stripes"), uniform_chunk: String::from("uniform sampler2D stripeTexture;\nuniform sampler2D noiseTextures[2];\nuniform float stripeShift;\n"), ..ToonMaterialChunks::default() });
	/// assert_eq!(material.get_sampler_count(), 3);
	/// ```
	//==============================================================================
	pub fn get_sampler_count(&self) -> usize {
		self.material_base.get_sampler_count()
	}
}

//==============================================================================
/// 인스턴스 꼴. (옛 이름, Renderer3D 가 쓰는 InstanceLayout3D 와 같은 타입)
///
/// # 예제
/// 옛 이름으로 꼴 짓기
/// ```rust
/// use vanilla::{InstanceLayout3D, ToonInstanceLayout};
///
/// let layout: InstanceLayout3D = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceTint", 4)]).unwrap();
/// assert_eq!(layout.get_float_count(), 20);
/// ```
//==============================================================================
pub type ToonInstanceLayout = InstanceLayout3D;

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 사용자 어트리뷰트의 자리와 선언, 맞지 않는 꼴의 오류 보기.
	//==============================================================================
	#[test]
	fn instance_layout_places_custom_attributes() {
		let layout = ToonInstanceLayout::new(&[("instanceShape", 4), ("instanceOffset", 3), ("instanceColor", 3)]).unwrap();
		assert_eq!(layout.get_float_count(), 10);
		assert!(!layout.has_matrix());
		assert_eq!(layout.get_attributes()[1].offset, 4);
		assert_eq!(layout.get_attributes()[2].location, Some(15));
		assert_eq!(layout.read_declaration_source(), "in vec4 instanceShape;\nin vec3 instanceOffset;\nin vec3 instanceColor;\n");
		let matrix_layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceTint", 4)]).unwrap();
		assert!(matrix_layout.has_matrix() && matrix_layout.has_tint());
		assert_eq!(matrix_layout.read_declaration_source(), "");
		assert!(ToonInstanceLayout::new(&[("instanceMatrix", 4)]).is_err());
		assert!(ToonInstanceLayout::new(&[("first", 1), ("second", 1), ("third", 1), ("fourth", 1)]).is_err());
		assert!(ToonInstanceLayout::new(&[("1bad", 1)]).is_err());
		assert!(ToonInstanceLayout::new(&[("twice", 1), ("twice", 2)]).is_err());
	}

	//==============================================================================
	/// 선 번호 어트리뷰트의 자리, 크기 검사, 사용자 어트리뷰트 상한 보기. (원본 ToonInstanceLayout 의 instanceLineId 와 같다)
	//==============================================================================
	#[test]
	fn instance_layout_places_line_id_at_last_location() {
		let layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1), ("instanceShape", 2)]).unwrap();
		assert!(layout.has_line_id());
		assert_eq!(layout.get_float_count(), 23);
		assert_eq!(TOON_INSTANCE_LINE_ID_LOCATION, 15);
		assert_eq!(layout.get_attributes()[2].location, Some(15));
		assert_eq!(layout.get_attributes()[3].location, Some(13));
		assert_eq!(layout.read_declaration_source(), "in float instanceLineId;\nin vec2 instanceShape;\n");
		assert!(!ToonInstanceLayout::new(&[("instanceMatrix", 16)]).unwrap().has_line_id());
		assert!(ToonInstanceLayout::new(&[("instanceLineId", 2)]).is_err());
		assert!(ToonInstanceLayout::new(&[("instanceLineId", 1), ("first", 1), ("second", 1), ("third", 1)]).is_err());
		assert!(ToonInstanceLayout::new(&[("instanceLineId", 1), ("first", 1), ("second", 1)]).is_ok());
	}

	//==============================================================================
	/// 유니폼 조각의 샘플러 수는 원본 getSamplerCount 의 정규식과 같다. (주석, 정밀도, 배열, 여러 선언자, 블록, 형식 배열, 닫지 않은 주석, 기대값은 원본을 node 로 돌려 얻음)
	//==============================================================================
	#[test]
	fn sampler_count_matches_original_pattern() {
		let source_list = [
			("/* uniform sampler2D a; */ uniform highp sampler2D b; // uniform sampler2D c;\nuniform isampler2D d[3], e;\nuniform Block { sampler2D f; };\n", 5),
			("uniform  lowp\tsamplerCube cubeTexture ;uniform usampler3D volumes[ 2 ];uniform float x;uniform sampler2DShadow s[N];", 4),
			("uniform highp x;uniform sampler2D[2] y;uniformsampler2D z;myuniform sampler2D w;uniform sampler2D /* unclosed", 0),
			("uniform mediump\nsampler2D a,\nb[4] ,c;", 6),
		];
		for (source, expected) in source_list {
			let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("t"), uniform_chunk: String::from(source), ..ToonMaterialChunks::default() });
			assert_eq!(material.get_sampler_count(), expected, "{:?}", source);
		}
		assert_eq!(ToonMaterial::new(ToonMaterialChunks::default()).get_sampler_count(), 0);
	}
}
