//==============================================================================
//! 배경 하늘 그리기. (원본 graphics3d/skyrenderer.js, 장면 빛의 환경맵을 화면 뒤에 깐다, ToonRenderer::draw_sky 가 쓴다)
//! - 깊이는 가장 먼 값(1)이고 쓰지 않는다. 그래서 불투명한 것을 다 그린 뒤에 그리면 빈 화소만 칠한다. (유니티 스카이박스와 같은 자리)
//! - 색은 그 렌더러의 내보내기를 따른다. HDR 출력이면 선형 값 그대로(후처리가 톤 매핑), 아니면 화면 색으로 바꾼다. 해 원반의 밝기는 1 을 넘으므로 블룸이 걸린다.
//! - 안개는 걸지 않는다. (안개 색을 지평선 색에 맞추려면 ProceduralSky::read_radiance)
//==============================================================================
use crate::core::colorspace::{add_color_space_define, ColorSpace};
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::GlVertexArray;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::cubemapfilter::equirectangular_glsl;
use crate::graphics3d::environmentlight::ENVIRONMENT_REFLECTION_TEXTURE_UNIT;
use crate::graphics3d::environmentmap::EnvironmentSource;
use crate::graphics3d::lightenvironment::LightEnvironment;
use crate::graphics3d::proceduralsky::procedural_sky_glsl;
use crate::graphics3d::renderer3d::FRAME_BLOCK_BINDING;
use crate::graphics3d::toon::toonrenderer::{COLOR_SPACE_CHUNK, FRAME_BLOCK_CHUNK};

/// 배경의 정점 셰이더. (화면을 덮는 삼각형, 깊이는 가장 먼 값 1, 어트리뷰트 없음)
/// - 보는 방향은 보기 투영 행렬의 줄 셋에서 바로 낸다. 화면 자리 (x, y) 의 광선 d 는 (첫 줄 - x 넷째 줄) . d = 0, (둘째 줄 - y 넷째 줄) . d = 0 이라 두 줄의 외적이다.
///   평행 이동이 들지 않아 카메라가 원점에서 멀어도 떨리지 않고(카메라 상대 렌더링과 같은 화면), 가까운 거리와 먼 거리에도 상관없다. 직교 카메라는 모든 화소가 카메라 방향이다.
const SKY_VERTEX_BODY: &str = "out vec3 skyDirection;
void main() {
	vec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;
	vec3 rowX = vec3(viewProjectionMatrix[0][0], viewProjectionMatrix[1][0], viewProjectionMatrix[2][0]);
	vec3 rowY = vec3(viewProjectionMatrix[0][1], viewProjectionMatrix[1][1], viewProjectionMatrix[2][1]);
	vec3 rowW = vec3(viewProjectionMatrix[0][3], viewProjectionMatrix[1][3], viewProjectionMatrix[2][3]);
	vec3 direction = cross(rowX - position.x * rowW, rowY - position.y * rowW);
	skyDirection = dot(direction, cameraForward) < 0.0 ? -direction : direction;
	gl_Position = vec4(position, 1.0, 1.0);
}
";

/// 배경의 조각 셰이더. (원본 꼴마다 정의 하나, skySettings 는 x 돌림의 cos, y 돌림의 sin, z 노출, w 읽을 밉)
const SKY_FRAGMENT_BODY: &str = concat!("in vec3 skyDirection;
out vec4 fragmentColor;
uniform vec4 skySettings;
#if defined(SKY_EQUIRECTANGULAR)
uniform highp sampler2D skyTexture;
", equirectangular_glsl!(), "vec3 readSky(vec3 direction) {
	return textureLod(skyTexture, readEquirectangularUv(direction), 0.0).rgb;
}
#elif defined(SKY_CUBE)
uniform highp samplerCube skyTexture;
vec3 readSky(vec3 direction) {
	return textureLod(skyTexture, vec3(direction.xy, -direction.z), 0.0).rgb;
}
#elif defined(SKY_FILTERED)
uniform highp samplerCube skyTexture;
vec3 readSky(vec3 direction) {
	return textureLod(skyTexture, direction, skySettings.w).rgb;
}
#else
", procedural_sky_glsl!(), "vec3 readSky(vec3 direction) {
	return readProceduralSky(direction, 1.0);
}
#endif
void main() {
	vec3 direction = normalize(skyDirection);
	direction = vec3(direction.x * skySettings.x - direction.z * skySettings.y, direction.y, direction.x * skySettings.y + direction.z * skySettings.x);
	fragmentColor = vec4(toOutput(readSky(direction) * skySettings.z), 1.0);
}
");

/// 배경의 2D 텍스처 유닛. (정거 원통 그림, 바탕색 텍스처와 같은 유닛이라 다음 그리기가 다시 묶는다)
const SKY_TEXTURE_UNIT: u32 = 4;

//==============================================================================
/// 배경을 그리는 길. (원본은 글로 가른다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkyPath {
	Equirectangular,
	Cube,
	/// 거칠기마다 거른 반사 큐브맵. (흐린 배경)
	Filtered,
	Sky,
}

const SKY_PATH_COUNT: usize = 4;

//==============================================================================
/// 배경 하늘 그리기. (머리말 참고)
//==============================================================================
pub(crate) struct SkyRenderer {
	color_space: ColorSpace,
	vertex_array: GlVertexArray,
	/// SkyPath 차례의 프로그램. (처음 그릴 때 짓는다, 짓지 못하면 한 번 알리고 다시 짓지 않는다)
	program_list: [Option<ShaderProgram>; SKY_PATH_COUNT],
	is_failure_reported: bool,
}

impl SkyRenderer {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(gl: &GlContext, color_space: ColorSpace) -> Result<SkyRenderer, String> {
		// 흐린 배경은 거른 반사 큐브가 지어졌을 때만 그것을 읽고, 아니면 원본을 읽는다.
		crate::core::reachableprogram::note_once(("SkyRenderer", color_space), |programs| {
			for path in [SkyPath::Equirectangular, SkyPath::Cube, SkyPath::Filtered, SkyPath::Sky] {
				let (vertex_shader, fragment_shader) = SkyRenderer::read_program_sources(path, color_space);
				programs.add(&format!("SkyRenderer/{}", path as usize), &vertex_shader, &fragment_shader);
			}
		});
		let vertex_array = gl.create_device_vertex_input(&crate::core::graphicsdevice::VertexInputDescriptor::default())?;
		Ok(SkyRenderer { color_space, vertex_array, program_list: [const { None }; SKY_PATH_COUNT], is_failure_reported: false })
	}

	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&mut self, gl: &GlContext) {
		for program in self.program_list.iter_mut() {
			if let Some(program) = program.take() {
				program.destroy(gl);
			}
		}
		gl.delete_device_vertex_input(self.vertex_array);
	}

	//==============================================================================
	/// 배경 셰이더의 소스. (그리는 길 하나, 정점과 조각)
	//==============================================================================
	pub(crate) fn read_program_sources(path: SkyPath, color_space: ColorSpace) -> (String, String) {
		let define = match path {
			SkyPath::Equirectangular => {
				"#define SKY_EQUIRECTANGULAR\n"
			}
			SkyPath::Cube => {
				"#define SKY_CUBE\n"
			}
			SkyPath::Filtered => {
				"#define SKY_FILTERED\n"
			}
			SkyPath::Sky => {
				""
			}
		};
		let head = format!("#version 300 es\n{}precision highp float;\n{}", define, FRAME_BLOCK_CHUNK);
		(add_color_space_define(&format!("{}{}", head, SKY_VERTEX_BODY), color_space), add_color_space_define(&format!("{}{}{}", head, COLOR_SPACE_CHUNK, SKY_FRAGMENT_BODY), color_space))
	}

	//==============================================================================
	/// 그리기. (프레임 블록을 묶은 뒤, 깊이 시험 LEQUAL 인 프레임의 그리기 상태에서, 그렸으면 true)
	//==============================================================================
	pub(crate) fn draw(&mut self, gl: &GlContext, light_environment: &LightEnvironment) -> bool {
		let Some(environment_map) = light_environment.get_environment_map() else {
			return false;
		};
		let sky_blur = light_environment.get_sky_blur();
		let filtered_texture = environment_map.get_reflection_texture().filter(|_| sky_blur > 0.0);
		let path = match (filtered_texture, environment_map.get_source_kind()) {
			(Some(_), _) => {
				SkyPath::Filtered
			}
			(None, EnvironmentSource::Equirectangular) => {
				SkyPath::Equirectangular
			}
			(None, EnvironmentSource::Cube) => {
				SkyPath::Cube
			}
			(None, EnvironmentSource::Sky) => {
				SkyPath::Sky
			}
		};
		if self.program_list[path as usize].is_none() {
			if self.is_failure_reported {
				return false;
			}
			let (vertex_shader, fragment_shader) = SkyRenderer::read_program_sources(path, self.color_space);
			match ShaderProgram::new(gl, &vertex_shader, &fragment_shader) {
				Ok(program) => {
					gl.set_device_program_uniform_block(program.get_program(), "ToonFrame", FRAME_BLOCK_BINDING);
					self.program_list[path as usize] = Some(program);
				}
				Err(error) => {
					eprintln!("[ToonRenderer] 배경 하늘의 셰이더를 짓지 못했다. {}", error);
					self.is_failure_reported = crate::core::shaderprogram::report_shader_build_failure(gl, "ToonRenderer.sky", &error);
					return false;
				}
			}
		}
		let Some(program) = self.program_list[path as usize].as_ref() else {
			return false;
		};
		program.use_program(gl);
		let rotation = light_environment.get_environment_rotation();
		let level = if path == SkyPath::Filtered { sky_blur * (1.7 - 0.7 * sky_blur) * (environment_map.get_reflection_level_count() - 1) as f64 } else { 0.0 };
		unsafe {
			gl.uniform_4_f32(program.get_uniform_location(gl, "skySettings").as_ref(), rotation.cos() as f32, rotation.sin() as f32, light_environment.get_environment_exposure() as f32, level as f32);
			if path == SkyPath::Sky {
				if let Some(sky) = environment_map.get_sky() {
					gl.uniform_4_f32_slice(program.get_uniform_location(gl, "proceduralSky").as_ref(), &sky.read_uniform_values());
				}
			}
			else {
				let is_plane = path == SkyPath::Equirectangular;
				let unit = if is_plane { SKY_TEXTURE_UNIT } else { ENVIRONMENT_REFLECTION_TEXTURE_UNIT };
				let active_texture = glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
				glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				glstatecache::bind_texture(gl, if is_plane { glow::TEXTURE_2D } else { glow::TEXTURE_CUBE_MAP }, if path == SkyPath::Filtered { filtered_texture } else { environment_map.get_source_texture() });
				gl.uniform_1_i32(program.get_uniform_location(gl, "skyTexture").as_ref(), unit as i32);
				glstatecache::active_texture(gl, active_texture);
			}
			gl.set_device_vertex_input(Some(self.vertex_array));
			let is_cull_face_enabled = glstatecache::is_enabled(gl, glow::CULL_FACE);
			glstatecache::disable(gl, glow::CULL_FACE);
			glstatecache::depth_mask(gl, false);
			glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			glstatecache::depth_mask(gl, true);
			if is_cull_face_enabled {
				glstatecache::enable(gl, glow::CULL_FACE);
			}
		}
		true
	}
}
