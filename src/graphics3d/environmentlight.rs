//==============================================================================
//! 환경광과 환경 반사의 셰이더 조각과 유니폼 블록. (원본 graphics3d/environmentlight.js 와 같은 글)
//! - 환경광 블록(EnvironmentLight)은 구면 조화 함수의 벡터 아홉, 환경의 돌림, 반사의 세기와 밉 수를 담는다. 확산 바탕빛은 텍스처 없이 이 블록만으로 난다. (샘플러를 쓰지 않는다)
//! - 반사는 거칠기마다 거른 큐브맵 하나(environmentReflectionTexture)를 읽는다. 환경 BRDF 는 표 텍스처 대신 근사식이라 샘플러는 하나만 는다.
//! - 여러 번 튕김 보정을 늘 건다. GGX 한 번 튕김만 세면 거친 금속이 빛을 잃는다(거칠기 1 에서 반 남짓만 남는다). 잃은 몫을 바탕빛으로 되돌리면 흰 환경에서 흰 금속과 흰 비금속이 거칠기와 상관없이 환경과 같은 밝기다.
//!   페르난데스 아게라 2019 "A Multiple-Scattering Microfacet Model for Real-Time Image-based Lighting" (JCGT 8-1)
//! - 환경의 빛은 방사 휘도라 화면의 하늘과 같은 단위다. 빛 꼴이 ÷π(energyNormalized)여도 바뀌지 않는다. (하늘과 땅 반구는 해와 같은 단위라 ÷π 를 받는다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::GlBuffer;
use crate::core::shaderprogram::ENVIRONMENT_BLOCK_BINDING;
use crate::graphics3d::lightenvironment::LightEnvironment;
use crate::graphics3d::renderer3d::float_slice_to_bytes;
use std::cell::{Cell, RefCell};

/// 환경광 블록의 실수 수. (vec4 열하나: 확산 벡터 아홉, 돌림, 반사)
const ENVIRONMENT_BLOCK_FLOAT_COUNT: usize = 44;

/// 환경 반사 큐브맵의 텍스처 유닛. (큐브맵만 묶는 유닛이라 2D 샘플러와 겹치지 않는다, 재질의 2D 텍스처는 24 까지 쓴다)
pub(crate) const ENVIRONMENT_REFLECTION_TEXTURE_UNIT: u32 = 25;

/// 환경 반사 큐브맵의 샘플러 이름.
pub(crate) const ENVIRONMENT_REFLECTION_SAMPLER_NAME: &str = "environmentReflectionTexture";

/// 블록 버퍼를 쥐는 장면 빛 수의 상한. (넘으면 가장 오래된 것을 지운다)
const BLOCK_BUFFER_MAXIMUM: usize = 16;

/// 환경광 블록과 확산 바탕빛 읽기. (원본 ENVIRONMENT_IRRADIANCE_GLSL, 툰과 Lit 이 같이 쓴다)
/// - environmentOrientation 은 x 가 cos, y 가 sin 이고 월드 방향을 환경 공간으로 돌린다. environmentSettings 는 x 반사의 배(세기 x 노출), y 끝 밉, z 반사 세기다.
macro_rules! environment_irradiance_glsl {
	() => {
		"layout(std140) uniform EnvironmentLight {
	vec4 environmentIrradiance[9];
	vec4 environmentOrientation;
	vec4 environmentSettings;
};
vec3 readEnvironmentDirection(vec3 direction) {
	return vec3(direction.x * environmentOrientation.x - direction.z * environmentOrientation.y, direction.y, direction.x * environmentOrientation.y + direction.z * environmentOrientation.x);
}
vec3 readEnvironmentIrradiance(vec3 normal) {
	vec3 direction = readEnvironmentDirection(normal);
	vec3 irradiance = environmentIrradiance[0].rgb + environmentIrradiance[1].rgb * direction.y + environmentIrradiance[2].rgb * direction.z + environmentIrradiance[3].rgb * direction.x;
	irradiance += environmentIrradiance[4].rgb * (direction.x * direction.y) + environmentIrradiance[5].rgb * (direction.y * direction.z) + environmentIrradiance[6].rgb * (3.0 * direction.z * direction.z - 1.0);
	irradiance += environmentIrradiance[7].rgb * (direction.x * direction.z) + environmentIrradiance[8].rgb * (direction.x * direction.x - direction.y * direction.y);
	return max(irradiance, vec3(0.0));
}
"
	};
}
pub(crate) use environment_irradiance_glsl;

/// 거른 큐브맵 읽기. (거칠기 → 밉은 CubeMapFilter::read_level_roughness 의 거꾸로)
const ENVIRONMENT_REFLECTION_GLSL: &str = "uniform highp samplerCube environmentReflectionTexture;
vec3 readEnvironmentReflection(vec3 direction, float roughness) {
	float blend = clamp((roughness - 0.045) / 0.955, 0.0, 1.0);
	float level = blend * (1.7 - 0.7 * blend) * environmentSettings.y;
	return textureLod(environmentReflectionTexture, readEnvironmentDirection(direction), level).rgb * environmentSettings.x;
}
";

/// 환경 BRDF 와 간접광 합치기. (Lit 모형)
/// - 근사식은 사람 피부 셰이더의 environmentBrdf 와 같은 맞춤(GGX, Smith k = alpha / 2, Schlick, 거칠기 41 x N.V 41 칸의 최소 제곱)이고, 고리와 배열 없이 풀어 적었다. x 는 F0 에 곱할 크기, y 는 치우침이다.
/// - 확산은 금속이 아닌 몫 가운데 반사(여러 번 튕김까지)로 나가지 않은 것이다.
const ENVIRONMENT_INDIRECT_GLSL: &str = "vec2 readEnvironmentBrdf(float roughness, float normalDotView) {
	float r = clamp(roughness, 0.0, 1.0);
	float grazing = 1.0 - normalDotView;
	float grazingSquared = grazing * grazing;
	float fresnelTerm = grazingSquared * grazingSquared * grazing;
	vec2 result = vec2(1.01699, 0.255199) + r * (vec2(-0.462087, -7.48498) + r * (vec2(-4.78649, 49.5645) + r * (vec2(10.9375, -116.779) + r * (vec2(-13.0907, 111.03) + r * vec2(8.23938, -37.5437)))));
	result += normalDotView * (vec2(-0.0482927, -0.647375) + r * (vec2(1.36293, 19.0528) + r * (vec2(8.33234, -127.332) + r * (vec2(-24.4386, 306.515) + r * (vec2(23.2876, -301.688) + r * vec2(-10.5187, 105.404))))));
	result += normalDotView * normalDotView * (vec2(0.0336012, 0.39846) + r * (vec2(-0.970407, -11.7169) + r * (vec2(-3.42552, 78.5122) + r * (vec2(14.9976, -190.809) + r * (vec2(-17.5714, 190.983) + r * vec2(7.66053, -67.8913))))));
	result += fresnelTerm * (vec2(-1.07537, 0.263929) + r * (vec2(2.77434, 20.7049) + r * (vec2(-12.4562, -128.3) + r * (vec2(31.4601, 269.923) + r * (vec2(-31.45, -244.066) + r * vec2(11.1884, 81.3211))))));
	result += fresnelTerm * fresnelTerm * (vec2(0.133159, 0.773071) + r * (vec2(-5.46128, -19.3793) + r * (vec2(30.5112, 86.5221) + r * (vec2(-65.0372, -162.018) + r * (vec2(60.8288, 140.409) + r * vec2(-21.0635, -46.3276))))));
	result += exp(-normalDotView / (0.03 + 0.5 * r * r)) * (vec2(-0.110087, -0.368092) + r * (vec2(3.88285, 1.32691) + r * (vec2(-4.01684, 8.47847) + r * (vec2(-3.5935, -23.211) + r * (vec2(9.59612, 23.5474) + r * vec2(-7.3835, -8.63813))))));
	return max(result, vec2(0.0));
}
Indirect composeEnvironmentIndirect(Surface surface, vec3 irradiance, vec3 radiance, float diffuseVisibility, float specularVisibility) {
	Indirect indirect;
	vec2 brdf = readEnvironmentBrdf(surface.roughness, clamp(dot(surface.normal, surface.viewDirection), 0.0, 1.0));
	float reflectedAmount = min(brdf.x + brdf.y, 1.0);
	vec3 fresnelBase = mix(vec3(0.04) * surface.specularTint, surface.baseColor, surface.metallic);
	vec3 singleScatter = min(fresnelBase * brdf.x + brdf.y, vec3(1.0));
	vec3 averageFresnel = fresnelBase + (vec3(1.0) - fresnelBase) / 21.0;
	vec3 multipleScatter = singleScatter * averageFresnel * (1.0 - reflectedAmount) / (vec3(1.0) - averageFresnel * (1.0 - reflectedAmount));
	vec3 specularShare = singleScatter + multipleScatter;
	indirect.specular = (radiance * singleScatter + irradiance * multipleScatter) * specularVisibility;
	indirect.diffuse = irradiance * ((1.0 - surface.metallic) * (1.0 - clamp(max(specularShare.r, max(specularShare.g, specularShare.b)), 0.0, 1.0)));
	indirect.visibility = diffuseVisibility;
	return indirect;
}
";

//==============================================================================
/// Lit 의 환경 간접광 조각 짓기. (원본 readEnvironmentIndirectGlsl, 환경광 길과 반사를 고른 만큼만 넣는다, surface_light_glsl 뒤에 둔다)
/// - readEnvironmentIndirect(surface, hemisphere, 확산 가림, 반사 가림)를 정의한다. hemisphere 는 하늘과 땅 반구의 바탕빛이고, 환경광 길이 반구일 때만 읽는다.
/// - 반사를 끄면 반사 방향의 확산 빛으로 대신한다. (품질 낮음, 유니티가 반사를 끄면 바탕빛 색 하나로 대신하는 자리)
//==============================================================================
pub(crate) fn read_environment_indirect_glsl(is_harmonics: bool, is_reflection: bool) -> String {
	let irradiance = if is_harmonics { "readEnvironmentIrradiance(surface.normal)" } else { "hemisphere" };
	let radiance = if is_reflection { "readEnvironmentReflection(reflection, surface.roughness)" } else { "readEnvironmentIrradiance(reflection) * environmentSettings.z" };
	format!(
		"{}{}{}Indirect readEnvironmentIndirect(Surface surface, vec3 hemisphere, float diffuseVisibility, float specularVisibility) {{
	vec3 reflection = reflect(-surface.viewDirection, surface.normal);
	return composeEnvironmentIndirect(surface, {}, {}, diffuseVisibility, specularVisibility);
}}
",
		environment_irradiance_glsl!(),
		if is_reflection { ENVIRONMENT_REFLECTION_GLSL } else { "" },
		ENVIRONMENT_INDIRECT_GLSL,
		irradiance,
		radiance
	)
}

//==============================================================================
/// 셰이더 글의 한 자리 바꾸기. (원본 replaceShaderAnchor, 자리가 하나가 아니면 멈춘다, 켠 변형만 부르고 글은 엔진의 상수다)
//==============================================================================
pub(crate) fn replace_shader_anchor(source: &str, anchor: &str, text: &str) -> String {
	assert!(source.matches(anchor).count() == 1, "environment shader has no single anchor: {}", anchor);
	source.replacen(anchor, text, 1)
}

//==============================================================================
/// 장면 빛 하나의 블록 버퍼와 올린 판.
//==============================================================================
struct EnvironmentBlockEntry {
	light_environment_id: u32,
	buffer: GlBuffer,
	environment_version: Option<u64>,
	environment_map_id: u32,
	map_version: u64,
}

//==============================================================================
/// 환경광 블록의 버퍼. (원본 EnvironmentBlockBuffer, 장면 빛마다 버퍼 하나, 값이 바뀌었을 때만 올린다)
/// - 바인딩 자리는 ENVIRONMENT_BLOCK_BINDING 이고 ShaderProgram 이 링크 뒤에 이름으로 묶는다.
//==============================================================================
#[derive(Default)]
pub(crate) struct EnvironmentBlockBuffer {
	/// 오래된 차례의 버퍼.
	entry_list: RefCell<Vec<EnvironmentBlockEntry>>,
	/// 지금 바인딩 자리에 묶은 장면 빛의 번호. (0 이면 모름, forget_binding 이 잊는다)
	bound_light_environment_id: Cell<u32>,
	/// 지금 반사 유닛에 묶은 환경맵의 번호와 판. (None 이면 모름)
	bound_reflection: Cell<Option<(u32, u64)>>,
}

impl EnvironmentBlockBuffer {
	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&self, gl: &GlContext) {
		for entry in self.entry_list.borrow_mut().drain(..) {
			unsafe {
				glstatecache::delete_buffer(gl, entry.buffer);
			}
		}
		self.forget_binding();
	}

	//==============================================================================
	/// 묶음 잊기. (프레임 시작과 단계 콜백 뒤, 다른 코드가 같은 자리에 묶었을 수 있다)
	//==============================================================================
	pub(crate) fn forget_binding(&self) {
		self.bound_light_environment_id.set(0);
		self.bound_reflection.set(None);
	}

	//==============================================================================
	/// 장면 빛의 환경광 블록 묶기. (값이 바뀌었으면 먼저 올린다, is_reflection 이면 반사 큐브맵도 묶는다, 환경맵이 없으면 아무것도 하지 않는다)
	//==============================================================================
	pub(crate) fn bind(&self, gl: &GlContext, light_environment: &LightEnvironment, is_reflection: bool) {
		let Some(environment_map) = light_environment.get_environment_map() else {
			return;
		};
		let light_environment_id = light_environment.get_id();
		let mut entry_list = self.entry_list.borrow_mut();
		let entry_index = match entry_list.iter().position(|entry| entry.light_environment_id == light_environment_id) {
			Some(entry_index) => {
				entry_index
			}
			None => {
				unsafe {
					if entry_list.len() >= BLOCK_BUFFER_MAXIMUM {
						let oldest_entry = entry_list.remove(0);
						glstatecache::delete_buffer(gl, oldest_entry.buffer);
						self.bound_light_environment_id.set(0);
					}
					let Ok(buffer) = glstatecache::create_buffer(gl) else {
						return;
					};
					glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(buffer));
					gl.buffer_data_size(glow::UNIFORM_BUFFER, (ENVIRONMENT_BLOCK_FLOAT_COUNT * 4) as i32, glow::DYNAMIC_DRAW);
					glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
					entry_list.push(EnvironmentBlockEntry { light_environment_id, buffer, environment_version: None, environment_map_id: 0, map_version: 0 });
				}
				entry_list.len() - 1
			}
		};
		let entry = &mut entry_list[entry_index];
		let environment_version = Some(light_environment.get_environment_version());
		if entry.environment_version != environment_version || entry.environment_map_id != environment_map.get_id() || entry.map_version != environment_map.get_version() {
			entry.environment_version = environment_version;
			entry.environment_map_id = environment_map.get_id();
			entry.map_version = environment_map.get_version();
			let exposure = light_environment.get_environment_exposure();
			let rotation = light_environment.get_environment_rotation();
			let mut values = [0f32; ENVIRONMENT_BLOCK_FLOAT_COUNT];
			if let Some(harmonics) = environment_map.get_spherical_harmonics() {
				values[..36].copy_from_slice(&harmonics.read_irradiance_vectors(exposure));
			}
			values[36] = rotation.cos() as f32;
			values[37] = rotation.sin() as f32;
			values[40] = (light_environment.get_reflection_intensity() * exposure) as f32;
			values[41] = (environment_map.get_reflection_level_count() - 1) as f32;
			values[42] = light_environment.get_reflection_intensity() as f32;
			unsafe {
				glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, Some(entry.buffer));
				gl.buffer_sub_data_u8_slice(glow::UNIFORM_BUFFER, 0, float_slice_to_bytes(&values));
				glstatecache::bind_buffer(gl, glow::UNIFORM_BUFFER, None);
			}
		}
		if self.bound_light_environment_id.get() != light_environment_id {
			unsafe {
				gl.bind_buffer_base(glow::UNIFORM_BUFFER, ENVIRONMENT_BLOCK_BINDING, Some(entry.buffer));
			}
			self.bound_light_environment_id.set(light_environment_id);
		}
		let reflection_key = Some((environment_map.get_id(), environment_map.get_version()));
		if is_reflection && self.bound_reflection.get() != reflection_key {
			self.bound_reflection.set(reflection_key);
			unsafe {
				let active_texture = glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
				glstatecache::active_texture(gl, glow::TEXTURE0 + ENVIRONMENT_REFLECTION_TEXTURE_UNIT);
				glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, environment_map.get_reflection_texture());
				glstatecache::active_texture(gl, active_texture);
			}
		}
	}
}
