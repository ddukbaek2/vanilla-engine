//==============================================================================
//! 인체 피부 렌더러. (원본 graphics3d/humanskinrenderer.js)
//! - SkinnedModelRenderer 의 스키닝/모프 버텍스 경로 위에 피부 / 눈 / 머리카락 셰이딩 템플릿을 세운다.
//! - 셈은 SkinMaterial 과 같은 셰이더 조각(skinshader.rs)이다. 이 렌더러는 방향광 셋과 절차 스튜디오 반사를 넣어 스킨 모형 꼴 "vanilla/skin" 으로 그리는 겉이다.
//!   장면의 다른 재질과 같은 빛, 그림자, 환경, 프로브, 안개, 후처리를 받으려면 SkinMaterial 을 DrawQueue3D::add_skinned_model 로 그린다.
//! - 부위마다 켠 셈만 든 프로그램으로 그린다. (처음 그릴 때 짓는다, prewarm 이 등록한 부위의 것까지 앞당긴다)
//! - 피부, 눈, 머리카락의 값은 이 렌더러가 든 값이 모든 머티리얼에 걸린다. 머티리얼이 SkinMaterial(get_lit_material)이면 부위와 값을 그 재질에서 읽는다. (머리카락 흔들림만 이 렌더러의 것)
//! - 선형 HDR 로 조도 / 알베도 / 스펙큘러 / 노멀을 MRT 로 나눠 출력하고, 합성은 SubsurfaceScatteringEffect 이후 호출자가 한다.
//! - 머티리얼마다 셰이딩 모드를 등록한다(set_material_shading). 불투명 패스(draw)는 피부 / 눈 / 머리카락 컷아웃,
//!   블렌드 패스(draw_blended)는 머리카락 프린지 / 차폐 / 유체를 그린다. (호출자가 블렌드 상태를 잡는다)
//! - 환경 상태: 조명 3개(0번 = 키 라이트, 섀도우 수신), 3색 반구 앰비언트, 노멀, 디테일, 러프니스, 스펙큘러, 주름, 마이크로, 눈, 머리카락 파라미터.
//! - 캐릭터 그림자 칸(set_shadow, set_receives_character_shadow), 그림자 꿰뚫음(LitMaterial::set_shadow_extinction), 재질의 스텐실과 깊이 비교와 깊이 쓰기와 그리기 차례 값은 SkinnedModelRenderer 와 같다.
//!   그리기 차례 값은 패스 안의 차례다. (정하지 않은 것은 불투명 패스 2000, 컷아웃과 머리카락 2450, 블렌드 패스 3000)
//! - 텍스처 유닛: 0 = base_color, 1 = 섀도우 맵, 2 ~ 8 = 머티리얼 슬롯, 9 ~ 14 = 피부 추가 슬롯, 15 = 모프 타깃 텍스처.
//! - 원본과 다른 것:
//!   - 원본은 SkinnedModelRenderer 를 상속한다. 러스트 판은 SkinnedModelRenderer 를 품고 Deref / DerefMut 로 기반 함수
//!     (draw_wireframe, apply_morph_uniforms, set_sun_direction, get_shader_program ...)를 그대로 부르게 한다.
//!     원본이 다시 정의한 draw / draw_depth / set_shadow_map / set_shadow_strength 는 이 타입의 함수가 먼저 불린다.
//!     SkinnedModel::load_from_bytes(gl, bytes, &human_skin_renderer) 처럼 기반 렌더러 자리에 그대로 넘길 수 있다. (Deref 강제 변환)
//!   - 그리기 함수는 기반 렌더러처럼 gl 과 &mut SkinnedModel 을 받고, 바뀐 모프 타깃 업로드를 먼저 한다.
//!   - 머티리얼 셰이딩 모드 표는 원본 `Map<LitMaterial, number>` 처럼 머티리얼 인스턴스(Rc 포인터)를 열쇠로 든다.
//!   - set_ambient_colors / set_hair_parameters 는 원본 배열 대신 고정 길이 배열을 받는다. set_shadow_sample_count 는 정수를 받아
//!     원본의 Math.floor 없이 1 ~ 24 로 자른다.
//!   - set_shadow_map 은 기반 렌더러처럼 행렬 16개를 복사해 둔다. 생성은 셰이더 컴파일 실패를 오류(Result)로 돌려준다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::litmaterial::{LitMaterial, TEXTURE_UNIT_BASECOLOR};
use crate::graphics3d::skinnedmodel::{Drawable, SkinnedModel};
use crate::graphics3d::skinmaterial::{SkinMaterial, SkinMaterialOptions};
use crate::graphics3d::skinnedmodelrenderer::{SkinnedModelRenderer, SKINNED_RENDER_QUEUE_ALPHA_TEST, SKINNED_RENDER_QUEUE_OPAQUE, SKINNED_RENDER_QUEUE_TRANSPARENT};
use crate::graphics3d::shader::{ShaderPass, ShaderProgramRequest};
use crate::graphics3d::shaderprogramcache::{ShaderProgramKey, ShaderProgramPrewarmSource};
use crate::core::gluniform::GlUniformF64;
use crate::core::qualitysettings::QualityItem;
use crate::graphics3d::shadowmap::DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS;
use crate::graphics3d::skinshader::{is_skin_hair_shading, is_skin_overlay_shading, read_skin_shader, read_skin_shading_mask, SKIN_SHADOW_SAMPLE_COUNT};
use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

// 부위와 텍스처 유닛의 이름과 셰이더 소스. (옛 자리에서도 같은 값)
pub use crate::graphics3d::skinshader::{create_cutout_depth_vertex_shader_source, create_skin_vertex_shader_source, SKIN_FRAGMENTSHADER_SOURCE, SKIN_SHADING_EYE, SKIN_SHADING_FACIALHAIR, SKIN_SHADING_FLUID, SKIN_SHADING_HAIR, SKIN_SHADING_OCCLUSION, SKIN_SHADING_SKIN, SKIN_TEXTURE_UNIT_AUXILIARY, SKIN_TEXTURE_UNIT_DETAILHEIGHT, SKIN_TEXTURE_UNIT_LAYERCOLOR, SKIN_TEXTURE_UNIT_LAYERNORMAL, SKIN_TEXTURE_UNIT_MASKATLAS, SKIN_TEXTURE_UNIT_MICRO, WRINKLE_CHANNEL_COUNT};

//==============================================================================
/// 인체 피부 렌더러.
/// - 출력은 MRT 넷이다. (0 확산 조도 + 산란 마스크, 1 선형 알베도 + 커버리지, 2 스펙큘러, 3 월드 노멀)
///
/// # 예제
/// 머티리얼 이름으로 셰이딩 모드를 고르고 MRT 판에 불투명, 블렌드 두 패스로 그리기
/// ```rust,no_run
/// use vanilla::{HumanSkinRenderer, Matrix4, RenderTarget, RenderTargetOptions, SkinnedModel, Vector3, SKIN_SHADING_EYE, SKIN_SHADING_HAIR};
///
/// fn create_head(gl: &vanilla::GlContext, glb_bytes: &[u8]) -> Result<(HumanSkinRenderer, SkinnedModel, RenderTarget), String> {
/// 	let mut human_skin_renderer = HumanSkinRenderer::new(gl)?;
/// 	let mut skinned_model = SkinnedModel::load_from_bytes(gl, glb_bytes, &human_skin_renderer)?;
/// 	for drawable in skinned_model.get_drawable_list() {
/// 		if drawable.material_name.contains("eyeball") {
/// 			human_skin_renderer.set_material_shading(&drawable.material, SKIN_SHADING_EYE);
/// 		}
/// 		else if drawable.material_name.contains("hair") {
/// 			human_skin_renderer.set_material_shading(&drawable.material, SKIN_SHADING_HAIR);
/// 		}
/// 	}
/// 	skinned_model.update(0.0);
/// 	let options = RenderTargetOptions { color_attachment_count: 4, use_float_color: true, use_depth_texture: true, ..RenderTargetOptions::default() };
/// 	let scene_render_target = RenderTarget::new(gl, 1280, 720, true, Some(options))?;
/// 	Ok((human_skin_renderer, skinned_model, scene_render_target))
/// }
///
/// fn render_head(gl: &vanilla::GlContext, human_skin_renderer: &HumanSkinRenderer, skinned_model: &mut SkinnedModel, scene_render_target: &RenderTarget) {
/// 	let aspect_ratio = scene_render_target.get_width() as f64 / scene_render_target.get_height() as f64;
/// 	let camera_position = Vector3::create(0.0, 1.6, 0.6);
/// 	let view_matrix = Matrix4::create_look_at(camera_position, Vector3::create(0.0, 1.6, 0.0), Vector3::up());
/// 	let mut view_projection_matrix = Matrix4::create_perspective(0.5, aspect_ratio, 0.05, 10.0);
/// 	view_projection_matrix.multiply(&view_matrix);
/// 	let model_matrix = Matrix4::create_identity();
///
/// 	scene_render_target.bind(gl);
/// 	unsafe {
/// 		gl.clear_color(0.0, 0.0, 0.0, 0.0);
/// 		gl.depth_mask(true);
/// 		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
/// 		gl.enable(glow::DEPTH_TEST);
/// 	}
/// 	human_skin_renderer.draw(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
/// 	unsafe {
/// 		gl.enable(glow::BLEND);
/// 		gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE);
/// 		gl.depth_mask(false);
/// 	}
/// 	human_skin_renderer.draw_blended(gl, skinned_model, view_projection_matrix.get_elements(), model_matrix.get_elements(), camera_position.x, camera_position.y, camera_position.z);
/// 	unsafe {
/// 		gl.depth_mask(true);
/// 		gl.disable(glow::BLEND);
/// 	}
/// }
/// ```
/// <!-- image: old-face.webp -->
//==============================================================================
pub struct HumanSkinRenderer {
	skinned_model_renderer: SkinnedModelRenderer,
	cutout_depth_shader_program: ShaderProgram,
	material_shading_modes: Vec<(Rc<LitMaterial>, i32)>,
	shadow_softness: f64,
	/// 그림자 표본 수. (품질 따름이 &self 인 그리기 입구에서 바꾸므로 Cell)
	shadow_sample_count: Cell<i32>,
	/// 그림자 표본 수가 품질 항목 SkinShadowSampleCount 를 따르는지. (처음 따름, set_shadow_sample_count 를 부르면 끈다)
	is_shadow_sample_count_quality_following: bool,
	/// 마지막으로 건 품질 설정 바뀜 차례 번호. (None 이면 다음 그리기에서 다시 건다)
	applied_quality_change_serial: Cell<Option<u64>>,
	hair_sway: [f64; 3],
	use_hair_fringe: bool,
	light_directions: [f32; 9],
	light_colors: [f32; 9],
	ambient_sky_color: [f64; 3],
	ambient_horizon_color: [f64; 3],
	ambient_ground_color: [f64; 3],
	/// 피부, 눈, 머리카락의 값. (SkinMaterial 이 아닌 머티리얼을 그릴 때 읽는다)
	skin_material: SkinMaterial,
}

impl HumanSkinRenderer {
	//==============================================================================
	/// 생성. (피부 셰이더를 주입한 기반 렌더러 + 컷아웃 깊이 셰이더, 기본 3점 조명)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic::get_gl 로 꺼낸다)
	///
	/// # 돌려줌
	/// 새 피부 렌더러. (기본 3점 조명, 그림자 강도 0, 그림자 표본 12, 머리카락 프린지 켜짐, 주름 맵 꺼짐) 셰이더 컴파일에 실패하면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &GlContext) -> Result<HumanSkinRenderer, String> {
		let skin_shader = read_skin_shader();
		let skinned_model_renderer = SkinnedModelRenderer::new_with_shader(gl, Rc::clone(&skin_shader))?;
		let cutout_depth_sources = skin_shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() }).ok_or_else(|| String::from("HumanSkinRenderer: 컷아웃 그림자 깊이 소스 없음"))?;
		let cutout_depth_shader_program = ShaderProgram::new(gl, &cutout_depth_sources.vertex_shader, &cutout_depth_sources.fragment_shader)?;
		let mut human_skin_renderer = HumanSkinRenderer {
			skinned_model_renderer,
			cutout_depth_shader_program,
			material_shading_modes: Vec::new(),
			shadow_softness: 2.5,
			shadow_sample_count: Cell::new(12),
			is_shadow_sample_count_quality_following: true,
			applied_quality_change_serial: Cell::new(None),
			hair_sway: [0.0, 0.0, 1.5],
			use_hair_fringe: true,
			light_directions: [0.0; 9],
			light_colors: [0.0; 9],
			ambient_sky_color: [0.34, 0.36, 0.42],
			ambient_horizon_color: [0.16, 0.15, 0.16],
			ambient_ground_color: [0.05, 0.04, 0.045],
			skin_material: SkinMaterial::new(SkinMaterialOptions::default()),
		};

		// 기본 3점 조명. (키: 좌상 전방 난색 / 필: 우측 한색 약광 / 림: 우후방 상단 백색)
		human_skin_renderer.set_light(0, 0.45, 0.6, 0.65, 1.0, 0.93, 0.85, 3.2);
		human_skin_renderer.set_light(1, -0.7, 0.15, 0.6, 0.55, 0.65, 0.85, 0.8);
		human_skin_renderer.set_light(2, 0.5, 0.4, -0.75, 0.9, 0.95, 1.0, 2.2);
		Ok(human_skin_renderer)
	}

	//==============================================================================
	/// 불투명 패스 출력. (피부 / 눈 / 머리카락 컷아웃, 깊이 쓰기)
	/// - 차폐, 유체 셰이딩 머티리얼은 건너뛴다. 깊이 시험과 쓰기는 부르는 쪽이 켠다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 투영 x 보기 행렬 원소. (열 우선 4x4)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `camera_x`: 카메라 월드 x. (스펙큘러와 시선 셈)
	/// - `camera_y`: 카메라 월드 y.
	/// - `camera_z`: 카메라 월드 z.
	//==============================================================================
	pub fn draw(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64) {
		self.draw_pass(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, 0);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 불투명 패스 출력. (draw 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 draw 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 투영 x 보기 행렬 원소. (열 우선 4x4, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `camera_x`: 카메라 월드 x. (f64, 렌더 원점을 빼서 올린다)
	/// - `camera_y`: 카메라 월드 y.
	/// - `camera_z`: 카메라 월드 z.
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음, SkinnedModelRenderer 머리말의 카메라 상대 렌더링)
	//==============================================================================
	pub fn draw_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, world_offset: Option<[f64; 3]>) {
		self.draw_pass_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, 0, world_offset);
	}

	//==============================================================================
	/// 블렌드 패스 출력. (머리카락 프린지 / 차폐 / 유체, 호출자가 블렌드 켜고 깊이 쓰기를 끈 뒤 호출)
	/// - 머리카락과 얼굴 털(프린지를 켰을 때), 차폐, 유체 머티리얼만 그린다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 투영 x 보기 행렬 원소. (열 우선 4x4)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `camera_x`: 카메라 월드 x. (스펙큘러와 시선 셈)
	/// - `camera_y`: 카메라 월드 y.
	/// - `camera_z`: 카메라 월드 z.
	///
	/// # 예제
	/// 어태치먼트마다 알파 섞기를 켜고 깊이 쓰기를 끈 뒤 블렌드 패스 그리기
	/// ```rust,no_run
	/// use vanilla::{HumanSkinRenderer, SkinnedModel};
	///
	/// fn render_blended(gl: &vanilla::GlContext, human_skin_renderer: &HumanSkinRenderer, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16]) {
	/// 	unsafe {
	/// 		gl.enable(glow::BLEND);
	/// 		gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE);
	/// 		gl.depth_mask(false);
	/// 	}
	/// 	human_skin_renderer.draw_blended(gl, skinned_model, view_projection_elements, model_matrix_elements, 0.0, 1.6, 0.6);
	/// 	unsafe {
	/// 		gl.depth_mask(true);
	/// 		gl.disable(glow::BLEND);
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn draw_blended(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64) {
		self.draw_pass(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, 1);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 블렌드 패스 출력. (draw_blended 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawBlended 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 투영 x 보기 행렬 원소. (열 우선 4x4, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `camera_x`: 카메라 월드 x. (f64, 렌더 원점을 빼서 올린다)
	/// - `camera_y`: 카메라 월드 y.
	/// - `camera_z`: 카메라 월드 z.
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음, SkinnedModelRenderer 머리말의 카메라 상대 렌더링)
	//==============================================================================
	pub fn draw_blended_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, world_offset: Option<[f64; 3]>) {
		self.draw_pass_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, 1, world_offset);
	}

	//==============================================================================
	/// 패스 출력. (공통 유니폼 → 드로어블 순회, 패스에 맞는 셰이딩 모드만, pass_mode 0 = 불투명, 1 = 블렌드)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 투영 x 보기 행렬 원소. (열 우선 4x4)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `camera_x`: 카메라 월드 x. (스펙큘러와 시선 셈)
	/// - `camera_y`: 카메라 월드 y.
	/// - `camera_z`: 카메라 월드 z.
	/// - `pass_mode`: 패스. (0 = 불투명, 1 = 블렌드)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn draw_pass(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, pass_mode: i32) {
		self.draw_pass_with_world_offset(gl, skinned_model, view_projection_elements, model_matrix_elements, camera_x, camera_y, camera_z, pass_mode, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 패스 출력. (draw_pass 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawPass 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `view_projection_elements`: 투영 x 보기 행렬 원소. (열 우선 4x4, 렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `camera_x`: 카메라 월드 x. (f64, 렌더 원점을 빼서 올린다)
	/// - `camera_y`: 카메라 월드 y.
	/// - `camera_z`: 카메라 월드 z.
	/// - `pass_mode`: 패스. (0 = 불투명, 1 = 블렌드)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음, SkinnedModelRenderer 머리말의 카메라 상대 렌더링)
	//==============================================================================
	pub fn draw_pass_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], camera_x: f64, camera_y: f64, camera_z: f64, pass_mode: i32, world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.skinned_model_renderer.read_shifted_model_elements(model_matrix_elements, world_offset);
		let render_origin = self.skinned_model_renderer.get_render_origin();
		let (camera_x, camera_y, camera_z) = (camera_x - render_origin[0], camera_y - render_origin[1], camera_z - render_origin[2]);
		self.follow_quality_settings();
		skinned_model.upload_pending_morph_targets(gl);
		// 지금 프로그램에 값을 넣은 재질의 번호. (프로그램을 바꾸면 이 렌더러의 값부터 다시 넣는다)
		let default_material_id = self.skin_material.get_material_base().get_id();
		let applied_material_id = Cell::new(default_material_id);
		self.skinned_model_renderer.draw_drawables(gl, skinned_model, &|drawable: &Drawable| {
			let shading_mode = self.get_material_shading_mode(&drawable.material);
			if is_skin_overlay_shading(shading_mode) {
				return pass_mode == 1;
			}
			pass_mode == 0 || (is_skin_hair_shading(shading_mode) && self.use_hair_fringe)
		}, &|drawable: &Drawable| {
			if pass_mode == 1 {
				return SKINNED_RENDER_QUEUE_TRANSPARENT;
			}
			if drawable.material.get_use_alpha_cutout() || is_skin_hair_shading(self.get_material_shading_mode(&drawable.material)) { SKINNED_RENDER_QUEUE_ALPHA_TEST } else { SKINNED_RENDER_QUEUE_OPAQUE }
		}, &|shader_program: &ShaderProgram| {
			unsafe {
				gl.uniform_matrix_4_f32_slice(shader_program.get_uniform_location(gl, "viewProjectionMatrix").as_ref(), false, view_projection_elements);
				gl.uniform_matrix_4_f32_slice(shader_program.get_uniform_location(gl, "modelMatrix").as_ref(), false, model_matrix_elements);
				gl.uniform_3_f64(shader_program.get_uniform_location(gl, "cameraPosition").as_ref(), camera_x, camera_y, camera_z);
			}
			self.apply_environment_uniforms(gl, shader_program);
			applied_material_id.set(default_material_id);
			self.apply_shadow_sample_uniforms(gl, shader_program);
			unsafe {
				gl.uniform_4_f64(shader_program.get_uniform_location(gl, "hairSway").as_ref(), self.hair_sway[0], self.hair_sway[1], self.hair_sway[2], 0.0);
			}
		}, Some(&|shader_program: &ShaderProgram, drawable: &Drawable| {
			let (skin_values, lit_material) = drawable.material.get_skin_values().map_or((self.skin_material.get_values(), self.skin_material.get_lit_material()), |skin_values| (skin_values, &drawable.material));
			let material_id = lit_material.get_material_base().get_id();
			if material_id != applied_material_id.get() {
				skin_values.upload_skin_uniforms(gl, shader_program, lit_material);
				applied_material_id.set(material_id);
			}
		}), &|drawable: &Drawable| read_skin_shading_mask(self.get_material_shading_mode(&drawable.material), pass_mode == 1));
	}

	//==============================================================================
	/// 깊이 패스 출력. (섀도우 맵 캐스팅, 컷아웃 / 머리카락 머티리얼은 커버리지 텍스처로 투명 영역 제거, 차폐 / 유체는 제외)
	/// - 부르기 전에 ShadowMap::begin_render 로 깊이 판을 묶는다. 컷아웃 패스는 0 번 유닛에 커버리지 텍스처를 묶는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `light_view_projection_elements`: 광원 뷰 투영 행렬 원소. (ShadowMap::get_light_view_projection_matrix 의 원소)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	///
	/// # 예제
	/// 키 라이트 섀도우 맵에 깊이를 그리고 본 패스에서 받게 하기
	/// ```rust,no_run
	/// use vanilla::{HumanSkinRenderer, Matrix4, ShadowMap, SkinnedModel, Vector3};
	///
	/// fn render_shadow(gl: &vanilla::GlContext, human_skin_renderer: &mut HumanSkinRenderer, shadow_map: &mut ShadowMap, skinned_model: &mut SkinnedModel) {
	/// 	shadow_map.update_light_matrix(Vector3::create(0.0, 1.6, 0.0), Vector3::create(-0.45, -0.6, -0.65), 0.45, 0.2, 4.0);
	/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
	/// 	let model_matrix = Matrix4::create_identity();
	/// 	shadow_map.begin_render(gl);
	/// 	human_skin_renderer.draw_depth(gl, skinned_model, &light_view_projection_elements, model_matrix.get_elements());
	/// 	let texel_size = 1.0 / shadow_map.get_resolution() as f64;
	/// 	human_skin_renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), texel_size);
	/// 	human_skin_renderer.set_shadow_strength(0.85);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_depth(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16]) {
		self.draw_depth_with_world_offset(gl, skinned_model, light_view_projection_elements, model_matrix_elements, None);
	}

	//==============================================================================
	/// 월드 옮김을 걸어 깊이 패스 출력. (draw_depth 와 같고 모델 행렬 앞에 f64 월드 옮김을 건다, 원본 drawDepth 의 마지막 인자 worldOffset)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모델. (바뀐 모프 타깃을 먼저 올린다)
	/// - `light_view_projection_elements`: 광원 뷰 투영 행렬 원소. (렌더 원점을 정했으면 그 원점을 뺀 점을 받는 것, ShadowMap::get_relative_light_view_projection_matrix)
	/// - `model_matrix_elements`: 모델 행렬 원소. (열 우선 4x4)
	/// - `world_offset`: 월드 옮김. ([x, y, z] f64, None 이면 없음, SkinnedModelRenderer 머리말의 카메라 상대 렌더링)
	//==============================================================================
	pub fn draw_depth_with_world_offset(&self, gl: &GlContext, skinned_model: &mut SkinnedModel, light_view_projection_elements: &[f32; 16], model_matrix_elements: &[f32; 16], world_offset: Option<[f64; 3]>) {
		let model_matrix_elements = &self.skinned_model_renderer.read_shifted_model_elements(model_matrix_elements, world_offset);
		skinned_model.upload_pending_morph_targets(gl);
		let depth_shader_program = self.skinned_model_renderer.get_depth_shader_program();
		let cutout_depth_shader_program = self.get_cutout_depth_shader_program();
		for (shader_program, use_cutout) in [(depth_shader_program, false), (cutout_depth_shader_program, true)] {
			shader_program.use_program(gl);
			let light_view_projection_location = shader_program.get_uniform_location(gl, "lightViewProjectionMatrix");
			let model_matrix_location = shader_program.get_uniform_location(gl, "modelMatrix");
			let coverage_texture_location = shader_program.get_uniform_location(gl, "coverageTexture");
			unsafe {
				gl.uniform_matrix_4_f32_slice(light_view_projection_location.as_ref(), false, light_view_projection_elements);
				gl.uniform_matrix_4_f32_slice(model_matrix_location.as_ref(), false, model_matrix_elements);
			}
			let skin_list = skinned_model.get_skin_list();
			for drawable in skinned_model.get_drawable_list().iter() {
				let shading_mode = self.get_material_shading_mode(&drawable.material);
				if is_skin_overlay_shading(shading_mode) {
					continue;
				}
				let material = &drawable.material;
				let use_alpha_cutout = material.get_use_alpha_cutout();
				let is_hair_material = is_skin_hair_shading(shading_mode);
				let needs_cutout = is_hair_material || use_alpha_cutout;
				if needs_cutout != use_cutout {
					continue;
				}
				let skin = match skin_list.get(drawable.skin_index) {
					Some(skin) => {
						skin
					}
					None => {
						continue;
					}
				};
				self.upload_joint_matrices(gl, &skin.joint_matrix_array);
				self.skinned_model_renderer.apply_morph_uniforms(gl, shader_program, drawable);
				if use_cutout {
					// 커버리지 텍스처. (머리카락은 기본 색 알파, 그 외는 오파시티 텍스처)
					let coverage_name = if is_hair_material {
						"baseColorTexture"
					}
					else {
						"opacityTexture"
					};
					for (uniform_name, _texture_unit, texture) in material.get_texture_bindings().iter() {
						if uniform_name == coverage_name {
							unsafe {
								gl.uniform_1_i32(coverage_texture_location.as_ref(), TEXTURE_UNIT_BASECOLOR as i32);
								crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + TEXTURE_UNIT_BASECOLOR);
								crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, *texture);
							}
						}
					}
				}
				draw_drawable_triangles(gl, drawable);
			}
		}
		unsafe {
			crate::core::glstatecache::bind_vertex_array(gl, None);
		}
	}

	//==============================================================================
	/// 환경 유니폼 적용. (조명 / 앰비언트 / 피부 / 주름 / 마이크로 / 눈 / 머리카락 파라미터)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 유니폼을 걸 셰이더. (지금 쓰는 프로그램이어야 한다)
	//==============================================================================
	pub fn apply_environment_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		let light_directions_location = shader_program.get_uniform_location(gl, "lightDirections[0]");
		let light_colors_location = shader_program.get_uniform_location(gl, "lightColors[0]");
		let ambient_sky_color_location = shader_program.get_uniform_location(gl, "ambientSkyColor");
		let ambient_horizon_color_location = shader_program.get_uniform_location(gl, "ambientHorizonColor");
		let ambient_ground_color_location = shader_program.get_uniform_location(gl, "ambientGroundColor");
		unsafe {
			gl.uniform_3_f32_slice(light_directions_location.as_ref(), &self.light_directions);
			gl.uniform_3_f32_slice(light_colors_location.as_ref(), &self.light_colors);
			gl.uniform_3_f64(ambient_sky_color_location.as_ref(), self.ambient_sky_color[0], self.ambient_sky_color[1], self.ambient_sky_color[2]);
			gl.uniform_3_f64(ambient_horizon_color_location.as_ref(), self.ambient_horizon_color[0], self.ambient_horizon_color[1], self.ambient_horizon_color[2]);
			gl.uniform_3_f64(ambient_ground_color_location.as_ref(), self.ambient_ground_color[0], self.ambient_ground_color[1], self.ambient_ground_color[2]);
		}
		self.skin_material.get_values().upload_skin_uniforms(gl, shader_program, self.skin_material.get_lit_material());
	}

	//==============================================================================
	/// 섀도우 유니폼 적용. (섀도우 샘플러 타입 불일치로 드로우가 무효화되지 않도록 강도와 무관하게 항상 바인드)
	/// - 섀도우 맵과 광원 행렬이 둘 다 있고 받기가 켜졌으면(SkinnedModelRenderer::is_shadow_enabled) 설정한 강도를 쓰고, 아니면 강도 0 과 빈 섀도우 텍스처를 묶는다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shader_program`: 유니폼을 걸 셰이더. (지금 쓰는 프로그램이어야 한다)
	//==============================================================================
	pub fn apply_shadow_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		self.follow_quality_settings();
		self.apply_shadow_sample_uniforms(gl, shader_program);
		self.skinned_model_renderer.apply_shadow_map_uniforms(gl, shader_program, self.skinned_model_renderer.read_shadow_input().as_ref());
	}

	//==============================================================================
	/// 포아송 반경과 표본 수의 유니폼 적용.
	//==============================================================================
	fn apply_shadow_sample_uniforms(&self, gl: &GlContext, shader_program: &ShaderProgram) {
		unsafe {
			gl.uniform_1_f64(shader_program.get_uniform_location(gl, "shadowSoftness").as_ref(), self.shadow_softness);
			gl.uniform_1_i32(shader_program.get_uniform_location(gl, "shadowSampleCount").as_ref(), self.shadow_sample_count.get());
		}
	}

	//==============================================================================
	/// 섀도우 맵 설정. (본 패스에서 그림자 수신, 기반 렌더러에도 전달, 행렬은 복사해 둔다)
	///
	/// # 인자
	/// - `shadow_map_texture`: 섀도우 깊이 텍스처. (None 이면 그림자를 받지 않는다)
	/// - `light_view_projection_elements`: 광원 뷰 투영 행렬 원소. (None 이면 그림자를 받지 않는다)
	/// - `texel_size`: 섀도우 텍셀 크기. (1 / 섀도우 맵 해상도)
	/// - PCSS 빛 각반지름은 기본값이다. (set_shadow_map_with_light_angular_radius)
	//==============================================================================
	pub fn set_shadow_map(&mut self, shadow_map_texture: Option<GlTexture>, light_view_projection_elements: Option<&[f32; 16]>, texel_size: f64) {
		self.set_shadow_map_with_light_angular_radius(shadow_map_texture, light_view_projection_elements, texel_size, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS);
	}

	//==============================================================================
	/// 섀도우 맵과 PCSS 빛 크기 설정. (set_shadow_map 과 같고 빛 각반지름을 기반 렌더러에 더 넘긴다, 원본 setShadowMap 의 넷째 인자)
	///
	/// # 인자
	/// - `shadow_map_texture`: 섀도우 깊이 텍스처. (None 이면 그림자를 받지 않는다)
	/// - `light_view_projection_elements`: 광원 뷰 투영 행렬 원소. (None 이면 그림자를 받지 않는다)
	/// - `texel_size`: 섀도우 텍셀 크기. (1 / 섀도우 맵 해상도)
	/// - `light_angular_radius`: PCSS 빛 각반지름. (라디안, ShadowMap::get_light_angular_radius, 거르기가 PCSS 일 때만 쓴다)
	///
	/// # 예제
	/// 섀도우 맵의 빛 크기까지 넘기기
	/// ```rust,no_run
	/// use vanilla::{HumanSkinRenderer, ShadowMap};
	///
	/// fn receive_shadow(renderer: &mut HumanSkinRenderer, shadow_map: &ShadowMap) {
	/// 	let light_view_projection_elements = *shadow_map.get_light_view_projection_matrix().get_elements();
	/// 	renderer.set_shadow_map_with_light_angular_radius(Some(shadow_map.get_depth_texture()), Some(&light_view_projection_elements), 1.0 / shadow_map.get_resolution() as f64, shadow_map.get_light_angular_radius());
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_map_with_light_angular_radius(&mut self, shadow_map_texture: Option<GlTexture>, light_view_projection_elements: Option<&[f32; 16]>, texel_size: f64, light_angular_radius: f64) {
		self.skinned_model_renderer.set_shadow_map_with_light_angular_radius(shadow_map_texture, light_view_projection_elements, texel_size, light_angular_radius);
	}

	//==============================================================================
	/// 그림자 강도 설정. (0 = 수신 안 함)
	///
	/// # 인자
	/// - `shadow_strength`: 그림자 강도. (0 이면 받지 않고 1 이면 다 받는다, 기본 0)
	//==============================================================================
	pub fn set_shadow_strength(&mut self, shadow_strength: f64) {
		self.skinned_model_renderer.set_shadow_strength(shadow_strength);
	}

	//==============================================================================
	/// 그림자 부드러움 설정. (포아송 반경, 섀도우 텍셀 단위)
	///
	/// # 인자
	/// - `shadow_softness`: 포아송 표본을 흩는 반경. (섀도우 텍셀 단위, 기본 2.5)
	//==============================================================================
	pub fn set_shadow_softness(&mut self, shadow_softness: f64) {
		self.shadow_softness = shadow_softness;
	}

	//==============================================================================
	/// 그림자 표본 수 설정. (1 ~ 24, 많을수록 부드럽고 느리다)
	/// - 부르면 품질 항목 SkinShadowSampleCount 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `shadow_sample_count`: 표본 수. (1 ~ 24 로 자른다, 기본 12)
	//==============================================================================
	pub fn set_shadow_sample_count(&mut self, shadow_sample_count: i32) {
		self.is_shadow_sample_count_quality_following = false;
		self.apply_shadow_sample_count(shadow_sample_count);
	}

	//==============================================================================
	/// 그림자 표본 수 걸기. (따름을 건드리지 않는다, set_shadow_sample_count 와 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_shadow_sample_count(&self, shadow_sample_count: i32) {
		self.shadow_sample_count.set(shadow_sample_count.clamp(1, SKIN_SHADOW_SAMPLE_COUNT));
	}

	//==============================================================================
	/// 그림자 표본 수 반환. (원본 getShadowSampleCount)
	///
	/// # 돌려줌
	/// 표본 수. (1 ~ 24)
	//==============================================================================
	pub fn get_shadow_sample_count(&self) -> i32 {
		self.shadow_sample_count.get()
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 사람 피부 렌더러가 따르는 항목은 SkinShadowSampleCount 와 기반 렌더러의 ShadowEnabled, ShadowFilter, ShadowPenetration 이다. 다른 항목은 무시한다.
	/// - true 면 다음 프레임 입구에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::SkinShadowSampleCount)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 그림자 표본 수를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{HumanSkinRenderer, QualityItem};
	///
	/// fn follow_skin_shadow_quality(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = HumanSkinRenderer::new(gl)?;
	/// 	renderer.set_shadow_sample_count(4);
	/// 	renderer.set_quality_following(QualityItem::SkinShadowSampleCount, true);
	/// 	assert!(renderer.is_quality_following(QualityItem::SkinShadowSampleCount));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		if item != QualityItem::SkinShadowSampleCount {
			self.skinned_model_renderer.set_quality_following(item, is_following);
			return;
		}
		self.is_shadow_sample_count_quality_following = is_following;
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
	/// 따르면 true. (사람 피부 렌더러가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		if item != QualityItem::SkinShadowSampleCount {
			return self.skinned_model_renderer.is_quality_following(item);
		}
		self.is_shadow_sample_count_quality_following
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, 프레임 입구에서 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&self) {
		self.skinned_model_renderer.follow_quality_settings();
		if !self.is_shadow_sample_count_quality_following {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial.get() == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial.set(Some(change_serial));
		self.apply_shadow_sample_count(quality_values.skin_shadow_sample_count);
	}

	//==============================================================================
	/// 머리카락 흔들림 설정. (진폭 m / 시간 초 / 주파수, 진폭 0 이면 없음)
	///
	/// # 인자
	/// - `amplitude`: 진폭. (미터, 가닥 끝일수록 크게, 0 이면 흔들지 않음, 기본 0)
	/// - `time`: 시간. (초, 프레임마다 흐른 시간을 넣는다)
	/// - `frequency`: 주파수. (기본 1.5)
	///
	/// # 예제
	/// 프레임마다 흐른 시간으로 머리카락 흔들기
	/// ```rust,no_run
	/// use vanilla::HumanSkinRenderer;
	///
	/// fn update_hair(human_skin_renderer: &mut HumanSkinRenderer, elapsed_seconds: f64) {
	/// 	human_skin_renderer.set_hair_sway(0.003, elapsed_seconds, 1.6);
	/// }
	/// ```
	//==============================================================================
	pub fn set_hair_sway(&mut self, amplitude: f64, time: f64, frequency: f64) {
		self.hair_sway = [amplitude, time, frequency];
	}

	//==============================================================================
	/// 머리카락 프린지 블렌드 사용 설정. (false 면 컷아웃만, 성능 위주)
	///
	/// # 인자
	/// - `use_hair_fringe`: true 면 블렌드 패스에서 머리카락과 얼굴 털 프린지를 그린다. (기본 true)
	//==============================================================================
	pub fn set_hair_fringe(&mut self, use_hair_fringe: bool) {
		self.use_hair_fringe = use_hair_fringe;
		self.refresh_prewarm_material_variants();
	}

	//==============================================================================
	/// 머티리얼 셰이딩 모드 등록. (등록하지 않은 머티리얼은 피부, 같은 인스턴스는 값만 바꾼다)
	///
	/// # 인자
	/// - `material`: 드로어블이 든 머티리얼. (Rc 포인터로 인스턴스를 가린다)
	/// - `shading_mode`: 셰이딩 모드. (SKIN_SHADING_SKIN, SKIN_SHADING_EYE 같은 상수)
	//==============================================================================
	pub fn set_material_shading(&mut self, material: &Rc<LitMaterial>, shading_mode: i32) {
		for entry in self.material_shading_modes.iter_mut() {
			if Rc::ptr_eq(&entry.0, material) {
				entry.1 = shading_mode;
				self.refresh_prewarm_material_variants();
				return;
			}
		}
		self.material_shading_modes.push((material.clone(), shading_mode));
		self.refresh_prewarm_material_variants();
	}

	//==============================================================================
	/// 미리 지을 재질 변형 맞추기. (원본 readPrewarmMaterialVariantNames, 등록한 부위의 불투명 패스와 섞는 패스)
	//==============================================================================
	fn refresh_prewarm_material_variants(&self) {
		let mut material_variant_list = vec![0];
		for (_, shading_mode) in self.material_shading_modes.iter() {
			for is_fringe in [false, true] {
				let material_variant = read_skin_shading_mask(*shading_mode, is_fringe && self.use_hair_fringe);
				if !material_variant_list.contains(&material_variant) {
					material_variant_list.push(material_variant);
				}
			}
		}
		self.skinned_model_renderer.set_prewarm_material_variants(material_variant_list);
	}

	//==============================================================================
	/// 머티리얼 셰이딩 모드 반환.
	///
	/// # 인자
	/// - `material`: 볼 머티리얼.
	///
	/// # 돌려줌
	/// 등록한 셰이딩 모드. 등록하지 않은 머티리얼이면 SKIN_SHADING_SKIN.
	//==============================================================================
	pub fn get_material_shading_mode(&self, material: &LitMaterial) -> i32 {
		for (registered_material, shading_mode) in self.material_shading_modes.iter() {
			if std::ptr::eq(Rc::as_ptr(registered_material), material) {
				return *shading_mode;
			}
		}
		material.get_skin_values().map_or(SKIN_SHADING_SKIN, |skin_values| skin_values.get_shading())
	}

	//==============================================================================
	/// 조명 설정. (0 = 키 라이트: 섀도우 맵 수신 / 1 = 필 / 2 = 림, 방향은 표면에서 빛을 향하는 벡터)
	///
	/// # 인자
	/// - `light_index`: 조명 번호. (0 = 키, 1 = 필, 2 = 림, 3 이상은 무시)
	/// - `direction_x`: 표면에서 빛을 향하는 방향의 x. (길이는 상관없고 정규화한다)
	/// - `direction_y`: 방향의 y.
	/// - `direction_z`: 방향의 z.
	/// - `red`: 빛 색의 빨강. (선형)
	/// - `green`: 빛 색의 초록. (선형)
	/// - `blue`: 빛 색의 파랑. (선형)
	/// - `intensity`: 세기. (색에 곱한다)
	///
	/// # 예제
	/// 위 앞에서 비추는 따뜻한 키 라이트와 뒤에서 비추는 흰 림 라이트
	/// ```rust,no_run
	/// use vanilla::HumanSkinRenderer;
	///
	/// fn set_portrait_lights(human_skin_renderer: &mut HumanSkinRenderer) {
	/// 	human_skin_renderer.set_light(0, 0.45, 0.6, 0.65, 1.0, 0.93, 0.85, 3.2);
	/// 	human_skin_renderer.set_light(2, 0.5, 0.4, -0.75, 0.9, 0.95, 1.0, 2.2);
	/// }
	/// ```
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn set_light(&mut self, light_index: usize, direction_x: f64, direction_y: f64, direction_z: f64, red: f64, green: f64, blue: f64, intensity: f64) {
		if light_index >= 3 {
			return;
		}
		let direction_length = (direction_x * direction_x + direction_y * direction_y + direction_z * direction_z).sqrt();
		let safe_length = if direction_length > 0.0 {
			direction_length
		}
		else {
			1.0
		};
		self.light_directions[light_index * 3] = (direction_x / safe_length) as f32;
		self.light_directions[light_index * 3 + 1] = (direction_y / safe_length) as f32;
		self.light_directions[light_index * 3 + 2] = (direction_z / safe_length) as f32;
		self.light_colors[light_index * 3] = (red * intensity) as f32;
		self.light_colors[light_index * 3 + 1] = (green * intensity) as f32;
		self.light_colors[light_index * 3 + 2] = (blue * intensity) as f32;
	}

	//==============================================================================
	/// 앰비언트 3색 설정. (하늘 / 지평 / 바닥, 선형 색)
	///
	/// # 인자
	/// - `sky_color`: 위를 향한 면의 색. (선형 rgb, 기본 (0.34, 0.36, 0.42))
	/// - `horizon_color`: 옆을 향한 면의 색. (선형 rgb, 기본 (0.16, 0.15, 0.16))
	/// - `ground_color`: 아래를 향한 면의 색. (선형 rgb, 기본 (0.05, 0.04, 0.045))
	//==============================================================================
	pub fn set_ambient_colors(&mut self, sky_color: [f64; 3], horizon_color: [f64; 3], ground_color: [f64; 3]) {
		self.ambient_sky_color = sky_color;
		self.ambient_horizon_color = horizon_color;
		self.ambient_ground_color = ground_color;
	}

	//==============================================================================
	/// 노멀 맵 강도 설정. (1 = 원본, 크면 주름이 깊어진다)
	///
	/// # 인자
	/// - `normal_strength`: 노멀 맵 xy 배율. (1 = 원본, 기본 1)
	//==============================================================================
	pub fn set_normal_strength(&mut self, normal_strength: f64) {
		self.skin_material.set_normal_scale(normal_strength);
	}

	//==============================================================================
	/// 높이 디테일 강도 설정. (0 = 디테일 노멀 없음)
	///
	/// # 인자
	/// - `detail_strength`: 높이 디테일 노멀 강도. (0 이면 없음, 기본 6)
	//==============================================================================
	pub fn set_detail_strength(&mut self, detail_strength: f64) {
		let (_, detail_texel_size, cavity_strength) = self.skin_material.get_detail();
		self.skin_material.set_detail(detail_strength, detail_texel_size, cavity_strength);
	}

	//==============================================================================
	/// 높이 디테일 텍셀 크기 설정. (1 / 높이 맵 해상도)
	///
	/// # 인자
	/// - `detail_texel_size`: 높이 맵 한 텍셀의 UV 크기. (1 / 높이 맵 해상도, 기본 1 / 4096)
	//==============================================================================
	pub fn set_detail_texel_size(&mut self, detail_texel_size: f64) {
		let (detail_strength, _, cavity_strength) = self.skin_material.get_detail();
		self.skin_material.set_detail(detail_strength, detail_texel_size, cavity_strength);
	}

	//==============================================================================
	/// 캐비티 강도 설정. (0 = 차폐 없음)
	///
	/// # 인자
	/// - `cavity_strength`: 캐비티 강도. (높이 맵의 오목한 곳을 어둡게, 0 이면 없음, 기본 6)
	//==============================================================================
	pub fn set_cavity_strength(&mut self, cavity_strength: f64) {
		let (detail_strength, detail_texel_size, _) = self.skin_material.get_detail();
		self.skin_material.set_detail(detail_strength, detail_texel_size, cavity_strength);
	}

	//==============================================================================
	/// 러프니스 범위 설정. (스펙큘러 맵 1 → 최소, 0 → 최대)
	///
	/// # 인자
	/// - `minimum_roughness`: 스펙큘러 맵이 1 인 곳의 러프니스. (기본 0.32)
	/// - `maximum_roughness`: 스펙큘러 맵이 0 인 곳의 러프니스. (기본 0.62)
	//==============================================================================
	pub fn set_roughness_range(&mut self, minimum_roughness: f64, maximum_roughness: f64) {
		self.skin_material.set_roughness_range(minimum_roughness, maximum_roughness);
	}

	//==============================================================================
	/// 스펙큘러 강도 설정. (피부 F0 배율)
	///
	/// # 인자
	/// - `specular_strength`: 피부 F0 배율. (기본 1)
	//==============================================================================
	pub fn set_specular_strength(&mut self, specular_strength: f64) {
		self.skin_material.set_specular_strength(specular_strength);
	}

	//==============================================================================
	/// 잔털 산란 강도 설정.
	///
	/// # 인자
	/// - `sheen_strength`: 잔털 산란 강도. (비스듬한 가장자리의 밝기, 기본 0.35)
	//==============================================================================
	pub fn set_sheen_strength(&mut self, sheen_strength: f64) {
		self.skin_material.set_sheen_strength(sheen_strength);
	}

	//==============================================================================
	/// SSS 마스크 강도 설정. (조도 출력 알파, 0 이면 화면 공간 산란에서 제외)
	///
	/// # 인자
	/// - `subsurface_amount`: SSS 마스크 강도. (머티리얼의 서브서피스 팩터와 곱해 조도 출력 알파로, 기본 1)
	//==============================================================================
	pub fn set_subsurface_amount(&mut self, subsurface_amount: f64) {
		self.skin_material.set_subsurface_amount(subsurface_amount);
	}

	//==============================================================================
	/// 마이크로 노멀 설정. (타일링 횟수 / 강도, 0 이면 사용 안 함)
	///
	/// # 인자
	/// - `micro_tiling`: 마이크로 텍스처 UV 반복 횟수. (기본 0)
	/// - `micro_strength`: 마이크로 노멀과 캐비티 강도. (0 이면 없음, 기본 0)
	//==============================================================================
	pub fn set_micro_detail(&mut self, micro_tiling: f64, micro_strength: f64) {
		self.skin_material.set_micro_detail(micro_tiling, micro_strength);
	}

	//==============================================================================
	/// 주름 맵 사용 설정. (마스크 아틀라스 / 주름 노멀 / 색 아틀라스가 머티리얼에 붙어 있어야 한다)
	///
	/// # 인자
	/// - `use_wrinkle_maps`: 주름 맵을 쓸지. (기본 false)
	/// - `normal_strength`: 주름 노멀 강도. (기본 1)
	/// - `color_strength`: 주름 색 강도. (기본 1)
	//==============================================================================
	pub fn set_wrinkle_maps(&mut self, use_wrinkle_maps: bool, normal_strength: f64, color_strength: f64) {
		self.skin_material.set_wrinkle_maps(use_wrinkle_maps, normal_strength, color_strength);
	}

	//==============================================================================
	/// 주름 채널 가중치 설정. (채널 = 마스크 아틀라스 타일 x 4 + RGBA 순서, 값 = 주름 맵 1 / 2 / 3 기여)
	/// - 다 넣은 뒤 finish_wrinkle_channel_weights 를 불러야 셰이더가 가중치가 생긴 타일을 읽는다.
	///
	/// # 인자
	/// - `channel_index`: 채널 번호. (0 ~ 63, 64 이상은 무시)
	/// - `weight1`: 주름 맵 1 의 기여 가중치.
	/// - `weight2`: 주름 맵 2 의 기여 가중치.
	/// - `weight3`: 주름 맵 3 의 기여 가중치.
	///
	/// # 예제
	/// 첫 타일 네 채널에 주름 맵 1 을 반쯤 걸고 마무리하기
	/// ```rust,no_run
	/// use vanilla::HumanSkinRenderer;
	///
	/// fn apply_expression(human_skin_renderer: &mut HumanSkinRenderer) {
	/// 	human_skin_renderer.set_wrinkle_maps(true, 1.0, 0.45);
	/// 	for channel_index in 0..4 {
	/// 		human_skin_renderer.set_wrinkle_channel_weight(channel_index, 0.5, 0.0, 0.0);
	/// 	}
	/// 	human_skin_renderer.finish_wrinkle_channel_weights();
	/// }
	/// ```
	//==============================================================================
	pub fn set_wrinkle_channel_weight(&mut self, channel_index: usize, weight1: f64, weight2: f64, weight3: f64) {
		self.skin_material.set_wrinkle_channel_weight(channel_index, weight1, weight2, weight3);
	}

	//==============================================================================
	/// 주름 채널 가중치 적용 마무리. (가중치가 있는 타일만 골라 비트마스크로, 셰이더가 빈 타일을 건너뛴다)
	//==============================================================================
	pub fn finish_wrinkle_channel_weights(&mut self) {
		self.skin_material.finish_wrinkle_channel_weights();
	}

	//==============================================================================
	/// 눈 파라미터 설정. (UV 단위, 홍채 반경 / 동공 반경 / 홍채 평면 깊이)
	///
	/// # 인자
	/// - `iris_radius`: 홍채 반경. (UV 단위, 기본 0.133)
	/// - `pupil_radius`: 동공 반경. (UV 단위, 기본 0.04)
	/// - `iris_depth`: 홍채 평면 깊이. (각막 굴절 시차의 크기, 기본 0.05)
	//==============================================================================
	pub fn set_eye_parameters(&mut self, iris_radius: f64, pupil_radius: f64, iris_depth: f64) {
		self.skin_material.set_eye_parameters(iris_radius, pupil_radius, iris_depth);
	}

	//==============================================================================
	/// 눈꺼풀 감김 정도 설정. (0 = 뜬 눈, 1 = 감은 눈, 눈알을 눈꺼풀 그늘만큼 어둡게)
	///
	/// # 인자
	/// - `eye_closure`: 감김 정도. (0 = 뜬 눈, 1 = 감은 눈, 0 ~ 1 로 자른다)
	//==============================================================================
	pub fn set_eye_closure(&mut self, eye_closure: f64) {
		self.skin_material.set_eye_closure(eye_closure);
	}

	//==============================================================================
	/// 머리카락 파라미터 설정. (1차 / 2차 로브 시프트, 지수, 강도, 투과 강도, 뿌리 차폐)
	/// - specular_shift: [1차, 2차], specular_power: [1차, 2차], specular_intensity: [1차, 2차, 투과]
	///
	/// # 인자
	/// - `specular_shift`: 1차, 2차 로브 시프트. (기본 `[-0.12, 0.14]`)
	/// - `specular_power`: 1차, 2차 로브 지수. (기본 `[180.0, 28.0]`)
	/// - `specular_intensity`: 1차, 2차 로브 강도와 투과 강도. (기본 `[0.35, 0.5, 0.25]`)
	/// - `root_shade`: 뿌리 차폐. (0 이면 없음, 기본 0.45)
	//==============================================================================
	pub fn set_hair_parameters(&mut self, specular_shift: [f64; 2], specular_power: [f64; 2], specular_intensity: [f64; 3], root_shade: f64) {
		self.skin_material.set_hair_parameters(specular_shift, specular_power, specular_intensity, root_shade);
	}

	//==============================================================================
	/// 컷아웃 깊이 셰이더 프로그램 반환.
	///
	/// # 돌려줌
	/// 컷아웃 깊이 셰이더 프로그램. (머리카락, 알파 컷아웃 머티리얼의 섀도우 깊이 패스)
	//==============================================================================
	pub fn get_cutout_depth_shader_program(&self) -> &ShaderProgram {
		&self.cutout_depth_shader_program
	}
}

impl Deref for HumanSkinRenderer {
	type Target = SkinnedModelRenderer;

	//==============================================================================
	/// 기반 렌더러 빌리기. (SkinnedModelRenderer 의 함수를 그대로 부르게)
	//==============================================================================
	fn deref(&self) -> &SkinnedModelRenderer {
		&self.skinned_model_renderer
	}
}

impl DerefMut for HumanSkinRenderer {
	//==============================================================================
	/// 기반 렌더러를 고칠 수 있게 빌리기. (set_sun_direction 같은 기반 설정)
	//==============================================================================
	fn deref_mut(&mut self) -> &mut SkinnedModelRenderer {
		&mut self.skinned_model_renderer
	}
}

impl ShaderProgramPrewarmSource for HumanSkinRenderer {
	//==============================================================================
	/// 미리 짓기 한 걸음. (SkinnedModelRenderer::prewarm 의 걷는 쪽으로 이 렌더러를 그대로 넣게, 원본은 상속으로 같은 함수)
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool {
		self.skinned_model_renderer.advance_prewarm(gl, unit_list, finish_budget)
	}
}

//==============================================================================
/// 드로어블 삼각형 출력. (인덱스가 있으면 drawElements, 없으면 drawArrays)
//==============================================================================
fn draw_drawable_triangles(gl: &GlContext, drawable: &Drawable) {
	unsafe {
		crate::core::glstatecache::bind_vertex_array(gl, Some(drawable.vertex_array));
		if drawable.is_indexed {
			crate::core::glstatecache::draw_elements(gl, glow::TRIANGLES, drawable.index_count as i32, drawable.index_component_type, drawable.index_byte_offset);
		}
		else {
			crate::core::glstatecache::draw_arrays(gl, glow::TRIANGLES, 0, drawable.vertex_count as i32);
		}
	}
}
