//==============================================================================
//! 스킨드 모델 자산. (원본 graphics3d/skinnedmodelasset.js)
//! - 같은 파일에서 지은 모델 인스턴스들이 나눠 쓰는 풀린 자료와 GPU 자원이다. 메시 버퍼와 버텍스 어레이, 머티리얼 원형과 그 텍스처,
//!   모프 텍스처, 노드와 스킨 원형, 애니메이션 클립을 한 벌만 든다. (유니티의 메시와 sharedMaterial, three.js 의 BufferGeometry 와 LitMaterial 을
//!   복제본들이 나눠 쓰는 것과 같다)
//! - 인스턴스(SkinnedModel)는 이것을 참조 수로 나눠 쓴다. 인스턴스마다 따로 갖는 것은 포즈, 애니메이션 재생 상태, 모프 가중치,
//!   갈라진 머티리얼(get_material), 와이어프레임 버퍼, add_morph_target 으로 갈라진 모프 텍스처다.
//! - 마지막 인스턴스가 destroy 하면(참조 수 0) GPU 자원을 지우고 캐시에서 빠진다. 참조 수는 Rc 의 수가 아니라 retain / release 로 센다.
//!   (원본과 같은 수, get_asset 으로 Rc 를 더 쥐어도 자원 수명은 인스턴스 수를 따른다)
//! - 캐시는 셰이더 프로그램과 자산 키(normalize_key 로 정규화한 주소나 자산 이름)로 찾는다. 받기 손잡이의 create_model,
//!   load_from_url_async 같은 받기가 이것을 쓴다. 캐시는 스레드마다 하나다. (GL 컨텍스트가 스레드에 묶여서다)
//! - 렌더러 없이 읽은 자산(create_model_without_renderer 같은 것)은 셰이더 프로그램이 없다. 올린 버퍼와 텍스처는 렌더러를 주고 읽은 것과 같으므로 두 길은 자산을 나눠 쓴다.
//!   렌더러 없이 찾으면(find_without_renderer) 어느 렌더러로 올렸든 같은 컨텍스트에서 키가 같은 자산을 준다.
//!   렌더러를 주고 찾았는데(find) 렌더러 없이 읽은 자산만 있으면 그 자산이 그 렌더러의 셰이더 프로그램을 받아 그 렌더러의 것이 된다. (다시 올리지 않는다)
//!
//! # 예제
//! 키 정규화와 빈 캐시
//! ```rust
//! use vanilla::SkinnedModelAsset;
//!
//! assert_eq!(SkinnedModelAsset::normalize_key("./assets/models/../fox.glb"), "assets/fox.glb");
//! SkinnedModelAsset::clear_cache();
//! assert_eq!(SkinnedModelAsset::get_cached_count(), 0);
//! ```
//==============================================================================

//==============================================================================
// 포함 모듈 목록.
//==============================================================================
use crate::core::glcontext::{GlContext, GlContextIdentity};
use crate::core::graphic::{GlBuffer, GlVertexArray};
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::litmaterial::LitMaterial;
use crate::graphics3d::skinnedmodel::{AnimationClip, Drawable, Skin, SkinnedModelNode};
use crate::graphics3d::skinnedmodelmesh::{DrawableOutline, JointBounds};
use std::cell::{Cell, OnceCell, Ref, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

//==============================================================================
// 전역 변수 목록.
//==============================================================================
thread_local! {
	/// 자산 캐시. ((자산 키, 캐시 자리) → 자산)
	static ASSET_CACHE_TABLE: RefCell<HashMap<(String, AssetCacheOwner), Rc<SkinnedModelAsset>>> = RefCell::new(HashMap::new());
	/// 캐시에 넣은 차례를 주는 셈. (같은 키의 자산이 여럿일 때 먼저 넣은 것을 고른다)
	static NEXT_REGISTER_SERIAL: Cell<u64> = const { Cell::new(1) };
}

//==============================================================================
/// 자산의 캐시 자리. (셰이더 프로그램마다 하나, 렌더러 없이 읽은 자산은 컨텍스트마다 하나)
//==============================================================================
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum AssetCacheOwner {
	/// 셰이더 프로그램의 주소.
	ShaderProgram(usize),
	/// 올린 컨텍스트. (상태 캐시를 걸지 않은 컨텍스트면 None)
	Context(Option<GlContextIdentity>),
}

//==============================================================================
/// 셰이더 프로그램의 캐시 자리. (자산이 Rc 를 쥐고 있어 자산이 캐시에 있는 동안 주소가 바뀌지 않는다)
//==============================================================================
fn read_shader_program_owner(shader_program: &Rc<ShaderProgram>) -> AssetCacheOwner {
	AssetCacheOwner::ShaderProgram(Rc::as_ptr(shader_program) as *const () as usize)
}

//==============================================================================
/// 자산에 넣을 자료. (SkinnedModel::upload_meshes_and_materials 가 올린 뒤 채운다, 원본 생성자의 content 객체)
///
/// # 예제
/// 자료의 루트 노드 수 읽기 (자료는 SkinnedModel::upload_meshes_and_materials 가 채운다)
/// ```rust
/// use vanilla::SkinnedModelAssetContent;
///
/// fn read_root_count(content: &SkinnedModelAssetContent) -> usize {
/// 	content.root_node_indices.len()
/// }
/// let _ = read_root_count;
/// ```
//==============================================================================

pub struct SkinnedModelAssetContent {
	/// 원형 드로어블 목록. (인스턴스는 이것을 베껴 버퍼와 머티리얼 원형을 나눠 쓴다)
	pub drawable_list: Vec<Drawable>,
	/// 머티리얼 원형 목록. (기본 머티리얼이 마지막, 마지막 인스턴스가 destroy 할 때 지운다)
	pub material_list: Vec<Rc<LitMaterial>>,
	/// 노드 원형 목록. (올릴 때의 노드)
	pub node_list: Vec<SkinnedModelNode>,
	/// 루트 노드 번호 목록.
	pub root_node_indices: Vec<usize>,
	/// 스킨 원형 목록.
	pub skin_list: Vec<Skin>,
	/// 애니메이션 클립 목록. (인스턴스가 모두 같은 목록을 나눠 쓴다)
	pub animation_list: Rc<RefCell<Vec<AnimationClip>>>,
	/// 정점, 인덱스 버퍼와 모프 텍스처의 GPU 바이트 수.
	pub buffer_byte_count: usize,
}

//==============================================================================
/// 스킨드 모델 자산. (같은 파일에서 지은 모델 인스턴스들이 나눠 쓰는 풀린 자료와 GPU 자원, 참조 수로 수명을 센다)
///
/// # 예제
/// 받은 모델을 열 마리로 늘리고 자산 하나를 나눠 쓰는지 보기
/// ```rust,no_run
/// use vanilla::{SkinnedModel, SkinnedModelAsset};
///
/// fn spawn_herd(gl: &vanilla::GlContext, source_model: &SkinnedModel) -> Result<Vec<SkinnedModel>, String> {
/// 	let mut model_list = Vec::new();
/// 	for _ in 0..10 {
/// 		model_list.push(source_model.create_instance()?);
/// 	}
/// 	let skinned_model_asset = source_model.get_asset().ok_or("no asset")?;
/// 	assert_eq!(skinned_model_asset.get_reference_count(), 11);
/// 	println!("{} bytes on GPU", skinned_model_asset.get_gpu_byte_count());
/// 	let _ = gl;
/// 	Ok(model_list)
/// }
/// ```
//==============================================================================
pub struct SkinnedModelAsset {
	/// 머티리얼이 참조하는 셰이더 프로그램. (렌더러 없이 읽었으면 비어 있다가, 렌더러가 찾아 쓰면 그 렌더러의 것)
	shader_program: OnceCell<Rc<ShaderProgram>>,
	/// 올린 컨텍스트. (상태 캐시를 걸지 않은 컨텍스트면 None)
	context_identity: Option<GlContextIdentity>,
	/// 캐시에 넣은 차례.
	register_serial: Cell<u64>,
	key: RefCell<Option<String>>,
	reference_count: Cell<usize>,
	is_destroyed: Cell<bool>,
	drawable_list: RefCell<Vec<Drawable>>,
	material_list: RefCell<Vec<Rc<LitMaterial>>>,
	node_list: Vec<SkinnedModelNode>,
	root_node_indices: Vec<usize>,
	skin_list: Vec<Skin>,
	animation_list: Rc<RefCell<Vec<AnimationClip>>>,
	buffer_byte_count: usize,
	/// 표준이 아닌 꼭짓점 꼴의 버텍스 어레이. ((원형 드로어블의 버텍스 어레이, 꼴 열쇠, 그 꼴로 지은 버텍스 어레이), SkinnedModel::read_drawable_vertex_array 가 처음 쓸 때 짓는다)
	layout_vertex_array_list: RefCell<Vec<(GlVertexArray, String, GlVertexArray)>>,
	/// 공통 그리기 길의 값 하나짜리 어트리뷰트 버퍼. (드로어블의 버텍스 어레이가 모두 같이 쓴다, 없으면 None)
	constant_attribute_buffer: Cell<Option<GlBuffer>>,
	/// 그 버퍼에 담은 줄 수. (한 번에 그릴 인스턴스가 늘면 늘린다, reserve_constant_attributes)
	constant_row_count: Arc<AtomicUsize>,
	/// 드로어블마다 관절의 바인드 자세 경계와 모프가 옮길 수 있는 길이. (인스턴스가 모두 같이 쓴다)
	bind_bounds_list: RefCell<Rc<Vec<(JointBounds, f64)>>>,
	/// 드로어블마다의 바깥선 껍데기. (껍데기를 지은 자산이 아니면 비어 있다)
	outline_list: RefCell<Vec<Option<DrawableOutline>>>,
}

impl SkinnedModelAsset {
	//==============================================================================
	/// 생성. (SkinnedModel::upload_meshes_and_materials 가 올린 뒤 짓는다, 참조 수 1)
	///
	/// # 인자
	/// - `shader_program`: 버텍스 어레이와 머티리얼이 쓰는 셰이더 프로그램.
	/// - `content`: 나눠 쓸 자료. (드로어블은 원형으로 두고 인스턴스가 베낀다)
	///
	/// # 돌려줌
	/// 참조 수 1, 캐시 밖의 자산.
	//==============================================================================
	pub fn new(shader_program: Rc<ShaderProgram>, content: SkinnedModelAssetContent) -> SkinnedModelAsset {
		let context_identity = shader_program.get_context_identity();
		SkinnedModelAsset::create(OnceCell::from(shader_program), context_identity, content)
	}

	//==============================================================================
	/// 렌더러 없이 생성. (셰이더 프로그램 없음, 참조 수 1, 원본 생성자의 shaderProgram 이 null)
	//==============================================================================
	pub(crate) fn create_without_shader_program(gl: &GlContext, content: SkinnedModelAssetContent) -> SkinnedModelAsset {
		SkinnedModelAsset::create(OnceCell::new(), gl.read_identity(), content)
	}

	//==============================================================================
	/// 생성 본문.
	//==============================================================================
	fn create(shader_program: OnceCell<Rc<ShaderProgram>>, context_identity: Option<GlContextIdentity>, content: SkinnedModelAssetContent) -> SkinnedModelAsset {
		SkinnedModelAsset {
			shader_program,
			context_identity,
			register_serial: Cell::new(0),
			key: RefCell::new(None),
			reference_count: Cell::new(1),
			is_destroyed: Cell::new(false),
			drawable_list: RefCell::new(content.drawable_list),
			material_list: RefCell::new(content.material_list),
			node_list: content.node_list,
			root_node_indices: content.root_node_indices,
			skin_list: content.skin_list,
			animation_list: content.animation_list,
			buffer_byte_count: content.buffer_byte_count,
			layout_vertex_array_list: RefCell::new(Vec::new()),
			constant_attribute_buffer: Cell::new(None),
			constant_row_count: Arc::new(AtomicUsize::new(1)),
			bind_bounds_list: RefCell::new(Rc::new(Vec::new())),
			outline_list: RefCell::new(Vec::new()),
		}
	}

	//==============================================================================
	/// 자산 키 정규화. (역슬래시를 / 로, "." 과 ".." 마디를 풀고 빈 마디를 줄인다, 앞의 "주소틀://" 과 뒤의 ?, # 은 그대로)
	/// - 같은 파일을 "./a/b.glb", "a/c/../b.glb" 처럼 다르게 적어도 같은 키가 되게 한다. 기준 주소로 절대 주소를 만들지는 않는다.
	///
	/// # 인자
	/// - `path`: 자산 주소나 이름.
	///
	/// # 돌려줌
	/// 정규화한 키.
	///
	/// # 예제
	/// 다르게 적은 같은 경로
	/// ```rust
	/// use vanilla::SkinnedModelAsset;
	///
	/// assert_eq!(SkinnedModelAsset::normalize_key("./assets/models/../fox.glb"), "assets/fox.glb");
	/// assert_eq!(SkinnedModelAsset::normalize_key("assets\\fox.glb"), "assets/fox.glb");
	/// assert_eq!(SkinnedModelAsset::normalize_key("https://example.com/a/./b/../fox.glb?v=2"), "https://example.com/a/fox.glb?v=2");
	/// ```
	//==============================================================================
	pub fn normalize_key(path: &str) -> String {
		let replaced_path = path.replace('\\', "/");
		let (mut text, suffix) = match replaced_path.find(['?', '#']) {
			Some(suffix_index) => {
				(replaced_path[..suffix_index].to_string(), replaced_path[suffix_index..].to_string())
			}
			None => {
				(replaced_path.clone(), String::new())
			}
		};
		let mut prefix = String::new();
		if let Some(scheme_length) = find_scheme_prefix_length(&text) {
			prefix = text[..scheme_length].to_string();
			text = text[scheme_length..].to_string();
		}
		else if text.starts_with('/') {
			prefix = String::from("/");
		}
		let mut segment_list: Vec<&str> = Vec::new();
		for segment in text.split('/') {
			if segment.is_empty() || segment == "." {
				continue;
			}
			if segment == ".." && segment_list.last().is_some_and(|last_segment| *last_segment != "..") {
				segment_list.pop();
				continue;
			}
			segment_list.push(segment);
		}
		let joined_path = segment_list.join("/");
		if !prefix.is_empty() && prefix != "/" && !joined_path.is_empty() {
			return format!("{}/{}{}", prefix, joined_path, suffix);
		}
		format!("{}{}{}", prefix, joined_path, suffix)
	}

	//==============================================================================
	/// 캐시에서 찾기. (셰이더 프로그램과 키가 같고 살아 있는 자산)
	/// - 없고 같은 컨텍스트에 렌더러 없이 읽은 자산이 있으면 그 자산과 머티리얼 원형에 이 셰이더 프로그램을 붙여 준다. (다시 올리지 않는다)
	///
	/// # 인자
	/// - `asset_key`: 자산 키. (normalize_key 로 정규화한다)
	/// - `shader_program`: 모델을 그릴 셰이더 프로그램. (렌더러의 get_shader_program)
	///
	/// # 돌려줌
	/// 찾은 자산. (없으면 None)
	//==============================================================================
	pub fn find(asset_key: &str, shader_program: &Rc<ShaderProgram>) -> Option<Rc<SkinnedModelAsset>> {
		let normalized_key = SkinnedModelAsset::normalize_key(asset_key);
		let cache_key = (normalized_key.clone(), read_shader_program_owner(shader_program));
		let cached_asset = ASSET_CACHE_TABLE.with(|asset_cache_table| asset_cache_table.borrow().get(&cache_key).cloned());
		cached_asset.or_else(|| SkinnedModelAsset::adopt_plain_asset(&normalized_key, shader_program))
	}

	//==============================================================================
	/// 렌더러 없이 캐시에서 찾기. (어느 렌더러로 올렸든 같은 컨텍스트에서 키가 같은 살아 있는 자산, 원본 find 에 셰이더 프로그램을 주지 않은 것)
	/// - 렌더러 없이 읽은 것이 먼저이고, 그 다음은 먼저 넣은 것이다. 컨텍스트를 잃기 전에 올린 것은 빼고 찾는다.
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트. (graphic.get_gl())
	/// - `asset_key`: 자산 키. (normalize_key 로 정규화한다)
	///
	/// # 돌려줌
	/// 찾은 자산. (없으면 None)
	///
	/// # 예제
	/// 번들에서 꺼낸 바이트로 지은 모델을 렌더러 없이 이름으로 나눠 쓰기
	/// ```rust,no_run
	/// use vanilla::{SkinnedModel, SkinnedModelAsset};
	///
	/// fn load_named_model(gl: &vanilla::GlContext, bytes: &[u8]) -> Result<SkinnedModel, String> {
	/// 	if let Some(found_asset) = SkinnedModelAsset::find_without_renderer(gl, "fox") {
	/// 		return SkinnedModel::create_from_asset(&found_asset);
	/// 	}
	/// 	let skinned_model = SkinnedModel::load_from_bytes_without_renderer(gl, bytes)?;
	/// 	SkinnedModelAsset::register("fox", skinned_model.get_asset().ok_or("no asset")?)?;
	/// 	Ok(skinned_model)
	/// }
	/// ```
	//==============================================================================
	pub fn find_without_renderer(gl: &GlContext, asset_key: &str) -> Option<Rc<SkinnedModelAsset>> {
		let context_identity = gl.read_identity()?;
		let normalized_key = SkinnedModelAsset::normalize_key(asset_key);
		ASSET_CACHE_TABLE.with(|asset_cache_table| {
			let asset_cache_table = asset_cache_table.borrow();
			let matched_assets = asset_cache_table.iter().filter(|((key, _), asset)| *key == normalized_key && asset.context_identity == Some(context_identity)).map(|(_, asset)| asset);
			matched_assets.min_by_key(|asset| (asset.shader_program.get().is_some(), asset.register_serial.get())).cloned()
		})
	}

	//==============================================================================
	/// 렌더러 없이 읽은 자산에 셰이더 프로그램 붙이기. (같은 컨텍스트에 있으면 머티리얼 원형까지 그 프로그램을 참조하게 하고 그 프로그램의 자산으로 옮긴다, 원본 #adoptPlainAsset)
	//==============================================================================
	fn adopt_plain_asset(normalized_key: &str, shader_program: &Rc<ShaderProgram>) -> Option<Rc<SkinnedModelAsset>> {
		let context_identity = shader_program.get_context_identity()?;
		let cache_key = (String::from(normalized_key), AssetCacheOwner::Context(Some(context_identity)));
		let asset = ASSET_CACHE_TABLE.with(|asset_cache_table| asset_cache_table.borrow().get(&cache_key).cloned())?;
		asset.remove_from_cache();
		let _ = asset.shader_program.set(shader_program.clone());
		for material in asset.material_list.borrow().iter() {
			material.adopt_shader_program(shader_program);
		}
		SkinnedModelAsset::register(normalized_key, &asset).ok()?;
		Some(asset)
	}

	//==============================================================================
	/// 캐시의 자리. (셰이더 프로그램, 렌더러 없이 읽었으면 올린 컨텍스트)
	//==============================================================================
	fn read_cache_owner(&self) -> AssetCacheOwner {
		match self.shader_program.get() {
			Some(shader_program) => {
				read_shader_program_owner(shader_program)
			}
			None => {
				AssetCacheOwner::Context(self.context_identity)
			}
		}
	}

	//==============================================================================
	/// 캐시에 넣기. (자산에 키를 붙인다. 같은 자리에 있던 자산은 캐시에서만 빠지고 쓰던 인스턴스는 그대로 쓴다)
	///
	/// # 인자
	/// - `asset_key`: 자산 키. (normalize_key 로 정규화한다)
	/// - `asset`: 넣을 자산.
	///
	/// # 돌려줌
	/// 넣었으면 Ok. 지워진 자산이면 Err.
	///
	/// # 예제
	/// 번들에서 꺼낸 바이트로 지은 모델을 이름으로 나눠 쓰기
	/// ```rust,no_run
	/// use vanilla::{SkinnedModel, SkinnedModelAsset, SkinnedModelRenderer};
	///
	/// fn load_named_model(gl: &vanilla::GlContext, bytes: &[u8], skinned_model_renderer: &SkinnedModelRenderer) -> Result<SkinnedModel, String> {
	/// 	if let Some(found_asset) = SkinnedModelAsset::find("fox", &skinned_model_renderer.get_shader_program()) {
	/// 		return SkinnedModel::create_from_asset(&found_asset);
	/// 	}
	/// 	let skinned_model = SkinnedModel::load_from_bytes(gl, bytes, skinned_model_renderer)?;
	/// 	SkinnedModelAsset::register("fox", skinned_model.get_asset().ok_or("no asset")?)?;
	/// 	Ok(skinned_model)
	/// }
	/// ```
	//==============================================================================
	pub fn register(asset_key: &str, asset: &Rc<SkinnedModelAsset>) -> Result<(), String> {
		if asset.is_destroyed() {
			return Err(String::from("SkinnedModelAsset: destroyed asset cannot be registered."));
		}
		let normalized_key = SkinnedModelAsset::normalize_key(asset_key);
		let cache_key = (normalized_key.clone(), asset.read_cache_owner());
		let previous_key = asset.key.borrow().clone();
		if previous_key.as_deref().is_some_and(|previous_key| previous_key != normalized_key) {
			asset.remove_from_cache();
		}
		let previous_asset = ASSET_CACHE_TABLE.with(|asset_cache_table| asset_cache_table.borrow_mut().insert(cache_key, asset.clone()));
		if let Some(previous_asset) = previous_asset {
			if !Rc::ptr_eq(&previous_asset, asset) {
				*previous_asset.key.borrow_mut() = None;
			}
		}
		*asset.key.borrow_mut() = Some(normalized_key);
		asset.register_serial.set(NEXT_REGISTER_SERIAL.with(|next_register_serial| next_register_serial.replace(next_register_serial.get() + 1)));
		Ok(())
	}

	//==============================================================================
	/// 캐시 비우기. (모든 자산을 캐시에서 뺀다. 쓰던 인스턴스는 그대로 그리고, 마지막 인스턴스가 destroy 할 때 GPU 자원이 지워진다)
	/// - 다음 받기는 파일을 새로 풀어 새 자산을 짓는다.
	///
	/// # 예제
	/// 판을 바꿀 때 캐시를 비우기
	/// ```rust
	/// use vanilla::SkinnedModelAsset;
	///
	/// SkinnedModelAsset::clear_cache();
	/// assert_eq!(SkinnedModelAsset::get_cached_count(), 0);
	/// ```
	//==============================================================================
	pub fn clear_cache() {
		let asset_list: Vec<Rc<SkinnedModelAsset>> = ASSET_CACHE_TABLE.with(|asset_cache_table| asset_cache_table.borrow_mut().drain().map(|(_, asset)| asset).collect());
		for asset in asset_list {
			*asset.key.borrow_mut() = None;
		}
	}

	//==============================================================================
	/// 캐시에 든 자산 수. (모든 셰이더 프로그램 합)
	///
	/// # 돌려줌
	/// 캐시에 든 자산 수.
	//==============================================================================
	pub fn get_cached_count() -> usize {
		ASSET_CACHE_TABLE.with(|asset_cache_table| asset_cache_table.borrow().len())
	}

	//==============================================================================
	/// 참조 늘리기. (인스턴스가 자산을 나눠 쓰기 시작할 때, SkinnedModel::create_from_asset 이 부른다)
	///
	/// # 돌려줌
	/// 늘렸으면 Ok. 지워진 자산이면 Err.
	//==============================================================================
	pub fn retain(&self) -> Result<(), String> {
		if self.is_destroyed.get() {
			return Err(String::from("SkinnedModelAsset: asset already destroyed."));
		}
		self.reference_count.set(self.reference_count.get() + 1);
		Ok(())
	}

	//==============================================================================
	/// 참조 줄이기. (인스턴스가 destroy 할 때, 0 이 되면 GPU 자원을 지우고 캐시에서 빠진다)
	///
	/// # 인자
	/// - `gl`: 자원을 지은 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 이번에 자원을 지웠으면 true.
	//==============================================================================
	pub fn release(&self, gl: &GlContext) -> bool {
		if self.is_destroyed.get() {
			return false;
		}
		let reference_count = self.reference_count.get().saturating_sub(1);
		self.reference_count.set(reference_count);
		if reference_count > 0 {
			return false;
		}
		self.remove_from_cache();
		self.destroy_resources(gl);
		true
	}

	//==============================================================================
	/// 캐시에서 이 자산 빼기. (같은 자리에 다른 자산이 들어 있으면 건드리지 않는다)
	//==============================================================================
	fn remove_from_cache(&self) {
		let key = self.key.borrow_mut().take();
		if let Some(key) = key {
			let cache_key = (key, self.read_cache_owner());
			// 캐시가 든 Rc 는 빌림이 끝난 뒤 놓는다. (마지막 Rc 면 이 자산이 지워져 빌림이 겹치지 않게)
			let removed_asset = ASSET_CACHE_TABLE.with(|asset_cache_table| {
				let mut asset_cache_table = asset_cache_table.borrow_mut();
				let is_self = asset_cache_table.get(&cache_key).is_some_and(|cached_asset| std::ptr::eq(Rc::as_ptr(cached_asset), self));
				if is_self {
					asset_cache_table.remove(&cache_key)
				}
				else {
					None
				}
			});
			drop(removed_asset);
		}
	}

	//==============================================================================
	/// GPU 자원 지우기. (원형 드로어블의 버텍스 어레이, 버퍼, 모프 텍스처, 바깥선 껍데기와 머티리얼 원형의 텍스처)
	//==============================================================================
	fn destroy_resources(&self, gl: &GlContext) {
		for (_source_vertex_array, _layout_key, vertex_array) in self.layout_vertex_array_list.borrow_mut().drain(..) {
			gl.delete_device_vertex_input(vertex_array);
		}
		for drawable in self.drawable_list.borrow_mut().drain(..) {
			gl.delete_device_vertex_input(drawable.vertex_array);
			for vertex_buffer in drawable.vertex_buffer_list.iter() {
				gl.delete_device_buffer(*vertex_buffer);
			}
			if let Some(index_buffer) = drawable.index_buffer {
				gl.delete_device_buffer(index_buffer);
			}
			if let Some(morph_texture) = drawable.morph_texture {
				gl.delete_device_texture(morph_texture);
			}
		}
		for outline in self.outline_list.borrow_mut().drain(..).flatten() {
			gl.delete_device_vertex_input(outline.vertex_array);
			gl.delete_device_buffer(outline.buffer);
			gl.delete_device_buffer(outline.index_buffer);
			if let Some(morph_texture) = outline.morph_texture {
				gl.delete_device_texture(morph_texture);
			}
		}
		if let Some(constant_attribute_buffer) = self.constant_attribute_buffer.take() {
			gl.delete_device_buffer(constant_attribute_buffer);
		}
		for material in self.material_list.borrow_mut().drain(..) {
			material.destroy(gl);
		}
		self.is_destroyed.set(true);
	}

	//==============================================================================
	/// 공통 그리기 길의 자료 넣기. (SkinnedModel::upload_meshes_and_materials 가 자산을 지은 바로 뒤에 부른다, 원본은 생성자의 content 와 드로어블이 든다)
	//==============================================================================
	pub(crate) fn set_drawable_mesh_content(&self, constant_attribute_buffer: GlBuffer, bind_bounds_list: Vec<(JointBounds, f64)>, outline_list: Vec<Option<DrawableOutline>>) {
		self.constant_attribute_buffer.set(Some(constant_attribute_buffer));
		*self.bind_bounds_list.borrow_mut() = Rc::new(bind_bounds_list);
		*self.outline_list.borrow_mut() = outline_list;
	}

	//==============================================================================
	/// 값 하나짜리 어트리뷰트 버퍼 반환. (SkinnedModel 이 드로어블의 공통 길 모형을 지을 때 쓴다, 없거나 지워졌으면 None)
	//==============================================================================
	pub(crate) fn get_constant_attribute_buffer(&self) -> Option<GlBuffer> {
		self.constant_attribute_buffer.get()
	}

	//==============================================================================
	/// 값 하나짜리 어트리뷰트 버퍼에 담은 줄 수 반환. (드로어블의 공통 길 모형이 나눠 쥔다)
	//==============================================================================
	pub(crate) fn get_constant_row_count(&self) -> Arc<AtomicUsize> {
		Arc::clone(&self.constant_row_count)
	}

	//==============================================================================
	/// 드로어블마다의 바깥선 껍데기 반환. (껍데기를 지은 자산이 아니면 비어 있다)
	//==============================================================================
	pub(crate) fn get_outline_list(&self) -> Vec<Option<DrawableOutline>> {
		self.outline_list.borrow().clone()
	}

	//==============================================================================
	/// 드로어블마다 관절의 바인드 자세 경계와 모프가 옮길 수 있는 길이 반환.
	//==============================================================================
	pub(crate) fn get_bind_bounds_list(&self) -> Rc<Vec<(JointBounds, f64)>> {
		self.bind_bounds_list.borrow().clone()
	}

	//==============================================================================
	/// 자산 키 반환.
	///
	/// # 돌려줌
	/// 캐시에 넣은 키. (넣지 않았거나 캐시에서 빠졌으면 None)
	//==============================================================================
	pub fn get_key(&self) -> Option<String> {
		self.key.borrow().clone()
	}

	//==============================================================================
	/// 참조 수 반환. (이 자산을 나눠 쓰는 살아 있는 인스턴스 수)
	///
	/// # 돌려줌
	/// 참조 수. (지워졌으면 0)
	//==============================================================================
	pub fn get_reference_count(&self) -> usize {
		self.reference_count.get()
	}

	//==============================================================================
	/// 지워졌는지.
	///
	/// # 돌려줌
	/// 마지막 인스턴스가 destroy 해 GPU 자원을 지웠으면 true.
	//==============================================================================
	pub fn is_destroyed(&self) -> bool {
		self.is_destroyed.get()
	}

	//==============================================================================
	/// GPU 바이트 수. (정점, 인덱스 버퍼와 모프 텍스처와 머티리얼 원형 텍스처, 밉맵 포함, 인스턴스 수와 상관없이 한 벌)
	///
	/// # 돌려줌
	/// 이 자산이 GPU 에 올린 바이트 수. (지워졌으면 0)
	//==============================================================================
	pub fn get_gpu_byte_count(&self) -> usize {
		if self.is_destroyed.get() {
			return 0;
		}
		let texture_byte_count: usize = self.material_list.borrow().iter().map(|material| material.get_texture_byte_count()).sum();
		self.buffer_byte_count + texture_byte_count
	}

	//==============================================================================
	/// 셰이더 프로그램 반환.
	///
	/// # 돌려줌
	/// 머티리얼이 참조하는 셰이더 프로그램.
	///
	/// # Panics
	/// 렌더러 없이 읽었고 아직 렌더러가 찾아 쓰지 않은 자산이면 패닉한다. (셰이더 프로그램이 없다, 원본은 null)
	//==============================================================================
	pub fn get_shader_program(&self) -> &Rc<ShaderProgram> {
		self.shader_program.get().expect("SkinnedModelAsset: 렌더러 없이 읽은 자산에는 셰이더 프로그램이 없다")
	}

	//==============================================================================
	/// 셰이더 프로그램 찾기. (렌더러 없이 읽었으면 None)
	//==============================================================================
	pub(crate) fn find_shader_program(&self) -> Option<&Rc<ShaderProgram>> {
		self.shader_program.get()
	}

	//==============================================================================
	/// 원형 드로어블 목록 반환. (인스턴스는 이것을 베껴 버퍼와 머티리얼 원형을 나눠 쓴다)
	///
	/// # 돌려줌
	/// 원형 드로어블 목록. (지워졌으면 비어 있다)
	//==============================================================================
	pub fn get_drawable_list(&self) -> Ref<'_, Vec<Drawable>> {
		self.drawable_list.borrow()
	}

	//==============================================================================
	/// 머티리얼 원형 목록 반환. (기본 머티리얼이 마지막, 이 자산이 지었고 마지막 인스턴스가 destroy 할 때 지운다)
	///
	/// # 돌려줌
	/// 머티리얼 원형 목록. (sharedMaterial, 값을 바꾸면 이 자산을 쓰는 모든 인스턴스가 바뀐다)
	//==============================================================================
	pub fn get_material_list(&self) -> Ref<'_, Vec<Rc<LitMaterial>>> {
		self.material_list.borrow()
	}

	//==============================================================================
	/// 노드 원형 목록 반환. (올릴 때의 노드, 인스턴스는 이것을 베껴 포즈를 따로 든다)
	///
	/// # 돌려줌
	/// 노드 원형 목록.
	//==============================================================================
	pub fn get_node_list(&self) -> &[SkinnedModelNode] {
		&self.node_list
	}

	//==============================================================================
	/// 루트 노드 목록 반환.
	///
	/// # 돌려줌
	/// 루트 노드 번호 목록.
	//==============================================================================
	pub fn get_root_node_indices(&self) -> &[usize] {
		&self.root_node_indices
	}

	//==============================================================================
	/// 스킨 원형 목록 반환. (조인트와 역바인드 행렬을 인스턴스가 베낀다)
	///
	/// # 돌려줌
	/// 스킨 원형 목록.
	//==============================================================================
	pub fn get_skin_list(&self) -> &[Skin] {
		&self.skin_list
	}

	//==============================================================================
	/// 애니메이션 클립 목록 반환. (인스턴스가 모두 같은 목록을 나눠 쓴다, add_animations_from_fbx_* 로 더한 클립도 모두에게 보인다)
	///
	/// # 돌려줌
	/// 나눠 든 클립 목록.
	//==============================================================================
	pub fn get_animation_list(&self) -> &Rc<RefCell<Vec<AnimationClip>>> {
		&self.animation_list
	}

	//==============================================================================
	/// 꼭짓점 꼴의 버텍스 어레이 찾기. (원형 드로어블의 표준 꼴 버텍스 어레이와 꼴 열쇠로, 없으면 None, 원본 findLayoutVertexArray)
	///
	/// # 인자
	/// - `source_vertex_array`: 원형 드로어블의 버텍스 어레이. (인스턴스 드로어블도 같은 것)
	/// - `layout_key`: SkinnedModel::read_vertex_layout 이 낸 꼴의 key.
	///
	/// # 돌려줌
	/// 지어 둔 버텍스 어레이.
	//==============================================================================
	pub(crate) fn find_layout_vertex_array(&self, source_vertex_array: GlVertexArray, layout_key: &str) -> Option<GlVertexArray> {
		self.layout_vertex_array_list.borrow().iter().find(|(source, key, _vertex_array)| *source == source_vertex_array && key == layout_key).map(|(_source, _key, vertex_array)| *vertex_array)
	}

	//==============================================================================
	/// 꼭짓점 꼴의 버텍스 어레이 맡기기. (마지막 인스턴스가 destroy 할 때 같이 지운다, 원본 addLayoutVertexArray)
	///
	/// # 인자
	/// - `source_vertex_array`: 원형 드로어블의 버텍스 어레이.
	/// - `layout_key`: 꼴의 key.
	/// - `vertex_array`: 그 꼴로 지은 버텍스 어레이.
	//==============================================================================
	pub(crate) fn add_layout_vertex_array(&self, source_vertex_array: GlVertexArray, layout_key: String, vertex_array: GlVertexArray) {
		self.layout_vertex_array_list.borrow_mut().push((source_vertex_array, layout_key, vertex_array));
	}
}

//==============================================================================
/// 주소틀 머리 길이. ("주소틀://호스트" 까지, 없으면 None)
//==============================================================================
fn find_scheme_prefix_length(text: &str) -> Option<usize> {
	let scheme_end = text.find("://")?;
	let scheme = &text[..scheme_end];
	let mut scheme_characters = scheme.chars();
	let first_character = scheme_characters.next()?;
	if !first_character.is_ascii_alphabetic() {
		return None;
	}
	if !scheme_characters.all(|character| character.is_ascii_alphanumeric() || character == '+' || character == '.' || character == '-') {
		return None;
	}
	let host_start = scheme_end + 3;
	let host_length = text[host_start..].find('/').unwrap_or(text.len() - host_start);
	Some(host_start + host_length)
}
