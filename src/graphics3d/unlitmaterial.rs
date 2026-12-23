//==============================================================================
//! Unlit 머티리얼. (원본 graphics3d/unlitmaterial.js, 빛과 그림자를 받지 않고 정한 색 그대로 그리는 재질, 유니티 URP Unlit, 언리얼 Unlit, 고도 UNSHADED, three.js MeshBasicMaterial 의 자리)
//! - 색은 바탕색 x 텍스처 x 꼭짓점 색 x 틴트 + 빛남이다. 안개는 받고(재질의 안개 받음을 끄면 받지 않음) 알파 시험과 비침도 된다.
//! - ToonRenderer 의 draw_mesh, draw_mesh_instanced, draw_mesh_instance_buffer 와 DrawQueue3D 의 그리기 꼴 mesh_material 에 준다. (셰이더 "vanilla/unlit")
//! - 그림자는 드리운다. 드리우지 않으려면 get_material_base().set_casts_shadow(false) 다.
//! - 화면에 정한 색을 그대로 내려면 톤 매핑 없이 그리거나 그리기 꼴의 is_drawn_after_post_process 로 후처리 뒤에 그린다.
//! - 재질 상태(그리기 차례, 섞기, 면 버리기, 깊이, 알파 시험 문턱, 그림자 드리움, 안개)는 담은 MaterialBase 가 든다. 면 버리기 처음 값은 Back, 안개 받음은 true 다.
//==============================================================================
use crate::core::graphic::GlTexture;
use crate::graphics3d::lightbakescene::{LightBakeMaterial, LightBakeModel};
use crate::graphics3d::materialbase::{CullMode, MaterialBase, MeshMaterial};
use crate::graphics3d::meshshaders::read_unlit_shader;
use crate::graphics3d::shader::Shader;
use crate::graphics3d::toon::toonmaterial::ToonMaterialChunks;
use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

//==============================================================================
/// Unlit 머티리얼의 재질 값. (원본 생성자의 options)
///
/// # 예제
/// ```rust
/// use vanilla::UnlitMaterialOptions;
///
/// let options = UnlitMaterialOptions { base_color_factor: [0.05, 0.4, 0.9], ..UnlitMaterialOptions::default() };
/// assert_eq!(options.opacity, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct UnlitMaterialOptions {
	/// 이름. (알림 글에 쓴다)
	pub name: String,
	/// 바탕색. (선형 rgb, 기본 흰색)
	pub base_color_factor: [f64; 3],
	/// 불투명도. (0 ~ 1, 기본 1)
	pub opacity: f64,
	/// 더할 색. (선형 rgb, 기본 검정)
	pub emissive_factor: [f64; 3],
	/// 바탕색 텍스처. (렌더러의 create_texture 에 is_color_data 를 켜고 지은 것)
	pub base_color_texture: Option<GlTexture>,
	/// 면 버리기. (기본 Back)
	pub cull_mode: CullMode,
	/// 유니폼 조각. (유니폼, 상수, 함수)
	pub uniform_chunk: String,
	/// 표면 조각. (void applySurface(inout Surface surface) 를 정의한다)
	pub surface_chunk: String,
	/// 정점 조각. (void applyVertex(inout ToonVertex vertex) 를 정의한다)
	pub vertex_chunk: String,
}

impl Default for UnlitMaterialOptions {
	//==============================================================================
	/// 기본값. (불투명한 흰색, 원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		UnlitMaterialOptions { name: String::new(), base_color_factor: [1.0; 3], opacity: 1.0, emissive_factor: [0.0; 3], base_color_texture: None, cull_mode: CullMode::Back, uniform_chunk: String::new(), surface_chunk: String::new(), vertex_chunk: String::new() }
	}
}

//==============================================================================
/// Unlit 머티리얼. (머리말 참고)
///
/// # 예제
/// 빛과 상관없이 같은 색인 판과 비치는 유리
/// ```rust,no_run
/// use vanilla::{create_box_geometry, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, UnlitMaterial, UnlitMaterialOptions};
///
/// fn draw_board(gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_box_geometry(1.0, 1.0, 0.05), &Matrix4::create_identity(), "#ffffff", ToonPartOptions::default());
/// 	let board = renderer.create_mesh(gl, &builder.read_arrays()).expect("mesh");
/// 	let sign_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.05, 0.4, 0.9], ..UnlitMaterialOptions::default() });
/// 	let glass_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.6, 0.9, 1.0], opacity: 0.3, ..UnlitMaterialOptions::default() });
/// 	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
/// 	renderer.draw_mesh(gl, &board, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&sign_material), ..ToonDrawOptions::default() });
/// 	renderer.draw_mesh(gl, &board, &Matrix4::create_translation(0.3, 0.0, 0.5), ToonDrawOptions { mesh_material: Some(&glass_material), ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// }
/// ```
//==============================================================================
pub struct UnlitMaterial {
	material_base: MaterialBase,
	base_color_factor: Cell<[f64; 3]>,
	opacity: Cell<f64>,
	emissive_factor: Cell<[f64; 3]>,
	base_color_texture: Cell<Option<GlTexture>>,
}

impl UnlitMaterial {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `options`: 재질 값. (주지 않은 칸은 UnlitMaterialOptions::default())
	///
	/// # 돌려줌
	/// 새 머티리얼.
	//==============================================================================
	pub fn new(options: UnlitMaterialOptions) -> UnlitMaterial {
		let material_base = MaterialBase::new(ToonMaterialChunks { name: options.name, uniform_chunk: options.uniform_chunk, surface_chunk: options.surface_chunk, light_chunk: String::new(), vertex_chunk: options.vertex_chunk });
		material_base.initialize_defaults(options.cull_mode, true);
		let material = UnlitMaterial { material_base, base_color_factor: Cell::new([1.0; 3]), opacity: Cell::new(1.0), emissive_factor: Cell::new([0.0; 3]), base_color_texture: Cell::new(None) };
		material.set_base_color_factor(options.base_color_factor);
		material.set_opacity(options.opacity);
		material.set_emissive_factor(options.emissive_factor);
		material.set_base_color_texture(options.base_color_texture);
		material
	}

	//==============================================================================
	/// 재질 바탕 반환. (원본은 UnlitMaterial 이 MaterialBase 를 상속해 바로 부른다)
	///
	/// # 돌려줌
	/// 이 머티리얼의 재질 바탕.
	//==============================================================================
	pub fn get_material_base(&self) -> &MaterialBase {
		&self.material_base
	}

	//==============================================================================
	/// 바탕색 설정. (선형 rgb)
	///
	/// # 인자
	/// - `base_color_factor`: 바탕색. (선형, HDR 이면 1 을 넘어도 된다)
	//==============================================================================
	pub fn set_base_color_factor(&self, base_color_factor: [f64; 3]) {
		self.base_color_factor.set(base_color_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 바탕색 반환.
	///
	/// # 돌려줌
	/// 바탕색. (선형 rgb)
	//==============================================================================
	pub fn get_base_color_factor(&self) -> [f64; 3] {
		self.base_color_factor.get()
	}

	//==============================================================================
	/// 불투명도 설정. (0 ~ 1, 바탕색 텍스처의 알파와 그리기 꼴의 alpha 에 곱한다, 1 보다 작으면 비치는 것으로 그린다)
	///
	/// # 인자
	/// - `opacity`: 불투명도.
	//==============================================================================
	pub fn set_opacity(&self, opacity: f64) {
		self.opacity.set(if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 });
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 불투명도 반환.
	///
	/// # 돌려줌
	/// 불투명도. (0 ~ 1, 처음 1)
	//==============================================================================
	pub fn get_opacity(&self) -> f64 {
		self.opacity.get()
	}

	//==============================================================================
	/// 빛남 설정. (선형 rgb, 바탕색에 더한다)
	///
	/// # 인자
	/// - `emissive_factor`: 더할 색. (선형 rgb)
	//==============================================================================
	pub fn set_emissive_factor(&self, emissive_factor: [f64; 3]) {
		self.emissive_factor.set(emissive_factor);
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 빛남 반환.
	///
	/// # 돌려줌
	/// 더할 색. (선형 rgb)
	//==============================================================================
	pub fn get_emissive_factor(&self) -> [f64; 3] {
		self.emissive_factor.get()
	}

	//==============================================================================
	/// 바탕색 텍스처 설정. (None 이면 뺀다, 렌더러의 create_texture 에 is_color_data 를 켜고 지은 것, 재질이 지우지 않는다)
	///
	/// # 인자
	/// - `base_color_texture`: 바탕색 텍스처. (알파는 불투명도)
	//==============================================================================
	pub fn set_base_color_texture(&self, base_color_texture: Option<GlTexture>) {
		self.base_color_texture.set(base_color_texture);
		if base_color_texture.is_some() {
			self.material_base.enable_keyword("baseTexture");
		}
		else {
			self.material_base.disable_keyword("baseTexture");
		}
		self.material_base.mark_changed();
	}

	//==============================================================================
	/// 바탕색 텍스처 반환.
	///
	/// # 돌려줌
	/// 바탕색 텍스처. (없으면 None)
	//==============================================================================
	pub fn get_base_color_texture(&self) -> Option<GlTexture> {
		self.base_color_texture.get()
	}
}

impl MeshMaterial for UnlitMaterial {
	//==============================================================================
	/// 굽는 도구가 쓸 재질 값 읽기. (이 재질의 인자 값, 텍스처는 파일 이름으로 따로 준다)
	//==============================================================================
	fn read_light_bake_material(&self) -> LightBakeMaterial {
		LightBakeMaterial { base_color: [0.0; 3], emissive: self.emissive_factor.get(), model: LightBakeModel::Unlit, ..LightBakeMaterial::default() }
	}

	//==============================================================================
	/// 재질 바탕 반환.
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase {
		&self.material_base
	}

	//==============================================================================
	/// 메시 꼴로 그리는 셰이더 반환. (ShaderLibrary 의 "vanilla/unlit")
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader> {
		read_unlit_shader()
	}

	//==============================================================================
	/// 불투명도 반환.
	//==============================================================================
	fn get_opacity(&self) -> f64 {
		self.opacity.get()
	}

	//==============================================================================
	/// 메시 꼴 그리기가 묶을 텍스처 목록. (유니폼 이름과 텍스처)
	//==============================================================================
	fn read_mesh_texture_list(&self) -> Vec<(Cow<'static, str>, Option<GlTexture>)> {
		match self.base_color_texture.get() {
			Some(base_color_texture) => {
				vec![(Cow::Borrowed("baseColorTexture"), Some(base_color_texture))]
			}
			None => {
				Vec::new()
			}
		}
	}

	//==============================================================================
	/// 메시 꼴 재질 블록의 재질 칸 쓰기. (meshshaders.rs 의 MeshDrawMaterial, 바탕색과 빛남, 텍스처 풀기)
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		let base_color_factor = self.base_color_factor.get();
		let emissive_factor = self.emissive_factor.get();
		for axis in 0..3 {
			values[12 + axis] = base_color_factor[axis] as f32;
			values[16 + axis] = emissive_factor[axis] as f32;
		}
		values[15] = 1.0;
		values[19] = 0.0;
		values[20] = 0.0;
		values[21] = 1.0;
		values[22] = 1.0;
		values[23] = 1.0;
	}
}
