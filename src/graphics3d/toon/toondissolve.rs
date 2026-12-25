//==============================================================================
//! 툰 디졸브. (안쪽용, 원본 src/graphics3d/toon/toondissolve.js, 녹아 사라지거나 나타나는 그리기의 셰이더 조각과 유니폼 값, 몸, 바깥선 껍데기, 그림자 깊이, 선의 판 네 프로그램이 같은 글과 같은 값을 쓴다)
//! - 디졸브 값 v 는 그리기 꼴 dissolve_mode 대로 읽는다. Mask 는 컨트롤 텍스처 A, Uv 는 dot(uv - 원점, 방향) / dot(방향, 방향), Position 은 모형 자리로 같은 셈이다.
//!   여기에 (값 잡음 - 0.5) x 잡음 세기를 더한다. 잡음 자리는 Mask 와 Uv 면 그 텍스처 좌표, Position 이면 모형 자리에 잡음 배를 곱한 것이다.
//! - 남김 k = smoothstep(진행 - 부드러움, 진행 + 부드러움, v). 불투명한 그리기와 그림자 깊이, 선의 판은 k < 0.5 면 버리고, 비치는 그리기의 몸과 바깥선은 불투명도에 k 를 곱한다. (k 가 0 인 화소는 버린다, 깊이 먼저 그리기가 녹은 자리에 깊이를 남기지 않게)
//! - 경계 e = 1 - smoothstep(진행, 진행 + 경계 폭, v). 바탕색을 디졸브 색 쪽으로 e 만큼 섞고, 빛남에 디졸브 색 x 경계 빛남 x e 를 더한다. (몸만)
//! - 진행 0 은 하나도 녹지 않는다. (갈래를 넣지 않은 프로그램으로 그린다) 진행 1 은 v 와 상관없이 모두 녹는다.
//! - 모형 자리와 텍스처 좌표는 꼭짓점 어트리뷰트 그대로다. (모프, 머티리얼 정점 조각, 뼈대, 모형 행렬을 걸기 전의 처음 자리) 움직이는 모형에서도 무늬가 표면에 붙어 있고, 네 프로그램의 녹은 경계가 맞는다.
//!   바깥선 껍데기의 어트리뷰트 자리도 밀기 전의 몸 자리다.
//! - lilToon Dissolve (<https://lilxyzw.github.io/lilToon/ja_JP/advanced/dissolve.html>) "出現・退場アニメーションや変身エフェクト、部分的に溶ける表現"
//==============================================================================
use crate::core::graphic::GlTexture;
use crate::graphics3d::materialbase::MeshMaterial;
use crate::graphics3d::meshshaders::DISSOLVE_KEYWORD;
use crate::graphics3d::screenoutline::LineDrawOptions;
use crate::graphics3d::toon::toonmaterial::ToonDissolveMode;
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;

/// 디졸브 유니폼. (원본 DISSOLVE_UNIFORM_NAMES, vec4 여섯, 값 자리는 write_uniform_values)
pub(crate) const DISSOLVE_UNIFORM_NAMES: [&str; 6] = ["dissolveSettings", "dissolveColor", "dissolveOrigin", "dissolveDirection", "dissolveUvTransform", "dissolveOptions"];
pub(crate) const DISSOLVE_UNIFORM_FLOAT_COUNT: usize = 24;
/// 녹는 자리를 정하는 값의 수. (그림자 캐시가 견준다, read_shape_values)
pub(crate) const DISSOLVE_SHAPE_FLOAT_COUNT: usize = 16;
const DEFAULT_DIRECTION: [f64; 3] = [0.0, 1.0, 0.0]; // 방향 기본값. (길이가 v 0 에서 1 까지의 거리)

/// 디졸브 정점 셰이더의 main 앞에 두는 선언. (원본 DISSOLVE_VERTEX_HEAD_GLSL, 네 프로그램이 같다)
macro_rules! dissolve_vertex_head_glsl_source {
	() => {
		"// 디졸브가 읽는 모형의 처음 자리와 텍스처 좌표. (모프, 정점 조각, 뼈대를 걸기 전)\nout vec2 dissolveUv;\nout vec3 dissolvePosition;\n"
	};
}
pub(crate) use dissolve_vertex_head_glsl_source;

/// 디졸브 정점 셰이더의 main 안의 셈. (원본 DISSOLVE_VERTEX_BODY_GLSL)
macro_rules! dissolve_vertex_body_glsl_source {
	() => {
		"\tdissolveUv = vertexUv.xy;\n\tdissolvePosition = vertexPosition;\n"
	};
}
pub(crate) use dissolve_vertex_body_glsl_source;

/// 컨트롤 텍스처 선언. (원본 DISSOLVE_SAMPLER_GLSL, 몸은 이미 선언한 것을, 나머지 셋은 이것을 쓴다)
macro_rules! dissolve_sampler_glsl_source {
	() => {
		"// 컨트롤 텍스처. (A 가 디졸브 마스크, 몸과 같은 유닛, 주지 않은 그리기는 흰 텍스처)\nuniform sampler2D controlTexture;\n"
	};
}
pub(crate) use dissolve_sampler_glsl_source;

/// 디졸브 조각 셰이더 글. (원본 DISSOLVE_FRAGMENT_GLSL, controlTexture 샘플러 선언 뒤에 둔다)
/// - 값 잡음은 정수 해시를 격자 모서리마다 하나씩 읽어 섞은 것이다. (텍스처 좌표는 네 모서리, 모형 자리는 세 축이라 여덟 모서리)
macro_rules! dissolve_fragment_glsl_source {
	() => {
		"in vec2 dissolveUv;
in vec3 dissolvePosition;
// 디졸브 꼴. (x 모드 1 마스크 2 텍스처 좌표 3 모형 자리, y 진행, z 경계 폭, w 부드러움)
uniform vec4 dissolveSettings;
// 디졸브 색. (rgb sRGB 경계 색, a 경계 빛남)
uniform vec4 dissolveColor;
// 디졸브 원점. (xyz 원점, w 잡음 세기)
uniform vec4 dissolveOrigin;
// 디졸브 방향. (xyz 방향, 길이가 0 에서 1 까지의 거리, w 잡음 배)
uniform vec4 dissolveDirection;
// 마스크의 텍스처 좌표 옮김. (몸의 uvTransform)
uniform vec4 dissolveUvTransform;
// 디졸브 고르기. (x 마스크의 상자 투영 배, 0 이면 끔, y 비치는 그리기면 1)
uniform vec4 dissolveOptions;
// 격자 모서리의 값. (0 ~ 1, 정수 해시)
float readDissolveHash(highp ivec3 cell) {
	highp uint hash = uint(cell.x) * 3331601891u ^ uint(cell.y) * 2163621203u ^ uint(cell.z) * 3527987513u;
	hash = (hash ^ (hash >> 16u)) * 2728278173u;
	hash = (hash ^ (hash >> 15u)) * 2845210691u;
	hash ^= hash >> 16u;
	return float(hash >> 8u) / 16777215.0;
}
// 값 잡음. (0 ~ 1, 격자 모서리의 값을 부드럽게 섞는다, 모형 자리만 셋째 축도 섞는다)
float readDissolveNoise(vec3 point) {
	vec3 cellPosition = floor(point);
	vec3 blend = point - cellPosition;
	blend = blend * blend * (3.0 - 2.0 * blend);
	highp ivec3 cell = ivec3(cellPosition);
	float value = mix(mix(readDissolveHash(cell), readDissolveHash(cell + ivec3(1, 0, 0)), blend.x), mix(readDissolveHash(cell + ivec3(0, 1, 0)), readDissolveHash(cell + ivec3(1, 1, 0)), blend.x), blend.y);
	if (dissolveSettings.x > 2.5) {
		float upperValue = mix(mix(readDissolveHash(cell + ivec3(0, 0, 1)), readDissolveHash(cell + ivec3(1, 0, 1)), blend.x), mix(readDissolveHash(cell + ivec3(0, 1, 1)), readDissolveHash(cell + ivec3(1, 1, 1)), blend.x), blend.y);
		value = mix(value, upperValue, blend.z);
	}
	return value;
}
// 디졸브 값. (작은 곳부터 녹는다)
float readDissolveValue() {
	vec3 point = dissolveSettings.x > 2.5 ? dissolvePosition : vec3(dissolveUv, 0.0);
	float value = 0.0;
	if (dissolveSettings.x < 1.5) {
		// 마스크: 컨트롤 텍스처의 다른 채널과 같은 텍스처 좌표로 A 를 읽는다. (상자 투영도 같은 셈, 시차는 보는 쪽에 따라 달라 넣지 않는다)
		vec2 maskUv = dissolveUv;
		if (dissolveOptions.x > 0.0) {
			vec3 localFace = abs(cross(dFdx(dissolvePosition), dFdy(dissolvePosition)));
			localFace += vec3(0.002, 0.001, 0.0) * (localFace.x + localFace.y + localFace.z);
			maskUv = (localFace.x >= localFace.y && localFace.x >= localFace.z ? dissolvePosition.zy : (localFace.y >= localFace.z ? dissolvePosition.xz : dissolvePosition.xy)) * dissolveOptions.x;
		}
		maskUv = maskUv * dissolveUvTransform.zw + dissolveUvTransform.xy;
		point = vec3(maskUv, 0.0);
		value = texture(controlTexture, maskUv).a;
	}
	else {
		value = dot(point - dissolveOrigin.xyz, dissolveDirection.xyz) / dot(dissolveDirection.xyz, dissolveDirection.xyz);
	}
	if (dissolveOrigin.w > 0.0) {
		value += (readDissolveNoise(point * dissolveDirection.w) - 0.5) * dissolveOrigin.w;
	}
	return value;
}
// 녹은 화소를 버리고 불투명도에 곱할 남김을 돌려준다. (불투명한 그리기는 남김 0.5 에서 끊어 1, 비치는 그리기는 남김 그대로, 진행 1 은 모두 녹는다)
float applyDissolve(float value) {
	float feather = max(dissolveSettings.w, 0.00001);
	float kept = dissolveSettings.y >= 1.0 ? 0.0 : smoothstep(dissolveSettings.y - feather, dissolveSettings.y + feather, value);
	// 문턱을 먼저 고른다. (유니폼으로 가른 조건 안의 버리기 문을 통째로 빠뜨리는 드라이버가 있다, 갤럭시 폴드3 의 Adreno 660)
	float discardLimit = dissolveOptions.y > 0.5 ? 0.0 : 0.5;
	if (kept <= 0.0 || kept < discardLimit) {
		discard;
	}
	return dissolveOptions.y > 0.5 ? kept : 1.0;
}
// 경계 몫. (진행에서 1, 진행 + 경계 폭에서 0)
float readDissolveEdge(float value) {
	return dissolveSettings.z > 0.0 ? 1.0 - smoothstep(dissolveSettings.y, dissolveSettings.y + dissolveSettings.z, value) : 0.0;
}
"
	};
}
pub(crate) use dissolve_fragment_glsl_source;

//==============================================================================
/// 디졸브 꼴. (ToonDrawOptions 와 LineDrawOptions 가 같은 칸을 이것으로 풀어 같은 셈을 쓴다)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct ToonDissolve {
	/// 모드. (디졸브를 갖추지 않은 셰이더의 재질이면 None)
	mode: ToonDissolveMode,
	amount: f64,
	edge_width: f64,
	feather: f64,
	color: [f64; 3],
	emission: f64,
	origin: [f64; 3],
	direction: [f64; 3],
	noise_strength: f64,
	noise_scale: f64,
	control_texture: Option<GlTexture>,
	uv_transform: [f64; 4],
	box_projection_scale: f64,
}

//==============================================================================
/// 유한한 수면 그 값, 아니면 기본값. (원본 readFiniteNumber)
//==============================================================================
fn read_finite(value: f64, default_value: f64) -> f64 {
	if value.is_finite() { value } else { default_value }
}

//==============================================================================
/// 앞 count 칸이 모두 유한한 수면 그것, 아니면 기본값. (원본 readFiniteNumbers)
//==============================================================================
fn read_finite_list(values: [f64; 3], count: usize, default_values: [f64; 3]) -> [f64; 3] {
	if values.iter().take(count).all(|value| value.is_finite()) { values } else { default_values }
}

//==============================================================================
/// 디졸브를 받는 재질인지. (툰 재질과 재질 없는 그리기(None)는 늘, 셰이더를 든 재질은 그 셰이더가 재질 키워드 dissolve 를 갖췄을 때, LitMaterial 과 UnlitMaterial 이 갖췄다, 원본 isDissolvableMaterial)
//==============================================================================
pub(crate) fn is_dissolvable_material(mesh_material: Option<&dyn MeshMaterial>) -> bool {
	mesh_material.is_none_or(|mesh_material| mesh_material.get_shader().read_material_keyword_bit(DISSOLVE_KEYWORD) != 0)
}

//==============================================================================
/// 그리기 꼴의 모드. (디졸브를 갖추지 않은 셰이더의 재질이면 None)
//==============================================================================
fn read_dissolve_mode(mode: ToonDissolveMode, mesh_material: Option<&dyn MeshMaterial>) -> ToonDissolveMode {
	if mode != ToonDissolveMode::None && is_dissolvable_material(mesh_material) { mode } else { ToonDissolveMode::None }
}

impl ToonDissolve {
	//==============================================================================
	/// 그리기 꼴에서 풀기. (디졸브를 갖추지 않은 셰이더의 재질이면 끈 것)
	//==============================================================================
	pub(crate) fn from_draw_options(options: &ToonDrawOptions) -> ToonDissolve {
		ToonDissolve { mode: read_dissolve_mode(options.dissolve_mode, options.mesh_material), amount: options.dissolve_amount, edge_width: options.dissolve_edge_width, feather: options.dissolve_feather, color: options.dissolve_color, emission: options.dissolve_emission, origin: options.dissolve_origin, direction: options.dissolve_direction, noise_strength: options.dissolve_noise_strength, noise_scale: options.dissolve_noise_scale, control_texture: options.control_texture, uv_transform: options.uv_transform, box_projection_scale: options.box_projection_scale }
	}

	//==============================================================================
	/// 선의 판 그리기 꼴에서 풀기. (경계 색과 빛남은 선의 판이 쓰지 않는다)
	//==============================================================================
	pub(crate) fn from_line_options(options: &LineDrawOptions) -> ToonDissolve {
		ToonDissolve { mode: read_dissolve_mode(options.dissolve_mode, options.mesh_material), amount: options.dissolve_amount, edge_width: 0.0, feather: options.dissolve_feather, color: [1.0; 3], emission: 0.0, origin: options.dissolve_origin, direction: options.dissolve_direction, noise_strength: options.dissolve_noise_strength, noise_scale: options.dissolve_noise_scale, control_texture: options.control_texture, uv_transform: options.uv_transform, box_projection_scale: options.box_projection_scale }
	}

	//==============================================================================
	/// 디졸브 모드 번호. (원본 readDissolveModeIndex, 끔 0, 마스크 1, 텍스처 좌표 2, 모형 자리 3)
	//==============================================================================
	pub(crate) fn read_mode_index(&self) -> u32 {
		match self.mode {
			ToonDissolveMode::None => 0,
			ToonDissolveMode::Mask => 1,
			ToonDissolveMode::Uv => 2,
			ToonDissolveMode::Position => 3,
		}
	}

	//==============================================================================
	/// 디졸브 진행. (원본 readDissolveAmount, 0 ~ 1 로 자름, 모드를 껐거나 유한하지 않으면 0, 0 보다 크면 디졸브 갈래로 그린다)
	//==============================================================================
	pub(crate) fn read_amount(&self) -> f64 {
		if self.mode == ToonDissolveMode::None { 0.0 } else { read_finite(self.amount, 0.0).clamp(0.0, 1.0) }
	}

	//==============================================================================
	/// 디졸브 마스크가 읽을 컨트롤 텍스처. (원본 readDissolveMaskTexture, Mask 모드에 control_texture 를 준 그리기만, 아니면 None 이라 흰 텍스처)
	//==============================================================================
	pub(crate) fn read_mask_texture(&self) -> Option<GlTexture> {
		if self.mode == ToonDissolveMode::Mask { self.control_texture } else { None }
	}

	//==============================================================================
	/// 디졸브 유니폼 값. (원본 writeDissolveUniformValues, DISSOLVE_UNIFORM_NAMES 차례의 vec4 여섯, 디졸브를 켠 그리기만 부른다)
	/// - 방향의 길이가 0 이면 기본 방향이다. Uv 모드는 원점과 방향의 x, y 만 쓴다. (z 는 0)
	/// - 마스크의 텍스처 좌표 옮김과 상자 투영 배는 Mask 모드만 그 값이다. (아니면 기본값이라 바뀌어도 그림자를 다시 그리지 않는다)
	/// - `is_transparent`: 비치는 그리기인지. (몸과 바깥선의 불투명도에 남김을 곱한다)
	//==============================================================================
	pub(crate) fn read_uniform_values(&self, is_transparent: bool) -> [f64; DISSOLVE_UNIFORM_FLOAT_COUNT] {
		let is_planar = self.mode != ToonDissolveMode::Position;
		let is_masked = self.mode == ToonDissolveMode::Mask;
		let color = read_finite_list(self.color, 3, [1.0; 3]);
		let origin = read_finite_list(self.origin, if is_planar { 2 } else { 3 }, [0.0; 3]);
		let mut direction = read_finite_list(self.direction, if is_planar { 2 } else { 3 }, DEFAULT_DIRECTION);
		if direction[0] == 0.0 && direction[1] == 0.0 && (is_planar || direction[2] == 0.0) {
			direction = DEFAULT_DIRECTION;
		}
		let uv_transform = if is_masked { self.uv_transform } else { [0.0, 0.0, 1.0, 1.0] };
		[
			self.read_mode_index() as f64, self.read_amount(), read_finite(self.edge_width, 0.05).max(0.0), read_finite(self.feather, 0.01).max(0.0),
			color[0], color[1], color[2], read_finite(self.emission, 1.0).max(0.0),
			origin[0], origin[1], if is_planar { 0.0 } else { origin[2] }, read_finite(self.noise_strength, 0.0).max(0.0),
			direction[0], direction[1], if is_planar { 0.0 } else { direction[2] }, read_finite(self.noise_scale, 8.0),
			uv_transform[0], uv_transform[1], uv_transform[2], uv_transform[3],
			if is_masked { read_finite(self.box_projection_scale, 0.0).max(0.0) } else { 0.0 }, if is_transparent { 1.0 } else { 0.0 }, 0.0, 0.0,
		]
	}

	//==============================================================================
	/// 녹는 자리를 정하는 값. (원본 writeDissolveShapeValues, 그림자 캐시가 드리우개의 모양이 바뀌었는지 견준다, 경계 폭과 색, 빛남은 그림자 모양에 닿지 않아 뺀다)
	//==============================================================================
	pub(crate) fn read_shape_values(&self) -> [f64; DISSOLVE_SHAPE_FLOAT_COUNT] {
		let uniform_values = self.read_uniform_values(false);
		let mut values = [0.0; DISSOLVE_SHAPE_FLOAT_COUNT];
		values[0] = uniform_values[0];
		values[1] = uniform_values[1];
		values[2] = uniform_values[3];
		values[3] = uniform_values[20];
		values[4..16].copy_from_slice(&uniform_values[8..20]);
		values
	}

	//==============================================================================
	/// 디졸브 꼴이 같은지. (자동 인스턴싱이 묶어도 되는지, 모드를 끈 그리기끼리는 나머지 칸을 보지 않는다)
	//==============================================================================
	pub(crate) fn is_same(&self, other: &ToonDissolve) -> bool {
		self.mode == other.mode && (self.mode == ToonDissolveMode::None || (self.read_mask_texture() == other.read_mask_texture() && self.read_uniform_values(false) == other.read_uniform_values(false)))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 꼴을 유니폼 값으로 푸는 셈이 원본과 같다. (기본값, 자르기, 텍스처 좌표 모드의 z, 길이 0 방향, 마스크만의 옮김)
	//==============================================================================
	#[test]
	fn uniform_values_follow_mode() {
		let base = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.4, ..ToonDrawOptions::default() };
		let values = ToonDissolve::from_draw_options(&base).read_uniform_values(false);
		assert_eq!(values, [3.0, 0.4, 0.05, 0.01, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 8.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
		let planar = ToonDissolve::from_draw_options(&ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 3.0, dissolve_origin: [0.1, 0.2, 5.0], dissolve_direction: [0.0, 0.0, 2.0], dissolve_edge_width: -1.0, dissolve_noise_strength: f64::NAN, uv_transform: [0.5, 0.0, 2.0, 2.0], ..ToonDrawOptions::default() }).read_uniform_values(true);
		assert_eq!(planar, [2.0, 1.0, 0.0, 0.01, 1.0, 1.0, 1.0, 1.0, 0.1, 0.2, 0.0, 0.0, 0.0, 1.0, 0.0, 8.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0]);
		let masked = ToonDissolve::from_draw_options(&ToonDrawOptions { dissolve_mode: ToonDissolveMode::Mask, dissolve_amount: 0.5, box_projection_scale: 0.25, uv_transform: [0.5, 0.0, 2.0, 2.0], ..ToonDrawOptions::default() }).read_uniform_values(false);
		assert_eq!(masked[16..22], [0.5, 0.0, 2.0, 2.0, 0.25, 0.0]);
		let off = ToonDissolve::from_draw_options(&ToonDrawOptions { dissolve_amount: 0.5, ..ToonDrawOptions::default() });
		assert_eq!(off.read_amount(), 0.0);
		// LitMaterial 의 셰이더는 디졸브를 갖췄다.
		let lit_material = crate::LitMaterial::new_with_options(crate::LitMaterialOptions::default());
		assert_eq!(ToonDissolve::from_draw_options(&ToonDrawOptions { mesh_material: Some(&lit_material), ..base }).read_uniform_values(false), values);
	}

	//==============================================================================
	/// 그림자 캐시가 견주는 값은 녹는 자리만 본다. (경계 폭, 색, 빛남이 달라도 같고 진행이 다르면 다르다) 자동 인스턴싱은 경계 색까지 견준다.
	//==============================================================================
	#[test]
	fn shape_values_ignore_edge_look() {
		let base = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.4, ..ToonDrawOptions::default() };
		let first = ToonDissolve::from_draw_options(&base);
		let edge = ToonDissolve::from_draw_options(&ToonDrawOptions { dissolve_edge_width: 0.3, dissolve_color: [1.0, 0.0, 0.0], dissolve_emission: 4.0, ..base });
		let moved = ToonDissolve::from_draw_options(&ToonDrawOptions { dissolve_amount: 0.5, ..base });
		assert_eq!(first.read_shape_values(), edge.read_shape_values());
		assert_ne!(first.read_shape_values(), moved.read_shape_values());
		assert!(first.is_same(&first) && !first.is_same(&edge) && !first.is_same(&moved));
		let off = ToonDissolve::from_draw_options(&ToonDrawOptions { dissolve_amount: 0.4, ..ToonDrawOptions::default() });
		assert!(off.is_same(&ToonDissolve::from_draw_options(&ToonDrawOptions::default())));
	}
}
