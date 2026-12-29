//==============================================================================
//! 큐브맵 그리기와 거르기. (원본 graphics3d/cubemapfilter.js, 정거 원통 그림이나 큐브나 절차 하늘을 큐브의 면에 그리고, 거칠기마다 GGX 로 거른 밉을 짓는다)
//! - 환경맵(EnvironmentMap)과 한 자리에서 찍은 큐브(ReflectionProbeGroup)가 같이 쓴다.
//! - 반사 프로브는 여럿을 2D 배열 텍스처 하나의 층에 모은다. 층마다 거른 큐브를 팔면체 판으로 편다. (draw_octahedral, 샘플러 하나로 프로브 둘을 섞는다, 유니티 URP 의 반사 프로브 아틀라스도 팔면체 판이다)
//! - 거르기는 분할 합의 앞쪽(보는 쪽과 노멀과 반사 방향이 같다고 보고 GGX 로만 모은 빛)이다. 표본마다 확률 밀도에 맞는 밉을 읽어(걸러진 중요도 표본) 표본 128 개로 고르게 낸다.
//!   칼리스 2013 "Real Shading in Unreal Engine 4", 크르지바네크와 콜베르트 2008 "Real-time Shading with Filtered Importance Sampling"
//! - 그리는 함수는 begin_pass 와 end_pass 사이에서만 부른다. 앞의 GL 상태(프레임버퍼, 뷰포트, 프로그램, 정점 배열, 유닛 0 의 묶음, 깊이 시험, 섞기, 면 버리기, 가위, 색 쓰기)를 end_pass 가 돌려놓는다.
//! - 데스크탑 GL 은 큐브맵의 면 사이를 잇는 거르기(TEXTURE_CUBE_MAP_SEAMLESS)가 기본으로 꺼져 있어 지을 때 켠다. (WebGL2 는 늘 켜져 있다)
//==============================================================================
use crate::core::glcontext::{GlContext, ReadSource};
use crate::core::glstatecache;
use crate::core::graphic::{read_framebuffer_binding, read_program_binding, read_texture_binding, read_vertex_array_binding, GlProgram, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::{MipmapFilter, RenderTargetDescriptor, SamplerDescriptor, TextureDescriptor, TextureFormat, TextureRegion, TextureShape, TextureUsage, TextureView, WrapMode};
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::proceduralsky::{procedural_sky_glsl, PROCEDURAL_SKY_VECTOR_COUNT};
use crate::graphics3d::GlFramebuffer;
use std::cell::RefCell;
use std::f64::consts::PI;

/// 텍셀 하나를 거를 때의 표본 수. (방향마다 넓이에 맞는 밉을 읽으므로 적은 표본으로도 고르다, WebGL2 가 보장하는 조각 유니폼 224 칸 안)
const CUBE_MAP_FILTER_SAMPLE_COUNT: usize = 128;

/// 표본의 넓이보다 더 흐린 밉을 읽는 몫. (밉 단위, 크면 매끈하지만 거친 단계의 명암이 줄고 작으면 해 같은 밝은 점이 표본마다 얼룩진다, 정확한 적분과 견줘 고른 값)
const FILTER_LEVEL_BIAS: f64 = 0.5;

/// 거른 큐브의 가장 작은 밉 한 변. (가장 거친 단계도 이만큼은 둔다)
const FILTERED_MINIMUM_SIZE: i32 = 8;

/// 표면 거칠기의 아래 끝. (litshader, meshshaders 의 clamp 와 같은 값, 이보다 매끈한 면은 거르지 않은 밉 0 을 읽는다)
const REFLECTION_MINIMUM_ROUGHNESS: f64 = 0.045;

/// 큐브맵 한 면을 채우는 삼각형. (어트리뷰트 없이, 뷰포트 전체)
const FACE_VERTEXSHADER_SOURCE: &str = "#version 300 es
out vec2 facePosition;
void main() {
	facePosition = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;
	gl_Position = vec4(facePosition, 0.0, 1.0);
}
";

/// 면 안의 자리 → 방향. (OpenGL 큐브맵의 면과 s, t, sphericalharmonics 의 read_cube_face_direction 과 같은 셈)
macro_rules! face_direction_glsl {
	() => {
		"#version 300 es
precision highp float;
precision highp sampler2D;
precision highp samplerCube;
in vec2 facePosition;
uniform int face;
out vec4 fragmentColor;
vec3 readFaceDirection() {
	float s = facePosition.x;
	float t = facePosition.y;
	vec3 direction = vec3(-s, -t, -1.0);
	if (face == 0) {
		direction = vec3(1.0, -t, -s);
	}
	else if (face == 1) {
		direction = vec3(-1.0, -t, s);
	}
	else if (face == 2) {
		direction = vec3(s, 1.0, t);
	}
	else if (face == 3) {
		direction = vec3(s, -1.0, -t);
	}
	else if (face == 4) {
		direction = vec3(s, -t, 1.0);
	}
	return normalize(direction);
}
"
	};
}

/// 정거 원통 그림의 자리. (원본 EQUIRECTANGULAR_GLSL, 그림 가운데가 -z, 오른쪽이 +x, 첫 줄이 +y)
macro_rules! equirectangular_glsl {
	() => {
		"vec2 readEquirectangularUv(vec3 direction) {
	float depth = abs(direction.x) + abs(direction.z) < 0.0000001 ? 1.0 : -direction.z;
	return vec2(0.5 + atan(direction.x, depth) * 0.15915494309, 0.5 - asin(clamp(direction.y, -1.0, 1.0)) * 0.31830988618);
}
"
	};
}
pub(crate) use equirectangular_glsl;

const EQUIRECTANGULAR_FRAGMENTSHADER_SOURCE: &str = concat!(face_direction_glsl!(), "uniform sampler2D sourceTexture;
uniform float sourceLevel;
", equirectangular_glsl!(), "void main() {
	fragmentColor = vec4(min(textureLod(sourceTexture, readEquirectangularUv(readFaceDirection()), sourceLevel).rgb, vec3(65000.0)), 1.0);
}
");

const CUBE_FRAGMENTSHADER_SOURCE: &str = concat!(face_direction_glsl!(), "uniform samplerCube sourceTexture;
uniform float sourceLevel;
uniform float sourceDepthScale;
void main() {
	vec3 direction = readFaceDirection();
	fragmentColor = vec4(textureLod(sourceTexture, vec3(direction.xy, direction.z * sourceDepthScale), sourceLevel).rgb, 1.0);
}
");

const SKY_FRAGMENTSHADER_SOURCE: &str = concat!(face_direction_glsl!(), procedural_sky_glsl!(), "void main() {
	fragmentColor = vec4(readProceduralSky(readFaceDirection(), 0.0), 1.0);
}
");

/// GGX 거르기. (표본 방향과 밉은 CPU 가 한 번 셈해 넘긴다, filterSamples 의 xyz 는 노멀이 +z 인 틀의 빛 방향, w 는 읽을 밉)
macro_rules! filter_body_glsl {
	() => {
		"uniform samplerCube sourceTexture;
uniform vec4 filterSamples[128];
uniform int filterSampleCount;
void main() {
	vec3 normal = readFaceDirection();
	vec3 up = abs(normal.z) < 0.999 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0);
	vec3 tangent = normalize(cross(up, normal));
	vec3 bitangent = cross(normal, tangent);
	vec3 colorSum = vec3(0.0);
	float weightSum = 0.0;
	for (int index = 0; index < filterSampleCount; ++index) {
		vec4 filterSample = filterSamples[index];
		vec3 direction = tangent * filterSample.x + bitangent * filterSample.y + normal * filterSample.z;
		colorSum += textureLod(sourceTexture, direction, filterSample.w).rgb * filterSample.z;
		weightSum += filterSample.z;
	}
	fragmentColor = vec4(colorSum / weightSum, 1.0);
}
"
	};
}
const FILTER_FRAGMENTSHADER_SOURCE: &str = concat!(face_direction_glsl!(), filter_body_glsl!());

/// 팔면체 판의 자리 → 방향. (원본 OCTAHEDRAL_DIRECTION_GLSL, 둘레의 한 텍셀은 판을 넘어 접힌 자리의 방향이라 쌍선형이 이음매 없이 이어진다, 위(+y)가 판의 가운데다)
macro_rules! octahedral_direction_glsl {
	() => {
		"#version 300 es
precision highp float;
precision highp samplerCube;
in vec2 facePosition;
uniform float octahedralSize;
out vec4 fragmentColor;
vec3 readFaceDirection() {
	vec2 position = facePosition * octahedralSize / (octahedralSize - 2.0);
	if (abs(position.x) > 1.0) {
		position = vec2(sign(position.x) * 2.0 - position.x, -position.y);
	}
	if (abs(position.y) > 1.0) {
		position = vec2(-position.x, sign(position.y) * 2.0 - position.y);
	}
	vec3 direction = vec3(position.x, 1.0 - abs(position.x) - abs(position.y), position.y);
	if (direction.y < 0.0) {
		direction.xz = (1.0 - abs(direction.zx)) * vec2(direction.x >= 0.0 ? 1.0 : -1.0, direction.z >= 0.0 ? 1.0 : -1.0);
	}
	return normalize(direction);
}
"
	};
}
const OCTAHEDRAL_COPY_FRAGMENTSHADER_SOURCE: &str = concat!(octahedral_direction_glsl!(), "uniform samplerCube sourceTexture;
void main() {
	fragmentColor = vec4(textureLod(sourceTexture, readFaceDirection(), 0.0).rgb, 1.0);
}
");
const OCTAHEDRAL_FILTER_FRAGMENTSHADER_SOURCE: &str = concat!(octahedral_direction_glsl!(), filter_body_glsl!());

/// 그리는 프로그램. (원본은 이름으로 가른다)
#[derive(Clone, Copy, Debug)]
enum FilterProgram {
	Equirectangular,
	Cube,
	Sky,
	Filter,
	OctahedralCopy,
	OctahedralFilter,
}

const FILTER_PROGRAM_COUNT: usize = 6;

impl FilterProgram {
	/// 모든 프로그램. (칸의 차례)
	const ALL: [FilterProgram; FILTER_PROGRAM_COUNT] = [FilterProgram::Equirectangular, FilterProgram::Cube, FilterProgram::Sky, FilterProgram::Filter, FilterProgram::OctahedralCopy, FilterProgram::OctahedralFilter];

	//==============================================================================
	/// 조각 셰이더의 글. (정점은 모두 FACE_VERTEXSHADER_SOURCE 다)
	//==============================================================================
	fn read_fragment_source(self) -> &'static str {
		match self {
			FilterProgram::Equirectangular => {
				EQUIRECTANGULAR_FRAGMENTSHADER_SOURCE
			}
			FilterProgram::Cube => {
				CUBE_FRAGMENTSHADER_SOURCE
			}
			FilterProgram::Sky => {
				SKY_FRAGMENTSHADER_SOURCE
			}
			FilterProgram::Filter => {
				FILTER_FRAGMENTSHADER_SOURCE
			}
			FilterProgram::OctahedralCopy => {
				OCTAHEDRAL_COPY_FRAGMENTSHADER_SOURCE
			}
			FilterProgram::OctahedralFilter => {
				OCTAHEDRAL_FILTER_FRAGMENTSHADER_SOURCE
			}
		}
	}
}

//==============================================================================
/// 그릴 곳. (큐브의 밉 하나의 면 하나, size 는 밉 0 의 한 변)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct CubeFaceTarget {
	pub(crate) texture: GlTexture,
	pub(crate) size: i32,
	pub(crate) level: i32,
	pub(crate) face: u32,
}

//==============================================================================
/// 그릴 곳. (팔면체 배열 텍스처의 밉 하나의 층 하나, size 는 밉 0 의 한 변)
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct OctahedralTarget {
	pub(crate) texture: GlTexture,
	pub(crate) size: i32,
	pub(crate) level: i32,
	pub(crate) layer: i32,
}

//==============================================================================
/// begin_pass 가 적어 둔 상태.
//==============================================================================
struct CubePassState {
	framebuffer: Option<GlFramebuffer>,
	viewport: [i32; 4],
	program: Option<GlProgram>,
	vertex_array: Option<GlVertexArray>,
	active_texture: u32,
	texture: Option<GlTexture>,
	color_mask: [bool; 4],
	enabled_capability_list: Vec<u32>,
}

//==============================================================================
/// 큐브맵 그리기와 거르기. (머리말 참고)
//==============================================================================
pub(crate) struct CubeMapFilter {
	framebuffer: GlFramebuffer,
	vertex_array: GlVertexArray,
	/// FilterProgram 차례의 프로그램. (처음 쓸 때 짓는다)
	program_list: RefCell<[Option<ShaderProgram>; FILTER_PROGRAM_COUNT]>,
	saved_state: RefCell<Option<CubePassState>>,
}

impl CubeMapFilter {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new(gl: &GlContext) -> Result<CubeMapFilter, String> {
		// 반사 큐브와 프로브는 반사를 켠 품질에서만 거른다. (EnvironmentReflection)
		crate::core::reachableprogram::note_once("CubeMapFilter", |programs| {
			for filter_program in FilterProgram::ALL {
				programs.add(&format!("CubeMapFilter/{:?}", filter_program), FACE_VERTEXSHADER_SOURCE, filter_program.read_fragment_source());
			}
		});
		// 그릴 면은 그리기마다 붙인다.
		let framebuffer = gl.create_device_render_target(&RenderTargetDescriptor { label: "CubeMapFilter", colors: &[None], depth_stencil: None, resolve_source: None })?;
		let vertex_array = gl.create_device_vertex_input(&crate::core::graphicsdevice::VertexInputDescriptor::default())?;
		#[cfg(not(target_arch = "wasm32"))]
		unsafe {
			glstatecache::enable(gl, glow::TEXTURE_CUBE_MAP_SEAMLESS);
		}
		Ok(CubeMapFilter { framebuffer, vertex_array, program_list: RefCell::new([const { None }; FILTER_PROGRAM_COUNT]), saved_state: RefCell::new(None) })
	}

	//==============================================================================
	/// 지우기.
	//==============================================================================
	pub(crate) fn destroy(&self, gl: &GlContext) {
		for program in self.program_list.borrow_mut().iter_mut() {
			if let Some(program) = program.take() {
				program.destroy(gl);
			}
		}
		gl.delete_device_render_target(self.framebuffer);
		gl.delete_device_vertex_input(self.vertex_array);
	}

	//==============================================================================
	/// 거른 큐브의 밉 수. (한 변이 8 이 될 때까지)
	//==============================================================================
	pub(crate) fn read_filtered_level_count(size: i32) -> i32 {
		((size as f64 / FILTERED_MINIMUM_SIZE as f64).log2().round() as i32 + 1).max(1)
	}

	//==============================================================================
	/// 밉이 담는 거칠기. (0.045 ~ 1, 셰이더 readEnvironmentReflection 이 거칠기로 밉을 고르는 셈의 거꾸로)
	/// - 밉 자리는 거칠기 r 의 몫 b = (r - 0.045) / 0.955 에서 b x (1.7 - 0.7 b) x 끝 밉이다. (유니티 perceptualRoughnessToMipmapLevel 의 꼴, 매끈한 쪽에 밉을 더 준다)
	//==============================================================================
	pub(crate) fn read_level_roughness(level: i32, level_count: i32) -> f64 {
		let position = if level_count > 1 { level as f64 / (level_count - 1) as f64 } else { 0.0 };
		let blend = (1.7 - (2.89 - 2.8 * position).max(0.0).sqrt()) / 1.4;
		REFLECTION_MINIMUM_ROUGHNESS + (1.0 - REFLECTION_MINIMUM_ROUGHNESS) * blend
	}

	//==============================================================================
	/// 거르기 표본 짓기. (해머슬리 점의 GGX 반각 벡터로 비춘 방향과 확률 밀도에 맞는 원본 밉, 표본마다 [x, y, z, 밉], 노멀 아래로 비춘 것은 뺀다)
	//==============================================================================
	pub(crate) fn create_filter_samples(roughness: f64, source_size: i32) -> Vec<f32> {
		let alpha = roughness * roughness;
		let alpha_squared = alpha * alpha;
		let texel_solid_angle = 4.0 * PI / (6.0 * source_size as f64 * source_size as f64);
		let mut sample_list = Vec::with_capacity(CUBE_MAP_FILTER_SAMPLE_COUNT * 4);
		for index in 0..CUBE_MAP_FILTER_SAMPLE_COUNT {
			let first = (index as f64 + 0.5) / CUBE_MAP_FILTER_SAMPLE_COUNT as f64;
			// 반 데르 코르풋 수열. (비트를 뒤집은 소수)
			let second = (index as u32).reverse_bits() as f64 / 4294967296.0;
			let cosine_squared = (1.0 - first) / (1.0 + (alpha_squared - 1.0) * first);
			let cosine = cosine_squared.sqrt();
			let sine = (1.0 - cosine_squared).max(0.0).sqrt();
			let light_cosine = 2.0 * cosine_squared - 1.0;
			if light_cosine <= 0.0 {
				continue;
			}
			let azimuth = 2.0 * PI * second;
			let denominator = cosine_squared * (alpha_squared - 1.0) + 1.0;
			let density = alpha_squared / (PI * denominator * denominator) / 4.0;
			let sample_solid_angle = 1.0 / (CUBE_MAP_FILTER_SAMPLE_COUNT as f64 * density);
			let level = (0.5 * (sample_solid_angle / texel_solid_angle).log2() + FILTER_LEVEL_BIAS).max(0.0);
			sample_list.extend([(2.0 * cosine * sine * azimuth.cos()) as f32, (2.0 * cosine * sine * azimuth.sin()) as f32, light_cosine as f32, level as f32]);
		}
		sample_list
	}

	//==============================================================================
	/// 빈 큐브 텍스처 짓기. (밉까지 자리를 잡고 쌍선형과 밉 사이 섞기, 가장자리 막기, is_float 면 RGBA16F, 아니면 SRGB8_ALPHA8)
	//==============================================================================
	pub(crate) fn create_cube_texture(gl: &GlContext, size: i32, level_count: i32, is_float: bool) -> Result<GlTexture, String> {
		create_filtered_texture(gl, "FilteredCube", TextureShape::Cube, size, level_count, is_float, MipmapFilter::Linear)
	}

	//==============================================================================
	/// 그리기 묶음 시작. (앞의 GL 상태를 적고 큐브 면을 그릴 상태로 바꾼다)
	//==============================================================================
	pub(crate) fn begin_pass(&self, gl: &GlContext) {
		unsafe {
			let mut viewport = [0; 4];
			glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			let framebuffer = read_framebuffer_binding(gl);
			let program = read_program_binding(gl);
			let vertex_array = read_vertex_array_binding(gl);
			let active_texture = glstatecache::get_parameter_i32(gl, glow::ACTIVE_TEXTURE) as u32;
			glstatecache::active_texture(gl, glow::TEXTURE0);
			let texture = read_texture_binding(gl);
			let color_mask = glstatecache::get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK);
			let enabled_capability_list: Vec<u32> = [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE, glow::SCISSOR_TEST].into_iter().filter(|capability| glstatecache::is_enabled(gl, *capability)).collect();
			for capability in enabled_capability_list.iter() {
				glstatecache::disable(gl, *capability);
			}
			glstatecache::color_mask(gl, true, true, true, true);
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.set_device_vertex_input(Some(self.vertex_array));
			*self.saved_state.borrow_mut() = Some(CubePassState { framebuffer, viewport, program, vertex_array, active_texture, texture, color_mask, enabled_capability_list });
		}
	}

	//==============================================================================
	/// 그리기 묶음 끝. (적어 둔 상태로 돌린다, 유닛 0 의 큐브맵 자리는 비운다)
	//==============================================================================
	pub(crate) fn end_pass(&self, gl: &GlContext) {
		let Some(saved_state) = self.saved_state.borrow_mut().take() else {
			return;
		};
		unsafe {
			gl.set_device_render_target_view(self.framebuffer, 0, None);
			glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, saved_state.framebuffer);
			glstatecache::viewport(gl, saved_state.viewport[0], saved_state.viewport[1], saved_state.viewport[2], saved_state.viewport[3]);
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, None);
			glstatecache::bind_texture(gl, glow::TEXTURE_2D, saved_state.texture);
			glstatecache::active_texture(gl, saved_state.active_texture);
			glstatecache::use_program(gl, saved_state.program);
			gl.set_device_vertex_input(saved_state.vertex_array);
			glstatecache::color_mask(gl, saved_state.color_mask[0], saved_state.color_mask[1], saved_state.color_mask[2], saved_state.color_mask[3]);
			for capability in saved_state.enabled_capability_list {
				glstatecache::enable(gl, capability);
			}
		}
	}

	//==============================================================================
	/// 큐브의 면 하나 그리기. (프로그램을 처음 부를 때 짓고, 유니폼을 정한 뒤 삼각형 하나)
	//==============================================================================
	fn draw_face(&self, gl: &GlContext, filter_program: FilterProgram, target: &CubeFaceTarget, write_uniforms: impl FnOnce(&ShaderProgram)) -> Result<(), String> {
		self.use_filter_program(gl, filter_program, |program| {
			write_uniforms(program);
			let size = (target.size >> target.level).max(1);
			self.attach_view(gl, target.texture, target.level, target.face);
			unsafe {
				glstatecache::viewport(gl, 0, 0, size, size);
				gl.uniform_1_i32(program.get_uniform_location(gl, "face").as_ref(), target.face as i32);
				glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			}
		})
	}

	//==============================================================================
	/// 그리거나 읽을 텍스처의 한 장 붙이기. (begin_pass 와 end_pass 사이에서, layer 는 큐브의 면이나 배열의 층)
	//==============================================================================
	pub(crate) fn attach_view(&self, gl: &GlContext, texture: GlTexture, level: i32, layer: u32) {
		gl.set_device_render_target_view(self.framebuffer, 0, Some(&TextureView { texture, level: level as u32, layer }));
	}

	//==============================================================================
	/// 붙인 장의 왼쪽 아래 정사각형을 텍스처의 한 장으로 옮기기. (attach_view 뒤에, 텍스처는 묶은 채 둔다)
	//==============================================================================
	pub(crate) fn copy_view(&self, gl: &GlContext, texture: GlTexture, level: i32, layer: u32, size: i32) {
		gl.copy_device_target_to_texture(ReadSource::Target(Some(self.framebuffer)), [0, 0], texture, &TextureRegion { level: level as u32, layer, origin: [0, 0], size: [size as u32, size as u32] });
	}

	//==============================================================================
	/// 프로그램 꺼내 쓰기. (처음 부를 때 짓는다, 쓴 뒤 draw 로 유니폼과 그리기를 한다)
	//==============================================================================
	fn use_filter_program(&self, gl: &GlContext, filter_program: FilterProgram, draw: impl FnOnce(&ShaderProgram)) -> Result<(), String> {
		let mut program_list = self.program_list.borrow_mut();
		let slot = &mut program_list[filter_program as usize];
		if slot.is_none() {
			*slot = Some(ShaderProgram::create_named(gl, &format!("CubeMapFilter/{:?}", filter_program), FACE_VERTEXSHADER_SOURCE, filter_program.read_fragment_source(), &[], false)?);
		}
		let Some(program) = slot.as_ref() else {
			return Err(String::from("CubeMapFilter: 프로그램이 없다."));
		};
		program.use_program(gl);
		draw(program);
		Ok(())
	}

	//==============================================================================
	/// 빈 팔면체 배열 텍스처 짓기. (원본 createOctahedralTexture, 층마다 거른 큐브 하나, 밉 하나 안은 쌍선형이고 밉 사이는 셰이더가 섞는다, 둘레의 한 텍셀 몫이 밉마다 다르다)
	//==============================================================================
	pub(crate) fn create_octahedral_texture(gl: &GlContext, size: i32, level_count: i32, layer_count: i32, is_float: bool) -> Result<GlTexture, String> {
		let texture = create_filtered_texture(gl, "OctahedralArray", TextureShape::Array(layer_count as u32), size, level_count, is_float, MipmapFilter::Nearest)?;
		unsafe {
			glstatecache::bind_texture(gl, glow::TEXTURE_2D_ARRAY, None);
		}
		Ok(texture)
	}

	//==============================================================================
	/// 거른 큐브를 팔면체 층에 그리기. (원본 drawOctahedral, 밉 하나에 한 번, filter_samples 가 None 이면 거르지 않고 옮긴다)
	//==============================================================================
	pub(crate) fn draw_octahedral(&self, gl: &GlContext, source_texture: GlTexture, filter_samples: Option<&[f32]>, target: &OctahedralTarget) -> Result<(), String> {
		let filter_program = if filter_samples.is_some() { FilterProgram::OctahedralFilter } else { FilterProgram::OctahedralCopy };
		self.use_filter_program(gl, filter_program, |program| {
			let size = (target.size >> target.level).max(1);
			unsafe {
				glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, Some(source_texture));
				gl.uniform_1_i32(program.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
				gl.uniform_1_f32(program.get_uniform_location(gl, "octahedralSize").as_ref(), size as f32);
				if let Some(filter_samples) = filter_samples {
					gl.uniform_4_f32_slice(program.get_uniform_location(gl, "filterSamples").as_ref(), filter_samples);
					gl.uniform_1_i32(program.get_uniform_location(gl, "filterSampleCount").as_ref(), (filter_samples.len() / 4) as i32);
				}
				self.attach_view(gl, target.texture, target.level, target.layer as u32);
				glstatecache::viewport(gl, 0, 0, size, size);
				glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, 3);
			}
		})
	}

	//==============================================================================
	/// 정거 원통 그림을 면 하나에 그리기. (선형으로 읽히는 2D 텍스처의 밉 source_level)
	//==============================================================================
	pub(crate) fn draw_equirectangular(&self, gl: &GlContext, source_texture: GlTexture, source_level: f64, target: &CubeFaceTarget) -> Result<(), String> {
		self.draw_face(gl, FilterProgram::Equirectangular, target, |program| unsafe {
			glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(source_texture));
			gl.uniform_1_i32(program.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
			gl.uniform_1_f32(program.get_uniform_location(gl, "sourceLevel").as_ref(), source_level as f32);
		})
	}

	//==============================================================================
	/// 큐브를 면 하나에 옮겨 그리기. (is_depth_flipped 면 원본의 z 를 뒤집어 읽는다, 안에서 본 여섯 장으로 지은 큐브, 앞 장이 -z 를 본다)
	//==============================================================================
	pub(crate) fn draw_cube(&self, gl: &GlContext, source_texture: GlTexture, source_level: f64, is_depth_flipped: bool, target: &CubeFaceTarget) -> Result<(), String> {
		self.draw_face(gl, FilterProgram::Cube, target, |program| unsafe {
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, Some(source_texture));
			gl.uniform_1_i32(program.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
			gl.uniform_1_f32(program.get_uniform_location(gl, "sourceLevel").as_ref(), source_level as f32);
			gl.uniform_1_f32(program.get_uniform_location(gl, "sourceDepthScale").as_ref(), if is_depth_flipped { -1.0 } else { 1.0 });
		})
	}

	//==============================================================================
	/// 절차 하늘을 면 하나에 그리기. (해 원반은 뺀다)
	//==============================================================================
	pub(crate) fn draw_sky(&self, gl: &GlContext, sky_values: &[f32; PROCEDURAL_SKY_VECTOR_COUNT * 4], target: &CubeFaceTarget) -> Result<(), String> {
		self.draw_face(gl, FilterProgram::Sky, target, |program| unsafe {
			gl.uniform_4_f32_slice(program.get_uniform_location(gl, "proceduralSky").as_ref(), sky_values);
		})
	}

	//==============================================================================
	/// GGX 로 거른 면 하나 그리기. (밉이 끝까지 있는 큐브를 create_filter_samples 의 표본으로)
	//==============================================================================
	pub(crate) fn draw_filtered(&self, gl: &GlContext, source_texture: GlTexture, filter_samples: &[f32], target: &CubeFaceTarget) -> Result<(), String> {
		self.draw_face(gl, FilterProgram::Filter, target, |program| unsafe {
			glstatecache::bind_texture(gl, glow::TEXTURE_CUBE_MAP, Some(source_texture));
			gl.uniform_1_i32(program.get_uniform_location(gl, "sourceTexture").as_ref(), 0);
			gl.uniform_4_f32_slice(program.get_uniform_location(gl, "filterSamples").as_ref(), filter_samples);
			gl.uniform_1_i32(program.get_uniform_location(gl, "filterSampleCount").as_ref(), (filter_samples.len() / 4) as i32);
		})
	}

	//==============================================================================
	/// 큐브의 여섯 면 읽기. (begin_pass 와 end_pass 사이에서, GPU 를 기다린다, 환경광 투영에 쓰는 작은 큐브만, 면마다 선형 RGBA, is_float 가 거짓이면 sRGB 를 풀어 돌려준다)
	//==============================================================================
	pub(crate) fn read_faces(&self, gl: &GlContext, texture: GlTexture, size: i32, level: i32, is_float: bool) -> Vec<Vec<f32>> {
		let value_count = (size * size * 4) as usize;
		(0..6)
			.map(|face| {
				self.attach_view(gl, texture, level, face);
				let (format, value_byte_count) = if is_float { (TextureFormat::Rgba32Float, 4) } else { (TextureFormat::Rgba8Unorm, 1) };
				let mut bytes = vec![0u8; value_count * value_byte_count];
				if let Err(error) = gl.read_device_target(ReadSource::Target(Some(self.framebuffer)), 0, [0, 0, size, size], format, &mut bytes) {
					eprintln!("CubeMapFilter: 큐브의 면을 읽지 못했다. {}", error);
				}
				if is_float {
					return bytes.chunks_exact(4).map(|value| f32::from_ne_bytes([value[0], value[1], value[2], value[3]])).collect();
				}
				bytes
					.iter()
					.map(|byte| {
						let value = *byte as f64 / 255.0;
						(if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }) as f32
					})
					.collect()
			})
			.collect()
	}
}

//==============================================================================
/// 거른 반사를 담을 빈 텍스처 짓기. (큐브나 층마다 팔면체 판, 모든 밉의 자리를 잡는다, 가장자리를 막고 쌍선형으로 읽는다, is_float 면 RGBA16F, 아니면 SRGB8_ALPHA8, 묶은 채 둔다)
//==============================================================================
fn create_filtered_texture(gl: &GlContext, label: &str, shape: TextureShape, size: i32, level_count: i32, is_float: bool, mipmap: MipmapFilter) -> Result<GlTexture, String> {
	let format = if is_float { TextureFormat::Rgba16Float } else { TextureFormat::Rgba8UnormSrgb };
	// 깊이 방향 감싸기는 GL 의 처음 값 그대로다. (큐브의 면 사이는 이어 거른다)
	let sampler = SamplerDescriptor { wrap: [WrapMode::ClampToEdge, WrapMode::ClampToEdge, WrapMode::Repeat], level_range: [0, (level_count - 1) as u8], ..SamplerDescriptor::new(true, mipmap, WrapMode::ClampToEdge) };
	gl.create_device_texture(&TextureDescriptor {
		shape,
		level_count: level_count as u32,
		// 큐브는 거를 원본으로도 짓는다. (0 단계에 그리고 밉을 짓는다)
		usage: TextureUsage { is_sampled: true, is_render_target: true, is_copied: false, is_mipmap_generated: shape == TextureShape::Cube },
		..TextureDescriptor::new_plane(label, format, [size as u32, size as u32], sampler)
	})
}
