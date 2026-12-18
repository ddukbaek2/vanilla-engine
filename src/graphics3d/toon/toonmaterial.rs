//==============================================================================
//! 툰 머티리얼과 인스턴스 꼴. (vanilla.js graphics3d/toon/toonmaterial.js)
//! - ToonMaterial: ToonRenderer 의 몸 셰이더에 끼울 셰이더 조각, 게임마다의 확장 자리.
//!   번호, 이름, 조각과 재질 상태(그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 간접광, 안개)는 담은 MaterialBase(get_material_base)가 든다. 재질 상태는 이 판에서 렌더러가 아직 읽지 않는다.
//!   엔진의 표준 기능(텍스처, 빛, 틴트, 섞기)으로 되지 않는 무늬나 연출만 조각으로 넣는다. 조각이 없는 칸은 엔진의 빈 함수가 들어간다.
//!   - uniform_chunk: 조각 셰이더의 맨 위 칸에 들어간다. 유니폼, 상수, 함수, 정점 조각이 내보낸 in 을 적는다.
//!   - surface_chunk: void applySurface(inout ToonSurface surface) 를 정의한다. 엔진이 꼭짓점 색, 텍스처, 데칼을 셈한 뒤, 틴트와 빛 전에 부른다.
//!     ToonSurface { vec3 baseColor (감마 색 공간은 sRGB, 선형 색 공간은 선형, sRGB 색을 섞을 때는 toSurfaceColor 로 바꿔 넣는다), float alpha, vec3 emission (선형), vec3 normal (월드, 단위), float glow (꼭짓점 빛남), bool isUnlit,
//!                   vec4 detail (꼭짓점 무늬 번호와 무늬 색), vec2 uv, vec2 uv1 (2 번 UV, 없으면 (0, 1)), vec3 localPosition (모형 좌표), vec3 worldPosition, vec3 viewDirection (면에서 카메라 쪽, 단위),
//!                 float shadeOffset (빛을 받는 몫에 더할 값, 그늘 경계를 옮김), float specularMask (하이라이트 배), float rimMask (림 빛 배), float matcapMask (매트캡 세기 배, 그리기 꼴 mask_texture 의 B, 없으면 1) }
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
use crate::graphics3d::materialbase::{CullMode, MaterialBase};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};

/// 인스턴스 꼴에 넣을 수 있는 사용자 어트리뷰트 수의 상한. (어트리뷰트 자리 13, 14, 15)
pub const TOON_MAXIMUM_INSTANCE_ATTRIBUTES: usize = 3;

/// 사용자 인스턴스 어트리뷰트의 첫 자리.
pub const TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION: u32 = 13;

/// 인스턴스 꼴에서 엔진이 모형 행렬로 읽는 이름. (수 16)
pub const TOON_INSTANCE_MATRIX_NAME: &str = "instanceMatrix";

/// 인스턴스 꼴에서 엔진이 곱하는 색으로 읽는 이름. (수 4)
pub const TOON_INSTANCE_TINT_NAME: &str = "instanceTint";

/// 인스턴스 꼴에서 화면 공간 바깥선이 인스턴스마다의 선 번호로 읽는 이름. (수 1, 1 ~ TOON_SCREEN_OUTLINE_MAXIMUM_LINE_ID)
pub const TOON_INSTANCE_LINE_ID_NAME: &str = "instanceLineId";

/// 선 번호 어트리뷰트의 자리. (사용자 어트리뷰트의 마지막 자리, 선의 판 셰이더가 이 자리에서 읽는다)
pub const TOON_INSTANCE_LINE_ID_LOCATION: u32 = TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION + TOON_MAXIMUM_INSTANCE_ATTRIBUTES as u32 - 1;

/// 인스턴스 꼴마다 다른 번호를 주는 셈. (렌더러의 프로그램 캐시 열쇠, 0 은 기본, 머티리얼 번호는 MaterialBase 가 준다)
static NEXT_INSTANCE_LAYOUT_ID: AtomicU32 = AtomicU32::new(1);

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
	/// 번호, 이름, 조각과 재질 상태. (원본은 MaterialBase 를 상속한다, 면 버리기 처음 값 Back, 안개 받음 처음 값 false)
	material_base: MaterialBase,
	/// 유니폼 조각의 샘플러 수. (원본 #samplerCount, 조각이 바뀌지 않아 지을 때 센다)
	sampler_count: usize,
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
		let sampler_count = read_sampler_count(&chunks.uniform_chunk);
		let material_base = MaterialBase::new(chunks);
		material_base.initialize_defaults(CullMode::Back, false);
		ToonMaterial { material_base, sampler_count }
	}

	//==============================================================================
	/// 재질 바탕 반환. (그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 키워드, 그림자, 간접광, 안개, 원본은 ToonMaterial 이 MaterialBase 를 상속해 바로 부른다)
	/// - 재질 상태는 이 판에서 렌더러가 아직 읽지 않는다.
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
	/// 유니폼 조각이 선언한 샘플러 수. (원본 getSamplerCount, 몸 조각 셰이더의 샘플러 한도 TOON_MAXIMUM_SOLID_SAMPLERS 를 셀 때 렌더러가 쓴다)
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
		self.sampler_count
	}
}

//==============================================================================
/// GLSL 글의 sampler 유니폼 수 세기. (원본 readSamplerCount, ToonMaterial::get_sampler_count)
/// - 원본 정규식과 같은 꼴을 읽는다: 블록 주석, 줄 주석을 빈칸으로 바꾼 뒤 `\buniform\s+(?:(?:lowp|mediump|highp)\s+)?(\w+)\s+([^;{]+);`.
///   형식이 `^[iu]?sampler` 로 시작하는 것만 세고, 선언자를 쉼표로 나눠 `[숫자]` 가 있으면 그 수, 없으면 하나.
//==============================================================================
fn read_sampler_count(source: &str) -> usize {
	let text = remove_line_comments(&remove_block_comments(source));
	let bytes = text.as_bytes();
	let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
	let is_space = |byte: u8| byte.is_ascii_whitespace() || byte == 0x0b;
	// 낱말(\w+) 끝 자리.
	let read_word_end = |start: usize| {
		let mut end = start;
		while end < bytes.len() && is_word(bytes[end]) {
			end += 1;
		}
		end
	};
	// 빈칸(\s+) 끝 자리. (빈칸이 없으면 start 그대로)
	let read_space_end = |start: usize| {
		let mut end = start;
		while end < bytes.len() && is_space(bytes[end]) {
			end += 1;
		}
		end
	};
	let mut count = 0;
	let mut position = 0;
	while let Some(found) = text[position..].find("uniform") {
		let start = position + found;
		position = start + 1;
		if start > 0 && is_word(bytes[start - 1]) {
			continue;
		}
		let mut cursor = read_space_end(start + "uniform".len());
		if cursor == start + "uniform".len() {
			continue;
		}
		// 정밀도는 있어도 되고 없어도 된다. (정밀도 뒤에 빈칸이 없으면 정밀도를 형식으로 본다)
		let precision_end = read_word_end(cursor);
		if matches!(&text[cursor..precision_end], "lowp" | "mediump" | "highp") {
			let after_precision = read_space_end(precision_end);
			if after_precision > precision_end && read_word_end(after_precision) > after_precision {
				cursor = after_precision;
			}
		}
		let type_end = read_word_end(cursor);
		if type_end == cursor {
			continue;
		}
		let declarator_start = read_space_end(type_end);
		if declarator_start == type_end {
			continue;
		}
		let Some(declarator_length) = text[declarator_start..].find([';', '{']) else {
			continue;
		};
		if declarator_length == 0 || bytes[declarator_start + declarator_length] == b'{' {
			continue;
		}
		let type_name = &text[cursor..type_end];
		position = declarator_start + declarator_length + 1;
		if !(type_name.starts_with("sampler") || type_name.starts_with("isampler") || type_name.starts_with("usampler")) {
			continue;
		}
		for declarator in text[declarator_start..declarator_start + declarator_length].split(',') {
			count += read_array_size(declarator).unwrap_or(1);
		}
	}
	count
}

//==============================================================================
/// 선언자의 배열 크기. (원본 /\[\s*(\d+)\s*\]/, 처음 맞는 것, 없으면 None)
//==============================================================================
fn read_array_size(declarator: &str) -> Option<usize> {
	let mut rest = declarator;
	while let Some(open) = rest.find('[') {
		let inside = &rest[open + 1..];
		let trimmed = inside.trim_start_matches(|character: char| character.is_ascii_whitespace() || character == '\u{b}');
		let digit_length = trimmed.bytes().take_while(|byte| byte.is_ascii_digit()).count();
		if digit_length > 0 && trimmed[digit_length..].trim_start_matches(|character: char| character.is_ascii_whitespace() || character == '\u{b}').starts_with(']') {
			return trimmed[..digit_length].parse().ok();
		}
		rest = inside;
	}
	None
}

//==============================================================================
/// 블록 주석을 빈칸 하나로. (원본 /\/\*[\s\S]*?\*\//g, 닫지 않은 주석은 그대로)
//==============================================================================
fn remove_block_comments(source: &str) -> String {
	let mut result = String::with_capacity(source.len());
	let mut rest = source;
	while let Some(open) = rest.find("/*") {
		let Some(close) = rest[open + 2..].find("*/") else {
			break;
		};
		result.push_str(&rest[..open]);
		result.push(' ');
		rest = &rest[open + 2 + close + 2..];
	}
	result.push_str(rest);
	result
}

//==============================================================================
/// 줄 주석을 빈칸 하나로. (원본 /\/\/[^\n]*/g, 줄바꿈은 남긴다)
//==============================================================================
fn remove_line_comments(source: &str) -> String {
	let mut result = String::with_capacity(source.len());
	let mut rest = source;
	while let Some(open) = rest.find("//") {
		result.push_str(&rest[..open]);
		result.push(' ');
		rest = &rest[open + 2..];
		rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
	}
	result.push_str(rest);
	result
}

//==============================================================================
/// 인스턴스 어트리뷰트 하나. (offset 은 수 단위, location 은 사용자 어트리뷰트만 Some)
///
/// # 예제
/// 사용자 어트리뷰트의 자리 읽기
/// ```rust
/// use vanilla::ToonInstanceLayout;
///
/// let layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceShape", 4)]).unwrap();
/// let attributes = layout.get_attributes();
/// assert_eq!(attributes[0].location, None);
/// assert_eq!((attributes[1].offset, attributes[1].location), (16, Some(13)));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToonInstanceAttribute {
	/// 이름. (셰이더의 in 이름, instanceMatrix 와 instanceTint 는 엔진이 읽는다)
	pub name: String,
	/// 수 개수. (instanceMatrix 16, instanceTint 4, 사용자 어트리뷰트 1 ~ 4)
	pub size: usize,
	/// 인스턴스 하나 안에서의 자리. (수 단위)
	pub offset: usize,
	/// 어트리뷰트 자리. (사용자 어트리뷰트와 instanceLineId 만 Some, 사용자 어트리뷰트는 TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION 부터 차례로)
	pub location: Option<u32>,
}

//==============================================================================
/// 인스턴스 꼴. (머리말 참고, 어트리뷰트 이름과 크기의 차례)
///
/// # 예제
/// 행렬 없이 자리와 크기만 담는 꼴
/// ```rust,no_run
/// use vanilla::{ToonBufferUsage, ToonInstanceBuffer, ToonInstanceLayout, ToonMaterialChunks, ToonRenderer};
///
/// fn create_scatter(gl: &vanilla::GlContext, renderer: &mut ToonRenderer) -> Result<ToonInstanceBuffer, String> {
/// 	let instance_layout = ToonInstanceLayout::new(&[("instanceOffset", 3), ("instanceScale", 1), ("instanceTint", 4)])?;
/// 	let material = renderer.create_material(ToonMaterialChunks {
/// 		name: String::from("scatter"),
/// 		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition = vertex.localPosition * instanceScale + instanceOffset; }"),
/// 		..ToonMaterialChunks::default()
/// 	});
/// 	renderer.prepare_material(gl, Some(&material), Some(&instance_layout), false);
/// 	let data = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 0.0, 0.0, 0.5, 1.0, 0.6, 0.6, 1.0];
/// 	renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static)
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ToonInstanceLayout {
	id: u32,
	attribute_list: Vec<ToonInstanceAttribute>,
	float_count: usize,
	has_matrix: bool,
	has_tint: bool,
	has_line_id: bool,
}

//==============================================================================
/// 셰이더 이름으로 쓸 수 있는지. (글자나 _ 로 시작하고 글자, 숫자, _ 만)
//==============================================================================
fn is_shader_name(name: &str) -> bool {
	let mut characters = name.chars();
	match characters.next() {
		Some(first) if first.is_ascii_alphabetic() || first == '_' => {
			characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
		}
		_ => {
			false
		}
	}
}

impl ToonInstanceLayout {
	//==============================================================================
	/// 생성. ((이름, 크기) 목록, 이름이 겹치거나, 크기가 맞지 않거나, 사용자 어트리뷰트가 너무 많으면 Err)
	///
	/// # 인자
	/// - `attributes`: (이름, 크기) 의 배열.
	///
	/// # 돌려줌
	/// 지은 꼴. 이름이 셰이더 이름이 아니거나 겹치거나, 크기가 맞지 않거나, 사용자 어트리뷰트가 TOON_MAXIMUM_INSTANCE_ATTRIBUTES 개를 넘으면 Err(까닭 글).
	//==============================================================================
	pub fn new(attributes: &[(&str, usize)]) -> Result<ToonInstanceLayout, String> {
		let mut attribute_list = Vec::new();
		let mut float_count = 0;
		let mut has_matrix = false;
		let mut has_tint = false;
		let mut name_set = HashSet::new();
		let mut custom_count = 0usize;
		let has_line_id = attributes.iter().any(|(name, _)| *name == TOON_INSTANCE_LINE_ID_NAME);
		let maximum_custom_count = if has_line_id { TOON_MAXIMUM_INSTANCE_ATTRIBUTES - 1 } else { TOON_MAXIMUM_INSTANCE_ATTRIBUTES };
		for (name, size) in attributes.iter().copied() {
			if !is_shader_name(name) || !name_set.insert(name) {
				return Err(format!("인스턴스 어트리뷰트 이름이 맞지 않는다: {}", name));
			}
			let mut location = None;
			if name == TOON_INSTANCE_MATRIX_NAME {
				if size != 16 {
					return Err(String::from("instanceMatrix 의 크기는 16 이다."));
				}
				has_matrix = true;
			}
			else if name == TOON_INSTANCE_TINT_NAME {
				if size != 4 {
					return Err(String::from("instanceTint 의 크기는 4 이다."));
				}
				has_tint = true;
			}
			else if name == TOON_INSTANCE_LINE_ID_NAME {
				if size != 1 {
					return Err(String::from("instanceLineId 의 크기는 1 이다."));
				}
				location = Some(TOON_INSTANCE_LINE_ID_LOCATION);
			}
			else {
				if !(1..=4).contains(&size) {
					return Err(format!("인스턴스 어트리뷰트 {} 의 크기는 1 ~ 4 이다.", name));
				}
				if custom_count >= maximum_custom_count {
					return Err(format!("사용자 인스턴스 어트리뷰트는 {} 개까지다. (instanceLineId 가 있으면 하나 적다)", maximum_custom_count));
				}
				location = Some(TOON_FIRST_INSTANCE_ATTRIBUTE_LOCATION + custom_count as u32);
				custom_count += 1;
			}
			attribute_list.push(ToonInstanceAttribute { name: String::from(name), size, offset: float_count, location });
			float_count += size;
		}
		Ok(ToonInstanceLayout { id: NEXT_INSTANCE_LAYOUT_ID.fetch_add(1, Ordering::Relaxed), attribute_list, float_count, has_matrix, has_tint, has_line_id })
	}

	//==============================================================================
	/// 번호 반환. (꼴마다 다르다)
	///
	/// # 돌려줌
	/// 꼴 번호.
	//==============================================================================
	pub fn get_id(&self) -> u32 {
		self.id
	}

	//==============================================================================
	/// 어트리뷰트 목록 반환.
	///
	/// # 돌려줌
	/// 어트리뷰트 목록. (offset 은 수 단위, location 은 사용자 어트리뷰트만 Some)
	//==============================================================================
	pub fn get_attributes(&self) -> &[ToonInstanceAttribute] {
		&self.attribute_list
	}

	//==============================================================================
	/// 인스턴스 하나의 수 개수.
	///
	/// # 돌려줌
	/// 인스턴스 하나의 수 개수.
	//==============================================================================
	pub fn get_float_count(&self) -> usize {
		self.float_count
	}

	//==============================================================================
	/// 모형 행렬이 있는지.
	///
	/// # 돌려줌
	/// instanceMatrix 가 있으면 true.
	//==============================================================================
	pub fn has_matrix(&self) -> bool {
		self.has_matrix
	}

	//==============================================================================
	/// 틴트가 있는지.
	///
	/// # 돌려줌
	/// instanceTint 가 있으면 true.
	//==============================================================================
	pub fn has_tint(&self) -> bool {
		self.has_tint
	}

	//==============================================================================
	/// 인스턴스마다의 선 번호가 있는지.
	///
	/// # 돌려줌
	/// instanceLineId 가 있으면 true.
	//==============================================================================
	pub fn has_line_id(&self) -> bool {
		self.has_line_id
	}

	//==============================================================================
	/// 사용자 어트리뷰트의 셰이더 선언. (in float / vec2 / vec3 / vec4 이름;)
	///
	/// # 돌려줌
	/// 사용자 어트리뷰트마다 한 줄인 in 선언. (없으면 빈 글)
	//==============================================================================
	pub fn read_declaration_source(&self) -> String {
		let type_names = ["", "float", "vec2", "vec3", "vec4"];
		let mut source = String::new();
		for attribute in self.attribute_list.iter() {
			if attribute.location.is_none() {
				continue;
			}
			source.push_str(&format!("in {} {};\n", type_names[attribute.size], attribute.name));
		}
		source
	}
}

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
