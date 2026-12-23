//==============================================================================
//! 스킨드 모델 렌더러. (원본 graphics3d/skinnedmodelrenderer.js)
//! - 스키닝 PBR 셰이더 템플릿 + 환경 상태(섀도우 맵 / 태양 / 안개) 소유, 씬당 하나. SkinnedModel 은 데이터/포즈만 갖고,
//!   렌더링은 이 객체가 모델 인스턴스를 받아 한다.
//! - 프래그먼트 셰이더 소스를 주입하면 같은 스키닝/모프 버텍스 경로 위에 다른 셰이딩 템플릿을 세울 수 있다.
//!   (파생 렌더러는 셰이더를 쓴 뒤 고유 유니폼을 설정하고 draw() 를 부른다)
//! - GLSL 은 원본과 같다. (쿡-토런스 GGX, 화면공간 미분 코탄젠트 노멀맵, 3x3 PCF 섀도우, 반구 앰비언트, 거리 안개)
//!   원본 템플릿 문자열의 ${MORPH_GLSL} / ${MORPH_TARGET_MAXIMUM} 은 concat! 과 숫자 96 으로 옮겼다. (시험이 둘이 같은지 본다)
//! - 텍스처 유닛: 0 = base_color, 1 = 섀도우 맵, 2 ~ 8 = 머티리얼 슬롯, 15 = 모프 타깃 텍스처.
//!   섀도우 맵이 없으면 섀도우 유닛에 1x1 비교 깊이 텍스처를 묶는다. (원본과 같다)
//! - 카메라 상대 렌더링: set_render_origin(렌더 원점) 뒤의 그리기는 모델 행렬과 카메라 자리에서 그 원점을 f64 로 뺀 값을 올린다. (ToonRenderer::set_camera_relative_rendering 과 같은 꼴)
//!   보기와 투영은 그 원점을 뺀 점을 받는 것(Camera3D::get_relative_view_projection_matrix), 그림자 행렬도 같은 원점의 것(ShadowMap::get_relative_light_view_projection_matrix)을 준다.
//!   *_with_world_offset 그리기의 world_offset [x, y, z] 은 모델 행렬 앞에 거는 f64 월드 옮김이다. (큰 자리는 행렬 밖에 두어 f32 걸음으로 끊기지 않는다)
//!   원점을 주지 않고(None, 기본) world_offset 도 없으면 예전과 같은 값을 올린다.
//! - 원본과 다른 것:
//!   - 그리기 함수는 gl 과 &mut SkinnedModel 을 받는다. 바뀐 모프 타깃 업로드(원본 update 6단계)와 와이어프레임 인덱스 업로드를
//!     여기서 먼저 한다. 행렬 인자는 원본 getElements() 처럼 &[f64; 16] 이다. (matrix.get_elements())
//!   - set_shadow_map 은 원본처럼 배열을 참조로 들지 않고 16개를 복사해 둔다.
//!   - 생성은 셰이더 컴파일 실패를 오류(Result)로 돌려준다.
//!   - 원본 draw, draw_depth, draw_wireframe 의 마지막 인자 worldOffset 은 *_with_world_offset 함수다. (러스트에 기본 인자가 없음)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlProgram, GlTexture, GlVertexArray};
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::shader::{Shader, ShaderDescription, ShaderPass, ShaderPassSources, ShaderProgramRequest};
use crate::graphics3d::jointblock::{joint_block_glsl_source, JointBlockBuffer, MORPH_WEIGHT_VECTOR_COUNT};
use crate::graphics3d::material::TEXTURE_UNIT_SHADOWMAP;
use crate::graphics3d::skinnedmodel::{Drawable, SkinnedModel, SkinnedVertexLayout};
use crate::core::gluniform::GlUniformF64;
use crate::base::matrix4::Matrix4;
use crate::core::qualitysettings::{QualityItem, ShadowFilter};
use crate::graphics3d::shaderprogramcache::{ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmSource};
use crate::graphics3d::shadowmap::{create_shadow_depth_sampler, read_shadow_filter_radius, read_shadow_filter_settings, shadow_pcss_glsl, DEFAULT_SHADOW_FILTER_SETTINGS, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 모프 타깃 텍스처 유닛. (머티리얼 슬롯 0 / 2~8, 섀도우 맵 1, 추가 슬롯 9~ 와 겹치지 않는 값)
pub const MORPH_TEXTURE_UNIT: u32 = 15;

/// 모프 타깃 GLSL 본문. (버텍스 셰이더 삽입, 실수 텍스처의 위치/노멀 델타를 가중 합산, 배열 크기는 MORPH_TARGET_MAXIMUM)
/// - 텍셀 인덱스 = gl_VertexID, 타깃 블록 = [위치 행들][노멀 행들] 순서.
/// - 샘플러는 highp 로 적는다. (정점 셰이더의 sampler2D 기본 정밀도는 lowp 라 읽은 델타가 lowp 로 잡혀 모바일 GPU 에서 뭉개질 수 있다, 툰 TOON_MORPH_GLSL 과 같다)
macro_rules! morphGlslSource {
	() => {
		"
uniform highp sampler2D morphTexture;
uniform int morphTargetCount;
uniform int morphRowsPerTarget;
uniform int morphTextureWidth;
uniform vec4 morphWeights[24];

vec3 fetchMorphDelta(int blockRow, int vertexIndex) {
	int texelX = vertexIndex % morphTextureWidth;
	int texelY = blockRow + vertexIndex / morphTextureWidth;
	return texelFetch(morphTexture, ivec2(texelX, texelY), 0).xyz;
}

void applyMorphTargets(inout vec3 position, inout vec3 normal) {
	for (int targetIndex = 0; targetIndex < morphTargetCount; ++targetIndex) {
		float weight = morphWeights[targetIndex >> 2][targetIndex & 3];
		if (abs(weight) < 0.0001) {
			continue;
		}
		int blockRow = targetIndex * 2 * morphRowsPerTarget;
		position += weight * fetchMorphDelta(blockRow, gl_VertexID);
		normal += weight * fetchMorphDelta(blockRow + morphRowsPerTarget, gl_VertexID);
	}
}
"
	};
}

/// 모프 타깃 GLSL. (원본 MORPH_GLSL, 파생 렌더러가 대체 버텍스 셰이더에 넣어 쓴다)
pub const MORPH_GLSL: &str = morphGlslSource!();

/// 스키닝 버텍스 셰이더. (모프 타깃 → 조인트 4개 가중 혼합, 어트리뷰트 위치는 엔진 표준 꼭짓점 꼴 ATTRIBUTE_LOCATIONS_3D, UV 는 vertexUv 의 xy)
pub const SKINNED_VERTEXSHADER_SOURCE: &str = concat!("#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 1) in vec3 vertexNormal;
layout(location = 5) in vec4 vertexJoints;
layout(location = 6) in vec4 vertexWeights;
layout(location = 12) in vec4 vertexUv;
uniform mat4 modelMatrix;
uniform mat4 viewProjectionMatrix;
uniform mat4 lightViewProjectionMatrix;
", joint_block_glsl_source!(), "
out vec3 worldPosition;
out vec3 worldNormal;
out vec2 fragmentTextureCoordinate;
out vec4 lightSpacePosition;
", morphGlslSource!(), "
void main() {
	// 노멀 미보유 모델 가드. (비활성 어트리뷰트는 영벡터, 위쪽으로 대체)
	vec3 safeNormal = dot(vertexNormal, vertexNormal) < 0.0001 ? vec3(0.0, 1.0, 0.0) : vertexNormal;
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = safeNormal;
	applyMorphTargets(morphedPosition, morphedNormal);

	mat4 skinMatrix = vertexWeights.x * jointMatrices[int(vertexJoints.x)]
		+ vertexWeights.y * jointMatrices[int(vertexJoints.y)]
		+ vertexWeights.z * jointMatrices[int(vertexJoints.z)]
		+ vertexWeights.w * jointMatrices[int(vertexJoints.w)];
	vec4 skinnedPosition = modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
	worldPosition = skinnedPosition.xyz;
	worldNormal = normalize(mat3(modelMatrix) * mat3(skinMatrix) * normalize(morphedNormal));
	fragmentTextureCoordinate = vertexUv.xy;
	lightSpacePosition = lightViewProjectionMatrix * skinnedPosition;
	gl_Position = viewProjectionMatrix * skinnedPosition;
}
");

/// 스키닝 프래그먼트 셰이더. (metallic-roughness PBR + 태양/반구 라이팅 + 섀도우 맵 + 거리 안개)
/// - 노멀 매핑은 화면 공간 미분 기반 코탄젠트 프레임 사용. (탄젠트 어트리뷰트 불필요)
/// - FBX 스펙큘러/글로스 경로: use_glossiness=1 이면 러프니스 = 1 - 글로스, 스펙큘러 맵은 F0 변조.
pub const SKINNED_FRAGMENTSHADER_SOURCE: &str = concat!("#version 300 es
precision highp float;
in vec3 worldPosition;
in vec3 worldNormal;
in vec2 fragmentTextureCoordinate;
in vec4 lightSpacePosition;
uniform sampler2D baseColorTexture;
uniform sampler2D normalTexture;
uniform sampler2D metallicRoughnessTexture;
uniform sampler2D glossinessTexture;
uniform sampler2D occlusionTexture;
uniform sampler2D emissiveTexture;
uniform sampler2D specularTexture;
uniform sampler2D opacityTexture;
uniform vec3 baseColorFactor;
uniform float metallicFactor;
uniform float roughnessFactor;
uniform vec3 emissiveFactor;
uniform int useGlossiness;
uniform int useAlphaCutout;
uniform bool isNormalMapTwoChannel;
#ifdef SHADOW_FILTER_PCSS
uniform highp sampler2D shadowMapTexture;
uniform vec4 shadowFilterSettings;
#else
uniform highp sampler2DShadow shadowMapTexture;
#endif
uniform float shadowStrength;
uniform float shadowTexelSize;
uniform vec3 sunDirection;
uniform vec3 cameraPosition;
uniform vec3 fogColor;
uniform vec2 fogRange;
out vec4 outputColor;
#ifdef SHADOW_FILTER_PCSS
", shadow_pcss_glsl!(), "#endif

// 섀도우. (품질 항목 shadowFilter 를 따른다, 기본 3x3 PCF, SHADOW_FILTER_HARD 는 비교 한 번, SHADOW_FILTER_PCSS 는 PCSS)
// - 깊이 치우침 0.0018 은 3x3 PCF 의 것이고, hard 는 거르기 반지름의 비(1 / 1.5)를 곱한 0.0012 다. (툰 렌더러의 거르기 반지름과 같은 셈)
float sampleShadowFactor() {
	vec3 projected = lightSpacePosition.xyz / lightSpacePosition.w;
	projected = projected * 0.5 + 0.5;
	if (projected.x < 0.0 || projected.x > 1.0 || projected.y < 0.0 || projected.y > 1.0 || projected.z > 1.0) {
		return 1.0;
	}
#if defined(SHADOW_FILTER_PCSS)
	return readPercentageCloserSoftShadow(shadowMapTexture, vec3(projected.xy, projected.z - 0.0018), shadowTexelSize, shadowFilterSettings, gl_FragCoord.xy);
#elif defined(SHADOW_FILTER_HARD)
	return texture(shadowMapTexture, vec3(projected.xy, projected.z - 0.0012));
#else
	float shadowSum = 0.0;
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			vec2 tapOffset = vec2(float(offsetX), float(offsetY)) * shadowTexelSize;
			shadowSum += texture(shadowMapTexture, vec3(projected.xy + tapOffset, projected.z - 0.0018));
		}
	}
	return shadowSum / 9.0;
#endif
}

vec3 applyNormalMap(vec3 geometryNormal) {
	vec3 tangentNormal = texture(normalTexture, fragmentTextureCoordinate).xyz * 2.0 - 1.0;
	// 두 채널(BC5) 노멀 맵이면 xy 에서 z 를 되살린다.
	if (isNormalMapTwoChannel) {
		tangentNormal.z = sqrt(max(0.0, 1.0 - dot(tangentNormal.xy, tangentNormal.xy)));
	}
	vec3 positionDx = dFdx(worldPosition);
	vec3 positionDy = dFdy(worldPosition);
	vec2 textureDx = dFdx(fragmentTextureCoordinate);
	vec2 textureDy = dFdy(fragmentTextureCoordinate);
	vec3 perpendicularX = cross(positionDy, geometryNormal);
	vec3 perpendicularY = cross(geometryNormal, positionDx);
	vec3 tangent = perpendicularX * textureDx.x + perpendicularY * textureDy.x;
	vec3 bitangent = perpendicularX * textureDx.y + perpendicularY * textureDy.y;
	float maxLengthSquared = max(dot(tangent, tangent), dot(bitangent, bitangent));
	if (maxLengthSquared < 1e-16) {
		return geometryNormal;
	}
	float inverseLength = inversesqrt(maxLengthSquared);
	mat3 tangentFrame = mat3(tangent * inverseLength, bitangent * inverseLength, geometryNormal);
	return normalize(tangentFrame * tangentNormal);
}

void main() {
	// 알파 컷아웃. (오파시티 맵 보유 재질, 머리카락/속눈썹의 투명 영역 제거)
	if (useAlphaCutout == 1) {
		float opacity = texture(opacityTexture, fragmentTextureCoordinate).r;
		if (opacity < 0.5) {
			discard;
		}
	}

	vec3 albedo = texture(baseColorTexture, fragmentTextureCoordinate).rgb * baseColorFactor;
	float metallic = metallicFactor;
	float roughness = roughnessFactor;
	if (useGlossiness == 1) {
		float glossiness = texture(glossinessTexture, fragmentTextureCoordinate).r;
		roughness = clamp(roughnessFactor * (1.0 - glossiness), 0.045, 1.0);
	}
	else {
		vec4 metallicRoughnessSample = texture(metallicRoughnessTexture, fragmentTextureCoordinate);
		roughness = clamp(roughnessFactor * metallicRoughnessSample.g, 0.045, 1.0);
		metallic = metallicFactor * metallicRoughnessSample.b;
	}
	float occlusion = texture(occlusionTexture, fragmentTextureCoordinate).r;
	vec3 emissive = texture(emissiveTexture, fragmentTextureCoordinate).rgb * emissiveFactor;
	vec3 specularTint = texture(specularTexture, fragmentTextureCoordinate).rgb;

	vec3 geometryNormal = normalize(worldNormal);
	vec3 viewDirection = normalize(cameraPosition - worldPosition);
	if (dot(geometryNormal, viewDirection) < 0.0) {
		geometryNormal = -geometryNormal;
	}
	vec3 surfaceNormal = applyNormalMap(geometryNormal);

	float shadowFactor = 1.0;
	if (shadowStrength > 0.001) {
		shadowFactor = mix(1.0, sampleShadowFactor(), shadowStrength);
	}

	// 쿡-토런스 GGX 직접광. (태양)
	vec3 lightDirection = normalize(sunDirection);
	vec3 halfVector = normalize(viewDirection + lightDirection);
	float normalDotLight = max(dot(surfaceNormal, lightDirection), 0.0);
	float normalDotView = max(dot(surfaceNormal, viewDirection), 0.0001);
	float normalDotHalf = max(dot(surfaceNormal, halfVector), 0.0);
	float viewDotHalf = max(dot(viewDirection, halfVector), 0.0);
	float alpha = roughness * roughness;
	float alphaSquared = alpha * alpha;
	float distributionDenominator = normalDotHalf * normalDotHalf * (alphaSquared - 1.0) + 1.0;
	float distribution = alphaSquared / (3.14159265 * distributionDenominator * distributionDenominator);
	float geometryK = alpha * 0.5;
	float geometryTerm = (normalDotLight / (normalDotLight * (1.0 - geometryK) + geometryK)) * (normalDotView / (normalDotView * (1.0 - geometryK) + geometryK));
	vec3 fresnelBase = mix(vec3(0.04) * specularTint, albedo, metallic);
	vec3 fresnel = fresnelBase + (vec3(1.0) - fresnelBase) * pow(1.0 - viewDotHalf, 5.0);
	vec3 specular = fresnel * (distribution * geometryTerm / max(4.0 * normalDotView * normalDotLight, 0.0001));
	vec3 diffuse = albedo * (1.0 - metallic) * (vec3(1.0) - fresnel) / 3.14159265;
	vec3 sunColor = vec3(1.15, 1.05, 0.9) * 3.14159265;
	vec3 directLight = (diffuse + specular) * sunColor * normalDotLight * shadowFactor;

	// 반구 앰비언트 + 이미시브.
	vec3 skyAmbient = mix(vec3(0.3, 0.33, 0.36), vec3(0.52, 0.58, 0.66), surfaceNormal.y * 0.5 + 0.5);
	vec3 ambientLight = albedo * skyAmbient * (0.6 + 0.4 * shadowFactor) * occlusion;
	vec3 color = directLight + ambientLight + emissive;
	float viewDistance = distance(cameraPosition, worldPosition);
	float fogBlend = smoothstep(fogRange.x, fogRange.y, viewDistance);
	color = mix(color, fogColor, fogBlend);
	outputColor = vec4(color, 1.0);
}");

/// 깊이 전용 스키닝 버텍스 셰이더. (섀도우 맵 캐스팅, 모프 타깃 포함, 엔진 표준 꼭짓점 꼴)
const SKINNED_DEPTH_VERTEXSHADER_SOURCE: &str = concat!("#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 5) in vec4 vertexJoints;
layout(location = 6) in vec4 vertexWeights;
uniform mat4 modelMatrix;
uniform mat4 lightViewProjectionMatrix;
", joint_block_glsl_source!(), "
", morphGlslSource!(), "
void main() {
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = vec3(0.0, 1.0, 0.0);
	applyMorphTargets(morphedPosition, morphedNormal);
	mat4 skinMatrix = vertexWeights.x * jointMatrices[int(vertexJoints.x)]
		+ vertexWeights.y * jointMatrices[int(vertexJoints.y)]
		+ vertexWeights.z * jointMatrices[int(vertexJoints.z)]
		+ vertexWeights.w * jointMatrices[int(vertexJoints.w)];
	gl_Position = lightViewProjectionMatrix * modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
}
");

/// 깊이 전용 프래그먼트 셰이더.
const SKINNED_DEPTH_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
void main() {
}";

/// 와이어프레임 버텍스 셰이더. (모프 + 스키닝을 그대로 따르는 선 출력, 엔진 표준 꼭짓점 꼴)
const SKINNED_WIREFRAME_VERTEXSHADER_SOURCE: &str = concat!("#version 300 es
layout(location = 0) in vec3 vertexPosition;
layout(location = 5) in vec4 vertexJoints;
layout(location = 6) in vec4 vertexWeights;
uniform mat4 modelMatrix;
uniform mat4 viewProjectionMatrix;
", joint_block_glsl_source!(), "
", morphGlslSource!(), "
void main() {
	vec3 morphedPosition = vertexPosition;
	vec3 morphedNormal = vec3(0.0, 1.0, 0.0);
	applyMorphTargets(morphedPosition, morphedNormal);
	mat4 skinMatrix = vertexWeights.x * jointMatrices[int(vertexJoints.x)]
		+ vertexWeights.y * jointMatrices[int(vertexJoints.y)]
		+ vertexWeights.z * jointMatrices[int(vertexJoints.z)]
		+ vertexWeights.w * jointMatrices[int(vertexJoints.w)];
	gl_Position = viewProjectionMatrix * modelMatrix * skinMatrix * vec4(morphedPosition, 1.0);
}
");

/// 와이어프레임 프래그먼트 셰이더. (단색)
const SKINNED_WIREFRAME_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
precision highp float;
uniform vec4 wireframeColor;
out vec4 outputColor;
void main() {
	outputColor = wireframeColor;
}";

//==============================================================================
/// PBR 셰이더의 패스 하나 소스 짓기. (원본 composeLitShaderSources, LIT_SHADER 의 소스 짓기, 키워드 없음, 해 그림자 거르기 변형은 렌더러가 정의를 끼운다)
//==============================================================================
fn compose_lit_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	match request.pass? {
		ShaderPass::Forward => {
			Some(ShaderPassSources { vertex_shader: String::from(SKINNED_VERTEXSHADER_SOURCE.trim()), fragment_shader: String::from(SKINNED_FRAGMENTSHADER_SOURCE.trim()), attribute_locations: Vec::new() })
		}
		ShaderPass::ShadowCaster => {
			Some(ShaderPassSources { vertex_shader: String::from(SKINNED_DEPTH_VERTEXSHADER_SOURCE.trim()), fragment_shader: String::from(SKINNED_DEPTH_FRAGMENTSHADER_SOURCE.trim()), attribute_locations: Vec::new() })
		}
		_ => {
			None
		}
	}
}

thread_local! {
	/// PBR 셰이더. (원본 LIT_SHADER, ShaderLibrary 의 "vanilla/lit", 스키닝과 모프를 받는 메탈릭 러프니스 몸과 그림자 깊이, 키워드 없음)
	/// - SkinnedModelRenderer 가 이 셰이더의 소스로 그린다. 셈을 공통 조명 조각과 Lit 재질로 옮기는 것은 뒤 단계다.
	static LIT_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/lit",
		pass_list: &[ShaderPass::Forward, ShaderPass::ShadowCaster],
		compose_sources: Some(compose_lit_shader_sources),
		..ShaderDescription::default()
	}));
}

//==============================================================================
/// PBR 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때 부른다)
//==============================================================================
pub(crate) fn read_lit_shader() -> Rc<Shader> {
	LIT_SHADER.with(Rc::clone)
}

//==============================================================================
/// 스킨드 모델 렌더러.
///
/// # 예제
/// 렌더러를 짓고 태양과 안개를 맞춘 뒤 모델 하나 그리기
/// ```rust,no_run
/// use vanilla::{Graphic, Matrix4, SkinnedModel, SkinnedModelRenderer, Vector3};
///
/// fn create_renderer(graphic: &Graphic) -> Result<SkinnedModelRenderer, String> {
/// 	let mut skinned_model_renderer = SkinnedModelRenderer::new(graphic.get_gl(), None, None)?;
/// 	let sun_direction = Vector3::create(0.5, 0.8, 0.35).normalize();
/// 	skinned_model_renderer.set_sun_direction(sun_direction.x, sun_direction.y, sun_direction.z);
/// 	skinned_model_renderer.set_fog_color(0.62, 0.72, 0.86);
/// 	skinned_model_renderer.set_fog_range(25.0, 80.0);
/// 	Ok(skinned_model_renderer)
/// }
///
/// fn draw_model(graphic: &mut Graphic, skinned_model_renderer: &SkinnedModelRenderer, skinned_model: &mut SkinnedModel) {
/// 	graphic.flush_batch();
/// 	let aspect_ratio = graphic.get_drawing_buffer_width() as f64 / graphic.get_drawing_buffer_height().max(1) as f64;
/// 	let camera_position = Vector3::create(0.0, 1.6, 4.0);
/// 	let mut view_projection_matrix = Matrix4::create_perspective(std::f64::consts::PI / 3.0, aspect_ratio, 0.1, 100.0);
/// 	view_projection_matrix.multiply(&Matrix4::create_look_at(camera_position, Vector3::create(0.0, 1.0, 0.0), Vector3::up()));
/// 	let model_matrix = Matrix4::create_identity();
/// 	let gl = graphic.get_gl();
/// 	unsafe {
/// 		gl.enable(glow::DEPTH_TEST);
/// 		gl.clear(glow::DEPTH_BUFFER_BIT);
/// 	}
/// 	skinned_model_renderer.draw(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
/// 	graphic.restore_render_state();
/// }
/// ```
/// <!-- image: model-viewer.webp -->
//==============================================================================
pub struct SkinnedModelRenderer {
	/// 그리는 셰이더. (원본 #shader, 대체 소스로 지었으면 None)
	shader: Option<Rc<Shader>>,
	shader_program: Rc<ShaderProgram>,
	depth_shader_program: ShaderProgram,
	wireframe_shader_program: ShaderProgram,
	/// 뼈 행렬 유니폼 블록의 버퍼. (JointBlock)
	joint_block_buffer: JointBlockBuffer,
	shadow_map_texture: Option<GlTexture>,
	/// 그림자를 받지 않을 때 섀도우 유닛에 묶는 1x1 비교 깊이 텍스처.
	empty_shadow_texture: GlTexture,
	light_view_projection_elements: Option<[f32; 16]>,
	shadow_strength: f64,
	shadow_texel_size: f64,
	sun_direction: [f64; 3],
	fog_color: [f64; 3],
	fog_range: [f64; 2],
	/// 렌더 원점. ([x, y, z] f64, set_render_origin, 카메라 상대가 아니면 [0, 0, 0])
	render_origin: [f64; 3],
	/// 렌더 원점을 뺀 값으로 그리는지.
	is_relative_pass: bool,
	/// 본 패스 프래그먼트 원본. (그림자 거르기 변형을 지을 때 앞에 정의를 넣는다)
	fragment_shader_source: String,
	/// 본 패스 버텍스 원본.
	vertex_shader_source: String,
	/// 그림자 거르기 변형 프로그램. (SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS 정의, 처음 쓸 때 짓는다, 그리기가 &self 라 RefCell)
	filter_shader_program_list: RefCell<Vec<(&'static str, Rc<ShaderProgram>)>>,
	/// 해 그림자 거르기. (ShadowFilter, 그리기 입구의 품질 따름이 &self 로 바꿔 Cell)
	shadow_filter: Cell<ShadowFilter>,
	/// 거르기가 품질 항목 ShadowFilter 를 따르는지. (set_shadow_filter 를 부르면 끈다)
	is_shadow_filter_quality_following: Cell<bool>,
	/// 해 그림자를 받는지. (품질 항목 ShadowEnabled, 꺼지면 set_shadow_map 으로 받은 그림자를 읽지 않는다)
	is_shadow_enabled: Cell<bool>,
	/// 해 그림자 받기가 품질 항목 ShadowEnabled 를 따르는지. (set_shadow_enabled 를 부르면 끈다)
	is_shadow_enabled_quality_following: Cell<bool>,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	/// PCSS 빛 각반지름. (라디안, set_shadow_map_with_light_angular_radius)
	light_angular_radius: f64,
	/// PCSS 변형이 그림자 유닛을 날 깊이로 읽을 때 묶는 샘플러 객체. (처음 쓸 때 짓는다)
	shadow_depth_sampler: Cell<Option<glow::Sampler>>,
	/// 프로그램마다 읽는 꼭짓점 꼴. (SkinnedModel::read_vertex_layout, 표준 꼴이면 None, 처음 그릴 때 읽는다, 그리기가 &self 라 RefCell)
	vertex_layout_list: RefCell<Vec<(GlProgram, Option<Rc<SkinnedVertexLayout>>)>>,
}

impl SkinnedModelRenderer {
	//==============================================================================
	/// 생성. (대체 프래그먼트 / 버텍스 셰이더 소스, None 이면 기본 PBR / 기본 스키닝)
	/// - 대체 버텍스 셰이더는 같은 출력 규약을 지켜야 한다. 어트리뷰트는 이름으로 찾아 붙인다: 엔진 표준 꼭짓점 꼴 ATTRIBUTE_LOCATIONS_3D 의
	///   vertexPosition 0, vertexNormal 1, vertexJoints 5(vec4), vertexWeights 6, vertexUv 12(xy UV, zw 2 번 UV)면 드로어블의 버텍스 어레이로 그대로 그리고,
	///   옛 꼴(vertexTextureCoordinate 2, vertexJoints 3 의 uvec4, vertexWeights 4)이나 다른 자리면 그 자리와 형식에 맞춘 버텍스 어레이를 따로 지어 그린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `fragment_shader_source`: 대체 프래그먼트 셰이더 소스. (GLSL ES 3.0, None 이면 기본 PBR)
	/// - `vertex_shader_source`: 대체 버텍스 셰이더 소스. (None 이면 기본 스키닝)
	///
	/// # 돌려줌
	/// 새 렌더러. (그림자 강도 0, 태양 방향 (0, 1, 0), 안개 색 (0.8, 0.85, 0.92), 안개 거리 55 ~ 250) 셰이더 컴파일이나 링크, 빈 그림자 텍스처 만들기에 실패하면 Err.
	///
	/// # 예제
	/// 기본 스키닝 버텍스 경로 위에 단색 셰이딩 끼우기
	/// ```rust,no_run
	/// use vanilla::SkinnedModelRenderer;
	///
	/// const FLAT_FRAGMENTSHADER_SOURCE: &str = "#version 300 es
	/// precision highp float;
	/// out vec4 outputColor;
	/// void main() {
	/// 	outputColor = vec4(1.0, 0.5, 0.2, 1.0);
	/// }";
	///
	/// fn create_flat_renderer(gl: &vanilla::GlContext) -> Result<SkinnedModelRenderer, String> {
	/// 	SkinnedModelRenderer::new(gl, Some(FLAT_FRAGMENTSHADER_SOURCE), None)
	/// }
	/// ```
	//==============================================================================
	pub fn new(gl: &GlContext, fragment_shader_source: Option<&str>, vertex_shader_source: Option<&str>) -> Result<SkinnedModelRenderer, String> {
		SkinnedModelRenderer::create(gl, fragment_shader_source, vertex_shader_source, None)
	}

	//==============================================================================
	/// 셰이더로 렌더러 짓기. (원본 constructor 의 넷째 인자 shader, 그 셰이더의 forward 와 shadow_caster 패스로 그린다, HumanSkinRenderer 는 "vanilla/skin")
	///
	/// # 인자
	/// - `gl`: 셰이더를 지을 GL 컨텍스트.
	/// - `shader`: 그릴 셰이더. (forward 와 shadow_caster 패스를 내고, 같은 어트리뷰트, 출력 규약을 지켜야 한다)
	///
	/// # 돌려줌
	/// 새 렌더러. 셰이더가 두 패스를 내지 않거나 컴파일에 실패하면 Err(오류 글).
	///
	/// # 예제
	/// 엔진 PBR 셰이더로 짓기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ShaderLibrary, SkinnedModelRenderer};
	///
	/// fn create_renderer(gl: &GlContext) -> SkinnedModelRenderer {
	/// 	let renderer = SkinnedModelRenderer::new_with_shader(gl, ShaderLibrary::find("vanilla/lit").unwrap()).unwrap();
	/// 	assert_eq!(renderer.get_shader().map(|shader| shader.get_name()), Some("vanilla/lit"));
	/// 	renderer
	/// }
	/// ```
	//==============================================================================
	pub fn new_with_shader(gl: &GlContext, shader: Rc<Shader>) -> Result<SkinnedModelRenderer, String> {
		SkinnedModelRenderer::create(gl, None, None, Some(shader))
	}

	//==============================================================================
	/// 렌더러 짓기의 몸. (대체 소스가 셰이더의 소스보다 먼저다, 셰이더가 없고 대체 소스도 없으면 "vanilla/lit")
	//==============================================================================
	fn create(gl: &GlContext, fragment_shader_source: Option<&str>, vertex_shader_source: Option<&str>, shader: Option<Rc<Shader>>) -> Result<SkinnedModelRenderer, String> {
		let is_source_replaced = fragment_shader_source.is_some() || vertex_shader_source.is_some();
		let draw_shader = shader.clone().unwrap_or_else(read_lit_shader);
		let forward_sources = draw_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::Forward), ..ShaderProgramRequest::default() }).ok_or_else(|| format!("SkinnedModelRenderer: 셰이더 {} 는 forward 패스를 내지 않는다", draw_shader.get_name()))?;
		let shadow_caster_sources = draw_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), ..ShaderProgramRequest::default() }).ok_or_else(|| format!("SkinnedModelRenderer: 셰이더 {} 는 shadowCaster 패스를 내지 않는다", draw_shader.get_name()))?;
		let resolved_fragment_shader_source = fragment_shader_source.unwrap_or(&forward_sources.fragment_shader);
		let resolved_vertex_shader_source = vertex_shader_source.unwrap_or(&forward_sources.vertex_shader);
		let fragment_shader_source = resolved_fragment_shader_source.trim().to_string();
		let vertex_shader_source = resolved_vertex_shader_source.trim().to_string();
		let shader_program = ShaderProgram::new(gl, &vertex_shader_source, &fragment_shader_source)?;
		let depth_shader_program = ShaderProgram::new(gl, &shadow_caster_sources.vertex_shader, &shadow_caster_sources.fragment_shader)?;
		let wireframe_shader_program = ShaderProgram::new(gl, SKINNED_WIREFRAME_VERTEXSHADER_SOURCE.trim(), SKINNED_WIREFRAME_FRAGMENTSHADER_SOURCE.trim())?;
		let joint_block_buffer = JointBlockBuffer::new(gl)?;
		let empty_shadow_texture = SkinnedModelRenderer::create_empty_shadow_texture(gl)?;
		Ok(SkinnedModelRenderer {
			shader: if shader.is_some() || !is_source_replaced { Some(draw_shader) } else { None },
			shader_program: Rc::new(shader_program),
			depth_shader_program,
			wireframe_shader_program,
			joint_block_buffer,
			shadow_map_texture: None,
			empty_shadow_texture,
			light_view_projection_elements: None,
			shadow_strength: 0.0,
			shadow_texel_size: 1.0 / 2048.0,
			sun_direction: [0.0, 1.0, 0.0],
			fog_color: [0.8, 0.85, 0.92],
			fog_range: [55.0, 250.0],
			render_origin: [0.0; 3],
			is_relative_pass: false,
			fragment_shader_source,
			vertex_shader_source,
			filter_shader_program_list: RefCell::new(Vec::new()),
			shadow_filter: Cell::new(ShadowFilter::Pcf3x3),
			is_shadow_filter_quality_following: Cell::new(true),
			is_shadow_enabled: Cell::new(true),
			is_shadow_enabled_quality_following: Cell::new(true),
			applied_quality_change_serial: Cell::new(None),
			light_angular_radius: DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS,
			shadow_depth_sampler: Cell::new(None),
			vertex_layout_list: RefCell::new(Vec::new()),
		})
	}

	//==============================================================================
	/// 뼈 행렬 올리기. (JointBlock 유니폼 블록, 프로그램은 ShaderProgram 이 링크 뒤에 같은 바인딩 자리로 묶는다, 원본 uploadJointMatrices)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `joint_matrix_array`: 뼈 행렬의 수. (16 의 배수)
	//==============================================================================
	pub fn upload_joint_matrices(&self, gl: &GlContext, joint_matrix_array: &[f32]) {
		self.joint_block_buffer.upload(gl, joint_matrix_array);
	}

	//==============================================================================
	/// 빈 그림자 텍스처 짓기. (1x1 깊이 1, 비교 샘플링)
	/// - sampler2DShadow 유닛에 비교 모드가 없는 텍스처가 묶이면 WebGL 이 그리기를 거부하고, 깊이 텍스처가 없으면 맥 드라이버가 알린다.
	//==============================================================================
	fn create_empty_shadow_texture(gl: &GlContext) -> Result<GlTexture, String> {
		unsafe {
			let texture = crate::core::glstatecache::create_texture(gl)?;
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UNIT_SHADOWMAP);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
			// 웹의 glow 는 UNSIGNED_INT 바이트를 u32 배열로 보므로 4 바이트 맞춘 u32 에서 바이트를 읽는다.
			let depth_values = [u32::MAX];
			let depth_bytes = std::slice::from_raw_parts(depth_values.as_ptr() as *const u8, std::mem::size_of_val(&depth_values));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, 1, 1, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(Some(depth_bytes)));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
			Ok(texture)
		}
	}

	//==============================================================================
	/// 출력. (모델 인스턴스의 드로어블 순회, 머티리얼 적용 + 조인트 행렬 업로드)
	/// - 깊이 테스트 / 컬링 / 블렌드 / 프레임버퍼는 호출자가 잡는다. (원본과 같다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, matrix.get_elements())
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `camera_x`: 카메라 월드 X. (정반사와 안개 거리에 쓴다)
	/// - `camera_y`: 카메라 월드 Y.
	/// - `camera_z`: 카메라 월드 Z.
	//==============================================================================
	pub fn draw(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64) {
		self.draw_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 출력. (draw 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 draw 의 마지막 인자 worldOffset, 머리말의 카메라 상대 렌더링)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `camera_x`: 카메라 월드 X. (f64, 렌더 원점을 빼서 올린다)
	/// - `camera_y`: 카메라 월드 Y.
	/// - `camera_z`: 카메라 월드 Z.
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음)
	//==============================================================================
	pub fn draw_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.read_shifted_model_elements(model_matrix_elements, world_offset);
		let render_origin = self.render_origin;
		let (camera_x, camera_y, camera_z) = (camera_x - render_origin[0], camera_y - render_origin[1], camera_z - render_origin[2]);
		skinned_model.upload_pending_morph_targets(gl);
		self.follow_quality_settings();
		let active_shader_program = self.get_active_shader_program(gl);
		let shader_program = &*active_shader_program;
		shader_program.use_program(gl);
		let view_projection_location = shader_program.get_uniform_location(gl, "viewProjectionMatrix");
		let model_matrix_location = shader_program.get_uniform_location(gl, "modelMatrix");
		let sun_direction_location = shader_program.get_uniform_location(gl, "sunDirection");
		let camera_position_location = shader_program.get_uniform_location(gl, "cameraPosition");
		let fog_color_location = shader_program.get_uniform_location(gl, "fogColor");
		let fog_range_location = shader_program.get_uniform_location(gl, "fogRange");
		let shadow_strength_location = shader_program.get_uniform_location(gl, "shadowStrength");
		let shadow_map_texture_location = shader_program.get_uniform_location(gl, "shadowMapTexture");
		unsafe {
			gl.uniform_matrix_4_f32_slice(view_projection_location.as_ref(), false, view_projection_elements);
			gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
			gl.uniform_3_f64(sun_direction_location.as_ref(), self.sun_direction[0], self.sun_direction[1], self.sun_direction[2]);
			gl.uniform_3_f64(camera_position_location.as_ref(), camera_x, camera_y, camera_z);
			gl.uniform_3_f64(fog_color_location.as_ref(), self.fog_color[0], self.fog_color[1], self.fog_color[2]);
			gl.uniform_2_f64(fog_range_location.as_ref(), self.fog_range[0], self.fog_range[1]);
		}

		// 섀도우 맵 수신. (섀도우 샘플러 타입 불일치로 드로우가 무효화되지 않도록 강도와 무관하게 항상 바인드, 받기가 꺼지면 받지 않는 쪽)
		match (self.shadow_map_texture.filter(|_| self.is_shadow_enabled.get()), &self.light_view_projection_elements) {
			(Some(shadow_map_texture), Some(light_view_projection_elements)) => {
				let light_view_projection_location = shader_program.get_uniform_location(gl, "lightViewProjectionMatrix");
				let shadow_texel_size_location = shader_program.get_uniform_location(gl, "shadowTexelSize");
				unsafe {
					gl.uniform_matrix_4_f32_slice(light_view_projection_location.as_ref(), false, light_view_projection_elements);
					gl.uniform_1_i32(shadow_map_texture_location.as_ref(), TEXTURE_UNIT_SHADOWMAP as i32);
					gl.uniform_1_f64(shadow_texel_size_location.as_ref(), self.shadow_texel_size);
					gl.uniform_1_f64(shadow_strength_location.as_ref(), self.shadow_strength);
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UNIT_SHADOWMAP);
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(shadow_map_texture));
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				}
			}
			_ => {
				unsafe {
					gl.uniform_1_i32(shadow_map_texture_location.as_ref(), TEXTURE_UNIT_SHADOWMAP as i32);
					gl.uniform_1_f64(shadow_strength_location.as_ref(), 0.0);
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UNIT_SHADOWMAP);
					crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(self.empty_shadow_texture));
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
				}
			}
		}
		let is_shadow_depth_read = self.apply_shadow_filter_uniforms(gl, shader_program);
		let vertex_layout = self.read_vertex_layout(gl, shader_program);

		let skin_list = skinned_model.get_skin_list();
		for drawable in skinned_model.get_drawable_list().iter() {
			let skin = match skin_list.get(drawable.skin_index) {
				Some(skin) => {
					skin
				}
				None => {
					continue;
				}
			};
			self.upload_joint_matrices(gl, &skin.joint_matrix_array);
			self.apply_morph_uniforms(gl, shader_program, drawable);
			drawable.material.apply_with_program(gl, shader_program);
			draw_drawable_triangles(gl, drawable, skinned_model.read_drawable_vertex_array(gl, drawable, vertex_layout.as_deref()).unwrap_or(drawable.vertex_array));
		}
		unsafe {
			crate::core::glstatecache::bind_vertex_array(gl, None);
		}
		if is_shadow_depth_read {
			self.bind_shadow_depth_sampler(gl, false);
		}
	}

	//==============================================================================
	/// 그림자 거르기 유니폼 적용. (PCSS 변형이면 거르기 값을 넣고 그림자 유닛에 비교를 끈 샘플러 객체를 묶는다, 그린 뒤 bind_shadow_depth_sampler(false) 로 푼다, 원본 applyShadowFilterUniforms)
	/// - 파생 렌더러가 본 패스에서 같이 쓴다. (HumanSkinRenderer::draw_pass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 지금 쓰는 본 패스 프로그램. (get_active_shader_program, use 한 것)
	///
	/// # 돌려줌
	/// PCSS 변형이라 샘플러 객체를 묶었으면 true.
	//==============================================================================
	pub(crate) fn apply_shadow_filter_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) -> bool {
		let is_pcss_program = self.filter_shader_program_list.borrow().iter().any(|(define_name, program)| *define_name == "SHADOW_FILTER_PCSS" && std::ptr::eq(&**program, shader_program));
		if !is_pcss_program {
			return false;
		}
		let resolution = 1.0 / self.shadow_texel_size.max(1e-6);
		let settings = match &self.light_view_projection_elements {
			Some(light_view_projection_elements) => {
				read_shadow_filter_settings(&Matrix4 { elements: *light_view_projection_elements }, resolution.round() as i32, self.shadow_filter.get(), self.light_angular_radius)
			}
			None => {
				DEFAULT_SHADOW_FILTER_SETTINGS
			}
		};
		let shadow_filter_settings_location = shader_program.get_uniform_location(gl, "shadowFilterSettings");
		unsafe {
			gl.uniform_4_f64(shadow_filter_settings_location.as_ref(), settings[0], settings[1], settings[2], settings[3]);
		}
		self.bind_shadow_depth_sampler(gl, true);
		true
	}

	//==============================================================================
	/// 그림자 유닛의 샘플러 객체 걸기. (PCSS 변형이면 비교를 끈 샘플러 객체, 아니면 풀어 텍스처의 비교 설정으로 읽게, 원본 bindShadowDepthSampler)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `is_shadow_depth_read`: 날 깊이로 읽을지.
	//==============================================================================
	pub(crate) fn bind_shadow_depth_sampler(&self, gl: &GlContext, is_shadow_depth_read: bool) {
		unsafe {
			if !is_shadow_depth_read {
				gl.bind_sampler(TEXTURE_UNIT_SHADOWMAP, None);
				return;
			}
			if self.shadow_depth_sampler.get().is_none() {
				match create_shadow_depth_sampler(gl) {
					Ok(sampler) => {
						self.shadow_depth_sampler.set(Some(sampler));
					}
					Err(error) => {
						eprintln!("[SkinnedModelRenderer] 날 깊이 샘플러 객체를 짓지 못했다: {}", error);
						return;
					}
				}
			}
			gl.bind_sampler(TEXTURE_UNIT_SHADOWMAP, self.shadow_depth_sampler.get());
		}
	}

	//==============================================================================
	/// 해 그림자 거르기 설정. (ShadowFilter, 처음 Pcf3x3, ToonRenderer::set_shadow_filter 와 같은 값, 원본 setShadowFilter)
	/// - Hard 는 비교 한 번, Pcf3x3 은 기본 거르기, Pcss16 과 Pcss32 는 PCSS 다. 치우침 반지름도 같이 따른다. (read_shadow_filter_radius)
	/// - 본 패스 원본에 SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS 이름이 있으면 그 정의를 넣은 변형을 처음 쓸 때 짓는다. (기본 PBR, HumanSkinRenderer)
	///   이름이 없는 대체 원본은 어느 거르기든 그 원본 그대로 그린다. (원본이 거르기를 정한다)
	/// - 부르면 품질 항목 ShadowFilter 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `shadow_filter`: ShadowFilter.
	///
	/// # 예제
	/// 스키닝 모델의 해 그림자를 비교 한 번으로
	/// ```rust,no_run
	/// use vanilla::{ShadowFilter, SkinnedModelRenderer};
	///
	/// fn use_hard_shadows(renderer: &mut SkinnedModelRenderer) {
	/// 	renderer.set_shadow_filter(ShadowFilter::Hard);
	/// 	println!("{:?}", renderer.get_shadow_filter());
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_filter(&mut self, shadow_filter: ShadowFilter) {
		self.is_shadow_filter_quality_following.set(false);
		self.shadow_filter.set(shadow_filter);
	}

	//==============================================================================
	/// 해 그림자 거르기 반환. (원본 getShadowFilter)
	///
	/// # 돌려줌
	/// ShadowFilter.
	//==============================================================================
	pub fn get_shadow_filter(&self) -> ShadowFilter {
		self.shadow_filter.get()
	}

	//==============================================================================
	/// 해 그림자 받기 설정. (끄면 set_shadow_map 으로 받은 그림자를 그대로 두고 읽지 않는다, ToonRenderer::set_shadow_enabled 와 같은 값, 원본 setShadowEnabled)
	/// - 드리우개 패스(draw_depth)는 게임이 돌리니, 끈 동안 건너뛰려면 게임이 is_shadow_enabled 를 보고 건너뛴다.
	/// - 부르면 품질 항목 ShadowEnabled 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 받을지.
	///
	/// # 예제
	/// 받기가 꺼졌으면 드리우개 패스 건너뛰기
	/// ```rust,no_run
	/// use vanilla::SkinnedModelRenderer;
	///
	/// fn is_depth_pass_needed(renderer: &SkinnedModelRenderer) -> bool {
	/// 	renderer.is_shadow_enabled()
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_enabled(&mut self, is_enabled: bool) {
		self.is_shadow_enabled_quality_following.set(false);
		self.is_shadow_enabled.set(is_enabled);
	}

	//==============================================================================
	/// 해 그림자를 받는지 반환. (품질 따름은 그리기 입구에서 걸린다, 드리우개 패스 앞에서 부르면 그 자리에서 따른다, 원본 isShadowEnabled)
	///
	/// # 돌려줌
	/// 받으면 true.
	//==============================================================================
	pub fn is_shadow_enabled(&self) -> bool {
		self.follow_quality_settings();
		self.is_shadow_enabled.get()
	}

	//==============================================================================
	/// 이번 그리기에 쓸 본 패스 프로그램 반환. (해 그림자 거르기의 변형, 원본에 변형 이름이 없거나 Pcf3x3 이면 get_shader_program 과 같다, 원본 getActiveShaderProgram)
	/// - 같은 원본에 정의만 넣은 프로그램이라 유니폼 이름이 같다. 머티리얼은 Material::apply_with_program(이 프로그램) 으로 넣는다.
	/// - 변형을 짓지 못하면 한 번 알리고 기본 프로그램으로 그린다. (다시 짓지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 본 패스 프로그램.
	//==============================================================================
	pub fn get_active_shader_program(&self, gl: &GlContext) -> Rc<ShaderProgram> {
		let Some(define_name) = self.read_shadow_filter_define_name() else {
			return self.shader_program.clone();
		};
		self.read_filter_shader_program(gl, define_name)
	}

	//==============================================================================
	/// 거르기 변형 프로그램 꺼내기. (원본 readFilterShaderProgram, 처음 부를 때 짓는다, 짓지 못하면 한 번 알리고 기본 프로그램)
	//==============================================================================
	fn read_filter_shader_program(&self, gl: &GlContext, define_name: &'static str) -> Rc<ShaderProgram> {
		if let Some((_, program)) = self.filter_shader_program_list.borrow().iter().find(|(name, _)| *name == define_name) {
			return program.clone();
		}
		let fragment_shader_source = match self.fragment_shader_source.find('\n') {
			Some(line_end) if self.fragment_shader_source.starts_with("#version") => {
				format!("{}#define {}\n{}", &self.fragment_shader_source[..=line_end], define_name, &self.fragment_shader_source[line_end + 1..])
			}
			_ => {
				format!("#define {}\n{}", define_name, self.fragment_shader_source)
			}
		};
		let program = match ShaderProgram::new(gl, &self.vertex_shader_source, &fragment_shader_source) {
			Ok(program) => {
				Rc::new(program)
			}
			Err(error) => {
				eprintln!("[SkinnedModelRenderer] 그림자 거르기 변형 {} 을 짓지 못해 기본 프로그램으로 그린다: {}", define_name, error);
				self.shader_program.clone()
			}
		};
		self.filter_shader_program_list.borrow_mut().push((define_name, program.clone()));
		program
	}

	//==============================================================================
	/// 지금 거르기의 변형 정의 이름. (원본에 그 이름이 없거나 Pcf3x3 이면 None)
	//==============================================================================
	fn read_shadow_filter_define_name(&self) -> Option<&'static str> {
		self.read_filter_define_name(self.shadow_filter.get())
	}

	//==============================================================================
	/// 거르기의 변형 정의 이름. (원본 readShadowFilterDefineName(shadowFilter), 원본에 그 이름이 없거나 Pcf3x3 이면 None)
	//==============================================================================
	fn read_filter_define_name(&self, shadow_filter: ShadowFilter) -> Option<&'static str> {
		let define_name = match shadow_filter {
			ShadowFilter::Hard => {
				"SHADOW_FILTER_HARD"
			}
			ShadowFilter::Pcss16 | ShadowFilter::Pcss32 => {
				"SHADOW_FILTER_PCSS"
			}
			ShadowFilter::Pcf3x3 => {
				return None;
			}
		};
		if !self.fragment_shader_source.contains(define_name) {
			return None;
		}
		Some(define_name)
	}

	//==============================================================================
	/// 그릴 때 쓸 본 패스 변형을 그리지 않고 미리 짓기. (원본 prewarm, 유니티 ShaderVariantCollection.WarmUp 꼴)
	/// - 본 패스, 그림자 깊이, 선은 생성 때 짓는다. 처음 쓸 때 짓는 것은 해 그림자 거르기의 변형(SHADOW_FILTER_HARD, SHADOW_FILTER_PCSS)이라 그것을 앞당긴다.
	/// - 지금 거르기(품질 단계를 따르면 지금 품질 값을 먼저 건다)와 shadow_filter_list 의 거르기 가운데 원본에 그 변형이 있고 아직 짓지 않은 것을 칸으로 맡긴다.
	/// - 칸은 걸음마다 SHADER_PREWARM_FINISH_PER_STEP 개까지 그 자리에서 짓는다. 걷는 쪽은 이 렌더러다. (HumanSkinRenderer 는 Deref 로 품은 이 렌더러)
	///   ShaderProgramPrewarmGroup 에 넣으면 그 update 의 시간 예산 안에서 짓는다.
	///
	/// # 인자
	/// - `shadow_filter_list`: 더 지을 거르기. (품질 단계를 바꿀 때 쓸 것)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. (step, wait 의 걷는 쪽은 이 렌더러)
	///
	/// # 예제
	/// 그림자 품질 단계를 바꿀 때 쓸 PCSS 변형까지 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{ShadowFilter, SkinnedModelRenderer};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = SkinnedModelRenderer::new(gl, None, None)?;
	/// 	renderer.set_shadow_filter(ShadowFilter::Hard);
	/// 	let mut prewarm = renderer.prewarm(&[ShadowFilter::Pcss16]);
	/// 	assert_eq!(prewarm.get_total_count(), 2);
	/// 	prewarm.wait(gl, &mut renderer);
	/// 	assert!(prewarm.is_ready());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm(&self, shadow_filter_list: &[ShadowFilter]) -> ShaderProgramPrewarm {
		self.follow_quality_settings();
		let mut define_name_list: Vec<&'static str> = Vec::new();
		for shadow_filter in std::iter::once(self.shadow_filter.get()).chain(shadow_filter_list.iter().copied()) {
			let Some(define_name) = self.read_filter_define_name(shadow_filter) else {
				continue;
			};
			let is_built = self.filter_shader_program_list.borrow().iter().any(|(name, _)| *name == define_name);
			if !is_built && !define_name_list.contains(&define_name) {
				define_name_list.push(define_name);
			}
		}
		let unit_list = define_name_list.iter().map(|define_name| ShaderProgramKey::create_prewarm_unit(read_filter_prewarm_unit(define_name))).collect();
		ShaderProgramPrewarm::new(unit_list)
	}

	//==============================================================================
	/// 그림자 치우침 반지름 반환. (텍셀, 지금 거르기의 read_shadow_filter_radius, 파생 렌더러의 셰이더 치우침을 같은 셈으로 맞출 때, 원본 getShadowFilterRadius)
	///
	/// # 돌려줌
	/// 반지름. (Hard 1, 나머지 1.5)
	//==============================================================================
	pub fn get_shadow_filter_radius(&self) -> f64 {
		read_shadow_filter_radius(self.shadow_filter.get())
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴, 원본 setQualityFollowing)
	/// - 스키닝 모델 렌더러가 따르는 항목은 ShadowEnabled, ShadowFilter 둘이다. 다른 항목은 무시한다.
	/// - true 면 다음 그리기 입구에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::ShadowEnabled, ShadowFilter)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 거르기를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, SkinnedModelRenderer};
	///
	/// fn follow_quality(renderer: &mut SkinnedModelRenderer) {
	/// 	renderer.set_quality_following(QualityItem::ShadowFilter, true);
	/// 	println!("{}", renderer.is_quality_following(QualityItem::ShadowFilter));
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		match item {
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following.set(is_following);
			}
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following.set(is_following);
			}
			_ => {
				return;
			}
		}
		if is_following {
			self.applied_quality_change_serial.set(None);
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (스키닝 모델 렌더러가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		match item {
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following.get()
			}
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following.get()
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (그리기 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다, 원본 followQualitySettings)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self) {
		if !self.is_shadow_filter_quality_following.get() && !self.is_shadow_enabled_quality_following.get() {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		if self.is_shadow_filter_quality_following.get() {
			self.shadow_filter.set(quality_values.shadow_filter);
		}
		if self.is_shadow_enabled_quality_following.get() {
			self.is_shadow_enabled.set(quality_values.shadow_enabled);
		}
	}

	//==============================================================================
	/// 깊이 패스 출력. (섀도우 맵 캐스팅, ShadowMap.begin_render() 이후 호출)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그림자를 드리울 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (열 우선 16개, ShadowMap::get_light_view_projection_matrix)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	///
	/// # 예제
	/// 섀도우 맵에 깊이를 그리고 화면 패스에서 그림자 받기
	/// ```rust,no_run
	/// use vanilla::{Matrix4, ShadowMap, SkinnedModel, SkinnedModelRenderer, Vector3};
	///
	/// fn draw_with_shadow(gl: &vanilla::GlContext, skinned_model_renderer: &mut SkinnedModelRenderer, shadow_map: &mut ShadowMap, skinned_model: &mut SkinnedModel, view_projection_matrix: &Matrix4, camera_position: Vector3, drawing_buffer_width: i32, drawing_buffer_height: i32) {
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	let sun_direction = Vector3::create(0.5, 0.8, 0.35).normalize();
	/// 	shadow_map.update_light_matrix(Vector3::zero(), sun_direction.multiply_scalar(-1.0), 4.0, 0.5, 30.0);
	/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
	/// 	shadow_map.begin_render(gl);
	/// 	skinned_model_renderer.draw_depth(gl, skinned_model, &light_view_projection_elements, model_matrix.get_elements());
	/// 	skinned_model_renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), 1.0 / shadow_map.get_resolution() as f64);
	/// 	skinned_model_renderer.set_shadow_strength(1.0);
	/// 	skinned_model_renderer.set_sun_direction(sun_direction.x, sun_direction.y, sun_direction.z);
	/// 	unsafe {
	/// 		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
	/// 		gl.viewport(0, 0, drawing_buffer_width, drawing_buffer_height);
	/// 		gl.clear(glow::DEPTH_BUFFER_BIT);
	/// 	}
	/// 	skinned_model_renderer.draw(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_depth(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16]) {
		self.draw_depth_with_world_offset(gl, skinned_model, light_view_projection_elements, model_matrix_elements, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 섀도우 깊이 출력. (draw_depth 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawDepth 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델.
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음)
	//==============================================================================
	pub fn draw_depth_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.read_shifted_model_elements(model_matrix_elements, world_offset);
		skinned_model.upload_pending_morph_targets(gl);
		let depth_shader_program = &self.depth_shader_program;
		depth_shader_program.use_program(gl);
		let light_view_projection_location = depth_shader_program.get_uniform_location(gl, "lightViewProjectionMatrix");
		let model_matrix_location = depth_shader_program.get_uniform_location(gl, "modelMatrix");
		unsafe {
			gl.uniform_matrix_4_f32_slice(light_view_projection_location.as_ref(), false, light_view_projection_elements);
			gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
		}
		let vertex_layout = self.read_vertex_layout(gl, depth_shader_program);
		let skin_list = skinned_model.get_skin_list();
		for drawable in skinned_model.get_drawable_list().iter() {
			let skin = match skin_list.get(drawable.skin_index) {
				Some(skin) => {
					skin
				}
				None => {
					continue;
				}
			};
			self.upload_joint_matrices(gl, &skin.joint_matrix_array);
			self.apply_morph_uniforms(gl, depth_shader_program, drawable);
			draw_drawable_triangles(gl, drawable, skinned_model.read_drawable_vertex_array(gl, drawable, vertex_layout.as_deref()).unwrap_or(drawable.vertex_array));
		}
		unsafe {
			crate::core::glstatecache::bind_vertex_array(gl, None);
		}
	}

	//==============================================================================
	/// 와이어프레임 출력. (모서리 선, 모프 / 스키닝 반영, 블렌드 / 깊이 상태는 호출자가 잡는다)
	/// - 드로어블 버텍스 어레이의 엘리먼트 버퍼를 잠시 선 인덱스로 바꿔 그리고 원래 인덱스로 되돌린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (선 인덱스가 없는 드로어블은 여기서 먼저 올린다)
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `red`: 선 색 빨강. (0 ~ 1)
	/// - `green`: 선 색 초록. (0 ~ 1)
	/// - `blue`: 선 색 파랑. (0 ~ 1)
	/// - `alpha`: 선 불투명도. (0 ~ 1, 블렌드를 켜야 반투명이 된다)
	//==============================================================================
	pub fn draw_wireframe(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], red: f64, green: f64, blue: f64, alpha: f64) {
		self.draw_wireframe_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, red, green, blue, alpha, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 와이어프레임 출력. (draw_wireframe 과 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawWireframe 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델.
	/// - `view_projection_elements`: 뷰 x 투영 행렬. (열 우선 16개, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `red`: 선 색 빨강. (0 ~ 1)
	/// - `green`: 선 색 초록. (0 ~ 1)
	/// - `blue`: 선 색 파랑. (0 ~ 1)
	/// - `alpha`: 선 불투명도. (0 ~ 1)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음)
	//==============================================================================
	pub fn draw_wireframe_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], red: f64, green: f64, blue: f64, alpha: f64, world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.read_shifted_model_elements(model_matrix_elements, world_offset);
		skinned_model.upload_pending_morph_targets(gl);
		for drawable_index in 0..skinned_model.get_drawable_list().len() {
			if skinned_model.get_drawable_list()[drawable_index].wireframe_index_buffer.is_none() {
				if let Err(error) = skinned_model.upload_wireframe_indices(gl, drawable_index) {
					eprintln!("SkinnedModelRenderer: {}", error);
				}
			}
		}
		let wireframe_shader_program = &self.wireframe_shader_program;
		wireframe_shader_program.use_program(gl);
		let view_projection_location = wireframe_shader_program.get_uniform_location(gl, "viewProjectionMatrix");
		let model_matrix_location = wireframe_shader_program.get_uniform_location(gl, "modelMatrix");
		let wireframe_color_location = wireframe_shader_program.get_uniform_location(gl, "wireframeColor");
		unsafe {
			gl.uniform_matrix_4_f32_slice(view_projection_location.as_ref(), false, view_projection_elements);
			gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
			gl.uniform_4_f64(wireframe_color_location.as_ref(), red, green, blue, alpha);
		}
		let skin_list = skinned_model.get_skin_list();
		for drawable in skinned_model.get_drawable_list().iter() {
			let (skin, wireframe_index_buffer) = match (skin_list.get(drawable.skin_index), drawable.wireframe_index_buffer) {
				(Some(skin), Some(wireframe_index_buffer)) => {
					(skin, wireframe_index_buffer)
				}
				_ => {
					continue;
				}
			};
			self.upload_joint_matrices(gl, &skin.joint_matrix_array);
			self.apply_morph_uniforms(gl, wireframe_shader_program, drawable);
			unsafe {
				crate::core::glstatecache::bind_vertex_array(gl, Some(drawable.vertex_array));
				crate::core::glstatecache::bind_buffer(gl, glow::ELEMENT_ARRAY_BUFFER, Some(wireframe_index_buffer));
				crate::core::glstatecache::draw_elements(gl, glow::LINES, drawable.wireframe_index_count as i32, drawable.wireframe_index_component_type, 0);
				crate::core::glstatecache::bind_buffer(gl, glow::ELEMENT_ARRAY_BUFFER, drawable.index_buffer);
			}
		}
		unsafe {
			crate::core::glstatecache::bind_vertex_array(gl, None);
		}
	}

	//==============================================================================
	/// 모프 유니폼 적용. (드로어블의 모프 텍스처/가중치, 타깃이 없으면 개수 0 으로 비활성)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 유니폼을 넣을 셰이더. (지금 쓰는 프로그램)
	/// - `drawable`: 모프 상태를 읽을 드로어블.
	//==============================================================================
	pub fn apply_morph_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram, drawable: &Drawable) {
		let morph_target_count_location = shader_program.get_uniform_location(gl, "morphTargetCount");
		let target_count = match drawable.morph_texture {
			Some(_) => {
				drawable.morph_target_list.len()
			}
			None => {
				0
			}
		};
		unsafe {
			gl.uniform_1_i32(morph_target_count_location.as_ref(), target_count as i32);
		}
		if target_count == 0 {
			return;
		}
		let morph_rows_per_target_location = shader_program.get_uniform_location(gl, "morphRowsPerTarget");
		let morph_texture_width_location = shader_program.get_uniform_location(gl, "morphTextureWidth");
		let morph_weights_location = shader_program.get_uniform_location(gl, "morphWeights[0]");
		let morph_texture_location = shader_program.get_uniform_location(gl, "morphTexture");
		unsafe {
			gl.uniform_1_i32(morph_rows_per_target_location.as_ref(), drawable.morph_rows_per_target);
			gl.uniform_1_i32(morph_texture_width_location.as_ref(), drawable.morph_texture_width);
			// 가중치는 vec4 배열로 올린다. (float 배열은 원소마다 한 칸이라 96 칸을 쓴다, 넷씩 묶으면 24 칸)
			let mut morph_weight_values = [0.0f32; MORPH_WEIGHT_VECTOR_COUNT * 4];
			let morph_weight_count = drawable.morph_weights.len().min(morph_weight_values.len());
			morph_weight_values[..morph_weight_count].copy_from_slice(&drawable.morph_weights[..morph_weight_count]);
			gl.uniform_4_f32_slice(morph_weights_location.as_ref(), &morph_weight_values);
			gl.uniform_1_i32(morph_texture_location.as_ref(), MORPH_TEXTURE_UNIT as i32);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + MORPH_TEXTURE_UNIT);
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, drawable.morph_texture);
			crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		}
	}

	//==============================================================================
	/// 렌더 원점 정하기. (다음 그리기부터 모델 행렬과 카메라 자리에서 이 원점을 뺀 값을 올린다, None 이면 카메라 상대가 아니다, 기본 None, 머리말)
	/// - 보기와 투영, 그림자 행렬은 같은 원점을 뺀 점을 받는 것을 준다. 원점은 본 패스는 카메라 눈(ToonRenderer::get_render_origin), 깊이 패스는 그림자 초점처럼 패스마다 바꿔도 된다.
	///
	/// # 인자
	/// - `render_origin`: 렌더 원점. ([x, y, z] f64 나 None)
	///
	/// # 예제
	/// 원점에서 백만 떨어진 모델을 카메라 상대로 그리기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, Matrix4, SkinnedModel, SkinnedModelRenderer, Vector3};
	///
	/// fn draw_far_model(gl: &vanilla::GlContext, skinned_model_renderer: &mut SkinnedModelRenderer, skinned_model: &mut SkinnedModel) {
	/// 	let mut camera = Camera3D::new();
	/// 	camera.set_perspective(std::f64::consts::FRAC_PI_3, 1.0, 2000.0);
	/// 	camera.look_at(Vector3::create(1000000.0, 80.0, 1000220.0), Vector3::create(1000000.0, 45.0, 1000000.0), Vector3::up());
	/// 	let eye_position = camera.get_eye_position();
	/// 	skinned_model_renderer.set_render_origin(Some([eye_position.x, eye_position.y, eye_position.z]));
	/// 	let view_projection_matrix = camera.get_relative_view_projection_matrix();
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	skinned_model_renderer.draw_with_world_offset(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), eye_position.x, eye_position.y, eye_position.z, Some([1000000.0, 0.0, 1000000.0]));
	/// 	println!("{:?}", skinned_model_renderer.get_render_origin());
	/// }
	/// ```
	//==============================================================================
	pub fn set_render_origin(&mut self, render_origin: Option<[f64; 3]>) {
		match render_origin {
			Some(render_origin) => {
				self.is_relative_pass = true;
				self.render_origin = render_origin;
			}
			None => {
				self.is_relative_pass = false;
				self.render_origin = [0.0; 3];
			}
		}
	}

	//==============================================================================
	/// 렌더 원점. (카메라 상대가 아니면 [0, 0, 0])
	///
	/// # 돌려줌
	/// [x, y, z] (f64)
	//==============================================================================
	pub fn get_render_origin(&self) -> [f64; 3] {
		self.render_origin
	}

	//==============================================================================
	/// 그리기의 모델 행렬 수 읽기. (렌더 원점을 정했으면 빼고, world_offset 이 있으면 더한다, f64 로 셈해 f32 칸에 한 번만 줄인다, 원본 readShiftedModelElements)
	/// - 둘 다 없으면 받은 수를 그대로 돌려준다. (예전과 같은 길)
	///
	/// # 인자
	/// - `model_matrix_elements`: 모델 행렬. (열 우선 16개)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64 나 None)
	///
	/// # 돌려줌
	/// 올릴 모델 행렬. (열 우선 16개)
	//==============================================================================
	pub(crate) fn read_shifted_model_elements(&self, model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) -> [f32; 16] {
		if !self.is_relative_pass && world_offset.is_none() {
			return *model_matrix_elements;
		}
		let offset = world_offset.unwrap_or([0.0; 3]);
		let render_origin = self.render_origin;
		let shift = [offset[0] - render_origin[0], offset[1] - render_origin[1], offset[2] - render_origin[2]];
		crate::graphics3d::renderer3d::create_shifted_matrix(&Matrix4 { elements: *model_matrix_elements }, shift).elements
	}

	//==============================================================================
	/// 섀도우 맵 설정. (본 패스에서 그림자 수신, 행렬은 복사해 둔다)
	///
	/// # 인자
	/// - `shadow_map_texture`: 섀도우 맵 깊이 텍스처. (None 이면 그림자를 받지 않는다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (16개를 복사해 둔다, None 이면 그림자를 받지 않는다)
	/// - `texel_size`: 섀도우 맵 텍셀 크기. (1 / 해상도, PCF 표본 간격, 기본 1 / 2048)
	/// - PCSS 빛 각반지름은 기본값(DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS)이다. (set_shadow_map_with_light_angular_radius)
	//==============================================================================
	pub fn set_shadow_map(&mut self, shadow_map_texture: Option<GlTexture>, light_view_projection_elements: Option<&[f32; 16]>, texel_size: f64) {
		self.set_shadow_map_with_light_angular_radius(shadow_map_texture, light_view_projection_elements, texel_size, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS);
	}

	//==============================================================================
	/// 섀도우 맵과 PCSS 빛 크기 설정. (set_shadow_map 과 같고 빛 각반지름을 더 받는다, 원본 setShadowMap 의 넷째 인자)
	///
	/// # 인자
	/// - `shadow_map_texture`: 섀도우 맵 깊이 텍스처. (None 이면 그림자를 받지 않는다)
	/// - `light_view_projection_elements`: 빛의 뷰 x 투영 행렬. (16개를 복사해 둔다, None 이면 그림자를 받지 않는다)
	/// - `texel_size`: 섀도우 맵 텍셀 크기. (1 / 해상도)
	/// - `light_angular_radius`: PCSS 빛 각반지름. (라디안, ShadowMap::get_light_angular_radius, 거르기가 PCSS 일 때만 쓴다)
	///
	/// # 예제
	/// 섀도우 맵의 빛 크기까지 넘기기
	/// ```rust,no_run
	/// use vanilla::{ShadowMap, SkinnedModelRenderer};
	///
	/// fn receive_shadow(renderer: &mut SkinnedModelRenderer, shadow_map: &ShadowMap) {
	/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
	/// 	renderer.set_shadow_map_with_light_angular_radius(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), 1.0 / shadow_map.get_resolution() as f64, shadow_map.get_light_angular_radius());
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_map_with_light_angular_radius(&mut self, shadow_map_texture: Option<GlTexture>, light_view_projection_elements: Option<&[f32; 16]>, texel_size: f64, light_angular_radius: f64) {
		self.shadow_map_texture = shadow_map_texture;
		self.light_view_projection_elements = light_view_projection_elements.copied();
		self.shadow_texel_size = texel_size;
		self.light_angular_radius = light_angular_radius;
	}

	//==============================================================================
	/// 그림자 강도 설정. (0 = 수신 안 함)
	///
	/// # 인자
	/// - `shadow_strength`: 그림자 강도. (0 ~ 1, 0 이면 받지 않는다, 기본 0)
	//==============================================================================
	pub fn set_shadow_strength(&mut self, shadow_strength: f64) {
		self.shadow_strength = shadow_strength;
	}

	//==============================================================================
	/// 태양 방향 설정.
	///
	/// # 인자
	/// - `x`: 태양 쪽을 가리키는 방향 X. (셰이더가 정규화한다, 기본 (0, 1, 0))
	/// - `y`: 방향 Y.
	/// - `z`: 방향 Z.
	//==============================================================================
	pub fn set_sun_direction(&mut self, x: f64, y: f64, z: f64) {
		self.sun_direction = [x, y, z];
	}

	//==============================================================================
	/// 안개 색 설정.
	///
	/// # 인자
	/// - `red`: 빨강. (0 ~ 1)
	/// - `green`: 초록. (0 ~ 1)
	/// - `blue`: 파랑. (0 ~ 1)
	//==============================================================================
	pub fn set_fog_color(&mut self, red: f64, green: f64, blue: f64) {
		self.fog_color = [red, green, blue];
	}

	//==============================================================================
	/// 안개 거리 범위 설정.
	///
	/// # 인자
	/// - `start_distance`: 안개가 끼기 시작하는 카메라 거리. (월드 단위, 기본 55)
	/// - `end_distance`: 안개가 다 덮는 카메라 거리. (월드 단위, 기본 250, 사이는 smoothstep)
	//==============================================================================
	pub fn set_fog_range(&mut self, start_distance: f64, end_distance: f64) {
		self.fog_range = [start_distance, end_distance];
	}

	//==============================================================================
	/// 빈 그림자 텍스처 반환. (그림자를 받지 않을 때 섀도우 유닛에 묶는 1x1 비교 깊이 텍스처, 파생 렌더러가 같이 쓴다)
	///
	/// # 돌려줌
	/// 1x1 비교 깊이 텍스처. (렌더러가 들고 있으니 지우지 않는다)
	//==============================================================================
	pub fn get_empty_shadow_texture(&self) -> GlTexture {
		self.empty_shadow_texture
	}

	//==============================================================================
	/// 그리는 셰이더. (원본 getShader, 기본은 "vanilla/lit", HumanSkinRenderer 는 "vanilla/skin", 대체 소스로 지었으면 None)
	///
	/// # 돌려줌
	/// 셰이더. (대체 소스로 지었으면 None)
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::{GlContext, SkinnedModelRenderer};
	///
	/// fn check_shader(gl: &GlContext) {
	/// 	let renderer = SkinnedModelRenderer::new(gl, None, None).unwrap();
	/// 	assert_eq!(renderer.get_shader().map(|shader| shader.get_name()), Some("vanilla/lit"));
	/// }
	/// ```
	//==============================================================================
	pub fn get_shader(&self) -> Option<&Shader> {
		self.shader.as_deref()
	}

	//==============================================================================
	/// 셰이더 프로그램 반환. (스키닝 PBR 템플릿, 모델과 머티리얼이 나눠 든다)
	///
	/// # 돌려줌
	/// 셰이더 프로그램. (Rc 를 복제해 준다)
	//==============================================================================
	pub fn get_shader_program(&self) -> Rc<ShaderProgram> {
		self.shader_program.clone()
	}

	//==============================================================================
	/// 깊이 셰이더 프로그램 반환.
	///
	/// # 돌려줌
	/// 깊이 패스 셰이더 프로그램. (draw_depth 가 쓴다)
	//==============================================================================
	pub fn get_depth_shader_program(&self) -> &ShaderProgram {
		&self.depth_shader_program
	}

	//==============================================================================
	/// 와이어프레임 셰이더 프로그램 반환.
	///
	/// # 돌려줌
	/// 와이어프레임 셰이더 프로그램. (draw_wireframe 이 쓴다)
	//==============================================================================
	pub fn get_wireframe_shader_program(&self) -> &ShaderProgram {
		&self.wireframe_shader_program
	}

	//==============================================================================
	/// 프로그램이 읽는 꼭짓점 꼴. (SkinnedModel::read_vertex_layout 을 프로그램마다 한 번 읽어 담아 둔다, 표준 꼴이면 None, 원본 readVertexLayout)
	//==============================================================================
	fn read_vertex_layout(&self, gl: &GlContext, shader_program: &ShaderProgram) -> Option<Rc<SkinnedVertexLayout>> {
		let program = shader_program.get_program();
		if let Some((_program, vertex_layout)) = self.vertex_layout_list.borrow().iter().find(|(listed_program, _vertex_layout)| *listed_program == program) {
			return vertex_layout.clone();
		}
		let vertex_layout = SkinnedModel::read_vertex_layout(gl, shader_program).map(Rc::new);
		self.vertex_layout_list.borrow_mut().push((program, vertex_layout.clone()));
		vertex_layout
	}
}

//==============================================================================
/// 드로어블 삼각형 출력. (인덱스가 있으면 drawElements, 없으면 drawArrays, vertex_array 는 프로그램의 꼭짓점 꼴에 맞춘 것)
//==============================================================================
fn draw_drawable_triangles(gl: &GlContext, drawable: &Drawable, vertex_array: GlVertexArray) {
	unsafe {
		crate::core::glstatecache::bind_vertex_array(gl, Some(vertex_array));
		if drawable.is_indexed {
			crate::core::glstatecache::draw_elements(gl, glow::TRIANGLES, drawable.index_count as i32, drawable.index_component_type, drawable.index_byte_offset);
		}
		else {
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, drawable.vertex_count as i32);
		}
	}
}


//==============================================================================
/// 거르기 변형 정의 이름의 미리 짓기 칸 차례. (SHADOW_FILTER_HARD 0, SHADOW_FILTER_PCSS 1)
//==============================================================================
fn read_filter_prewarm_unit(define_name: &str) -> u32 {
	if define_name == "SHADOW_FILTER_PCSS" {
		1
	}
	else {
		0
	}
}

impl ShaderProgramPrewarmSource for SkinnedModelRenderer {
	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 거르기 변형을 finish_budget 개까지 그 자리에서 짓고 뺀다)
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool {
		let mut budget = finish_budget;
		while budget > 0 && !unit_list.is_empty() {
			let unit = unit_list.remove(0);
			budget -= 1;
			let define_name = if unit.material_id == 1 { "SHADOW_FILTER_PCSS" } else { "SHADOW_FILTER_HARD" };
			self.read_filter_shader_program(gl, define_name);
		}
		unit_list.is_empty()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::graphics3d::skinnedmodel::MORPH_TARGET_MAXIMUM;

	//==============================================================================
	/// 셰이더 소스의 배열 크기가 상수와 같은지. (원본 템플릿 ${MORPH_TARGET_MAXIMUM} 자리)
	//==============================================================================
	#[test]
	fn morph_glsl_matches_maximum() {
		let expected_declaration = format!("uniform vec4 morphWeights[{}];", MORPH_TARGET_MAXIMUM / 4);
		assert!(MORPH_GLSL.contains(&expected_declaration));
		for source in [SKINNED_VERTEXSHADER_SOURCE, SKINNED_DEPTH_VERTEXSHADER_SOURCE, SKINNED_WIREFRAME_VERTEXSHADER_SOURCE] {
			assert!(source.starts_with("#version 300 es"));
			assert!(source.contains(MORPH_GLSL));
			assert!(source.contains(crate::graphics3d::jointblock::JOINT_BLOCK_GLSL));
		}
	}
}
