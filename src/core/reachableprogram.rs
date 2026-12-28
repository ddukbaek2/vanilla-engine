//==============================================================================
//! 이 실행에서 짓지 않았어도 나중에 지을 수 있는 셰이더 프로그램 적기. (셰이더 적기를 켰을 때만, graphicsdevice/shaderpack/record.rs)
//! - Metal 과 DirectX 12 는 구운 꾸러미에 든 셰이더만 쓴다. 적는 실행에 나오지 않은 상황의 셰이더가 빠지면 그 기능이 통째로 그려지지 않는다.
//!   그래서 엔진은 지은 것만이 아니라, 게임이 고르지 않아도 갈리는 것을 함께 적는다.
//!
//! | 무엇이 가르나 | 누가 적나 |
//! |---|---|
//! | 창의 크기와 비, 렌더 배율, 화면의 멀티샘플, 기계의 한도(텍스처 칸 수, 실수 판, 뒤에서 짓기) | 여기에 적는다 |
//! | 품질 설정의 단계와 항목 (QualitySettings, 하는 사람이 실행 중에 바꾼다) | 여기에 적는다 |
//! | 게임의 내용 (재질의 기능, 빛의 꼴, 켠 효과) | 적는 실행이 보여 준 것만이다. 다만 보여 준 것이 위의 둘 때문에 달라지는 꼴은 여기에 적는다 |
//!
//! 셰이더를 새로 짓는 사람이 할 일
//! - 클래스를 지을 때 함께 짓고 갈래가 없으면 할 일이 없다. (지을 때 적힌다)
//! - 품질이나 창의 크기나 기계의 한도를 보고 짓거나, 처음 쓸 때 짓는 것이면 그 클래스를 짓는 자리에서 note_once 로 적는다. 다른 클래스의 품질 항목이 켜는 것이면 그 클래스가 적는다.
//! - 렌더러의 변형이면 그리기마다 품질의 값 한 벌씩을 걸어 보며 같은 셈으로 변형을 골라 적는다. (ToonRenderer::note_reachable_solid 와 note_reachable_mesh, SkinnedModelRenderer::note_reachable_variants)
//!   새 품질 항목이 변형을 가르면 그 렌더러의 값 한 벌(ToonQualityState, LightQualityState)에 칸을 더한다.
//! - 빠뜨리면 reachableprogramtests.rs 가 잡는다. 지은 것이 처음에 적힌 것 안에 드는지와, 프로그램을 짓는 자리의 수를 본다.
//!
//! 적기를 켜지 않은 게임에서는 켰는지 묻는 것 말고 하는 일이 없다. 웹 판은 그 물음이 늘 거짓인 상수라 아래의 부름이 모두 빠진다.
//==============================================================================
use crate::graphics3d::shader::{Shader, ShaderProgramRequest};
#[cfg(not(target_arch = "wasm32"))]
use std::cell::{Cell, RefCell};
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;
use std::hash::Hash;

//==============================================================================
/// 이 실행에서 켜지지 않았어도 켜질 수 있다고 알려진 것. (켜는 쪽과 그것으로 변형을 고르는 렌더러가 서로를 모를 때)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum ReachableFeature {
	/// 모서리 어둠을 받는 몸. (품질 항목 AmbientOcclusion, 후처리가 알린다)
	AmbientOcclusion = 1,
	/// 모서리 어둠의 색을 받는 몸. (후처리가 색이나 다중 반사를 정했을 때)
	AmbientOcclusionColor = 2,
	/// 화면 공간 반사가 바꿀 몫을 적는 몸. (품질 항목 ScreenSpaceReflection, 그리기 줄이 알린다)
	ScreenReflection = 4,
	/// 캐릭터 칸이 있는 그림자 판을 받는 몸. (품질 항목 CharacterShadowResolution, 그림자 판이 알린다)
	CharacterShadow = 8,
	/// LOD 교차 페이드. (단계가 바뀌는 거리가 품질 항목 LodBias 를 따른다, LodGroup 이 알린다)
	LodFade = 16,
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
	/// 이미 적은 것의 열쇠. (GL 을 부르는 스레드)
	static NOTED_KEY_SET: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
	/// 켜질 수 있다고 알려진 것. (ReachableFeature 의 비트 합)
	static REACHABLE_FEATURE_MASK: Cell<u32> = const { Cell::new(0) };
}

//==============================================================================
/// 셰이더 적기를 켰는지. (웹은 늘 거짓)
//==============================================================================
#[cfg(target_arch = "wasm32")]
#[inline(always)]
pub(crate) const fn is_recording() -> bool {
	false
}

//==============================================================================
/// 셰이더 적기를 켰는지. (그리기마다 물어도 될 만큼 가볍다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
#[inline]
pub(crate) fn is_recording() -> bool {
	#[cfg(test)]
	if capture::is_noting() {
		return true;
	}
	crate::core::graphicsdevice::shaderpack::record::is_recording_reachable()
}

//==============================================================================
/// 열쇠를 해시로.
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn hash_key(key: &impl Hash) -> u64 {
	use std::hash::Hasher;
	let mut hasher = std::hash::DefaultHasher::new();
	key.hash(&mut hasher);
	hasher.finish()
}

//==============================================================================
/// 처음 보는 열쇠인지. (처음이면 기억한다, 적기를 켜지 않았으면 늘 거짓)
///
/// # 인자
/// - `key`: 적을 것을 가르는 값. (다른 자리의 것과 겹치지 않게 자리의 이름을 함께 넣는다)
//==============================================================================
#[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
pub(crate) fn is_first_note(key: &impl Hash) -> bool {
	#[cfg(not(target_arch = "wasm32"))]
	if is_recording() {
		return NOTED_KEY_SET.with(|noted_key_set| noted_key_set.borrow_mut().insert(hash_key(key)));
	}
	false
}

//==============================================================================
/// 나중에 지을 수 있는 프로그램 적기. (적기를 켰을 때, 열쇠마다 한 번만)
///
/// # 인자
/// - `key`: 적을 것을 가르는 값. (클래스의 이름과, 글이 달라지는 꼴)
/// - `collect`: 프로그램을 하나씩 적는 함수.
//==============================================================================
pub(crate) fn note_once(key: impl Hash, collect: impl FnOnce(&ReachablePrograms)) {
	if is_recording() && is_first_note(&key) {
		collect(&ReachablePrograms(()));
	}
}

//==============================================================================
/// 켜질 수 있는 것 알리기. (적기를 켰을 때만, 앞서 적은 그리기도 다시 적힌다. 변형의 열쇠에 이 비트가 든다)
//==============================================================================
#[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
pub(crate) fn mark_reachable_feature(feature: ReachableFeature) {
	#[cfg(not(target_arch = "wasm32"))]
	if is_recording() {
		REACHABLE_FEATURE_MASK.with(|mask| mask.set(mask.get() | feature as u32));
	}
}

//==============================================================================
/// 켜질 수 있다고 알려진 것의 비트 합.
//==============================================================================
pub(crate) fn read_reachable_feature_mask() -> u32 {
	#[cfg(not(target_arch = "wasm32"))]
	{
		REACHABLE_FEATURE_MASK.with(Cell::get)
	}
	#[cfg(target_arch = "wasm32")]
	{
		0
	}
}

//==============================================================================
/// 켜질 수 있다고 알려졌는지.
//==============================================================================
pub(crate) fn is_feature_reachable(feature: ReachableFeature) -> bool {
	read_reachable_feature_mask() & feature as u32 != 0
}

//==============================================================================
/// 품질의 값 한 벌의 목록을 항목 하나로 가르기. (있던 것마다 값을 하나씩 건 것으로 바꾼다)
///
/// # 인자
/// - `state_list`: 값 한 벌의 목록.
/// - `value_list`: 그 항목이 가질 수 있는 값.
/// - `set_value`: 값 한 벌에 값을 거는 함수.
//==============================================================================
pub(crate) fn branch_states<State: Copy, Value: Copy>(state_list: &mut Vec<State>, value_list: &[Value], set_value: impl Fn(&mut State, Value)) {
	*state_list = value_list.iter().flat_map(|value| {
		state_list.iter().map(|state| {
			let mut state = *state;
			set_value(&mut state, *value);
			state
		})
	}).collect();
}

//==============================================================================
/// 켜고 끄는 항목이 가질 수 있는 값. (품질을 따르면 둘 다, 게임이 정했으면 지금 값만)
//==============================================================================
pub(crate) fn read_switch_values(is_quality_following: bool, current: bool) -> &'static [bool] {
	match (is_quality_following, current) {
		(true, _) => &[true, false],
		(false, true) => &[true],
		(false, false) => &[false],
	}
}

//==============================================================================
/// 나중에 지을 수 있는 프로그램을 받는 것. (note_once 가 준다)
//==============================================================================
pub(crate) struct ReachablePrograms(());

impl ReachablePrograms {
	//==============================================================================
	/// 두 글로 적기. (글은 지을 때 장치에 주는 것과 바이트까지 같아야 한다, 꾸러미는 글의 해시로 찾는다)
	///
	/// # 인자
	/// - `label`: 지을 때의 이름.
	/// - `vertex_source`, `fragment_source`: 두 셰이더의 글.
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
	pub(crate) fn add(&self, label: &str, vertex_source: &str, fragment_source: &str) {
		#[cfg(test)]
		capture::note_reachable(label, vertex_source, fragment_source);
		#[cfg(not(target_arch = "wasm32"))]
		crate::core::graphicsdevice::shaderpack::record::record_reachable_sources(label, vertex_source, fragment_source);
	}

	//==============================================================================
	/// 화면을 덮는 패스 적기. (FullscreenPass 가 짓는 글 그대로)
	//==============================================================================
	pub(crate) fn add_fullscreen(&self, label: &str, fragment_source: &str) {
		let (vertex_source, fragment_source) = crate::core::fullscreenpass::FullscreenPass::read_program_sources(fragment_source);
		self.add(label, vertex_source, fragment_source);
	}

	//==============================================================================
	/// 셰이더 라이브러리의 요청 하나 적기. (ShaderProgramCache::start_program 이 짓는 글 그대로, 셰이더가 내지 않는 패스면 하는 일이 없다)
	//==============================================================================
	pub(crate) fn add_request(&self, shader: &Shader, request: &ShaderProgramRequest) {
		if let Some(sources) = crate::graphics3d::shaderprogramcache::ShaderProgramCache::read_request_sources(shader, request) {
			self.add(&crate::graphics3d::shaderprogramcache::ShaderProgramCache::describe_request(shader, request), &sources.vertex_shader, &sources.fragment_shader);
		}
	}
}

//==============================================================================
/// 시험이 적힌 것과 지은 것을 받아 보는 자리. (폴더에 쓰지 않고 적기를 켠 것처럼 돈다)
//==============================================================================
#[cfg(test)]
pub(crate) mod capture {
	use super::{NOTED_KEY_SET, REACHABLE_FEATURE_MASK};
	use std::cell::{Cell, RefCell};
	use std::collections::HashMap;

	/// 두 셰이더의 글. (정점, 조각)
	pub(crate) type SourcePair = (String, String);

	//==============================================================================
	/// 받아 둔 것.
	//==============================================================================
	#[derive(Default)]
	pub(crate) struct ProgramCapture {
		/// 나중에 지을 수 있다고 적은 것과 그 이름.
		pub(crate) reachable_table: HashMap<SourcePair, String>,
		/// 장치에 지어 달라고 한 것과 그 이름. (처음 지은 차례)
		pub(crate) built_list: Vec<(SourcePair, String)>,
	}

	thread_local! {
		static CAPTURE: RefCell<Option<ProgramCapture>> = const { RefCell::new(None) };
		/// 나중에 지을 수 있는 것까지 받는지.
		static IS_NOTING: Cell<bool> = const { Cell::new(false) };
	}

	//==============================================================================
	/// 나중에 지을 수 있는 것까지 받는 중인지.
	//==============================================================================
	pub(super) fn is_noting() -> bool {
		IS_NOTING.with(Cell::get)
	}

	//==============================================================================
	/// 받기 시작. (앞서 적은 열쇠와 켜질 수 있다고 알려진 것도 잊는다)
	//==============================================================================
	pub(crate) fn begin() {
		NOTED_KEY_SET.with(|noted_key_set| noted_key_set.borrow_mut().clear());
		REACHABLE_FEATURE_MASK.with(|mask| mask.set(0));
		CAPTURE.with(|capture| *capture.borrow_mut() = Some(ProgramCapture::default()));
		IS_NOTING.with(|is_noting| is_noting.set(true));
	}

	//==============================================================================
	/// 여기서부터는 지은 것만 받기. (적기를 켜지 않은 게임처럼 돈다)
	//==============================================================================
	pub(crate) fn watch_built() {
		IS_NOTING.with(|is_noting| is_noting.set(false));
	}

	//==============================================================================
	/// 지금까지 받은 것 꺼내기. (받기는 이어진다)
	//==============================================================================
	pub(crate) fn take() -> ProgramCapture {
		CAPTURE.with(|capture| capture.borrow_mut().as_mut().map(std::mem::take)).expect("받기를 시작하지 않았다")
	}

	//==============================================================================
	/// 받기 끝.
	//==============================================================================
	pub(crate) fn end() {
		IS_NOTING.with(|is_noting| is_noting.set(false));
		CAPTURE.with(|capture| *capture.borrow_mut() = None);
		NOTED_KEY_SET.with(|noted_key_set| noted_key_set.borrow_mut().clear());
		REACHABLE_FEATURE_MASK.with(|mask| mask.set(0));
	}

	//==============================================================================
	/// 나중에 지을 수 있다고 적은 것 받기.
	//==============================================================================
	pub(super) fn note_reachable(label: &str, vertex_source: &str, fragment_source: &str) {
		CAPTURE.with(|capture| {
			if let Some(capture) = capture.borrow_mut().as_mut() {
				capture.reachable_table.entry((String::from(vertex_source), String::from(fragment_source))).or_insert_with(|| String::from(label));
			}
		});
	}

	//==============================================================================
	/// 장치에 지어 달라고 한 것 받기. (record_program 이 부른다)
	//==============================================================================
	pub(crate) fn note_built(label: &str, vertex_source: &str, fragment_source: &str) {
		CAPTURE.with(|capture| {
			if let Some(capture) = capture.borrow_mut().as_mut() {
				capture.built_list.push(((String::from(vertex_source), String::from(fragment_source)), String::from(label)));
			}
		});
	}
}
