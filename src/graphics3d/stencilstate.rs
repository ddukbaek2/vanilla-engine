//==============================================================================
//! 스텐실 상태와 견주기. (vanilla.js graphics3d/stencilstate.js)
//! - CompareFunction: 스텐실 비교와 깊이 비교가 같이 쓰는 견주기 여덟.
//! - StencilOperation: 판의 스텐실 값을 바꾸는 연산 여덟.
//! - StencilState: 그리기 하나가 스텐실을 어떻게 견주고 바꾸는지. 재질(MaterialBase::set_stencil_state)이나 그리기 꼴(ToonDrawOptions 의 stencil_state)에 건다.
//==============================================================================

//==============================================================================
/// 견주기. (스텐실 비교와 깊이 비교가 같이 쓴다, 유니티 CompareFunction, WebGPU GPUCompareFunction 과 같은 여덟)
/// - 스텐실 비교는 (기준값 & 읽기 마스크) 를 왼쪽, (판의 값 & 읽기 마스크) 를 오른쪽에 둔다. Less 는 기준값이 판의 값보다 작으면 통과한다.
/// - 깊이 비교는 그리는 화소의 깊이를 왼쪽, 판의 깊이를 오른쪽에 둔다. Less 는 더 가까우면 통과하고, Greater 는 가려진 자리만 통과한다.
///
/// # 예제
/// 가려진 자리만 그리는 재질
/// ```rust
/// use vanilla::{CompareFunction, ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks::default());
/// material.get_material_base().set_depth_compare(CompareFunction::Greater);
/// assert_eq!(material.get_material_base().get_depth_compare(), CompareFunction::Greater);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompareFunction {
	/// 늘 떨어진다.
	Never,
	/// 왼쪽이 작으면.
	Less,
	/// 같으면.
	Equal,
	/// 왼쪽이 작거나 같으면. (깊이 비교의 처음 값)
	LessEqual,
	/// 왼쪽이 크면.
	Greater,
	/// 다르면.
	NotEqual,
	/// 왼쪽이 크거나 같으면.
	GreaterEqual,
	/// 늘 통과한다. (스텐실 비교의 처음 값)
	Always,
}

impl CompareFunction {
	//==============================================================================
	/// GL 의 열거 값. (원본 readCompareFunctionGlValue, NEVER ~ ALWAYS)
	//==============================================================================
	pub(crate) fn to_gl(self) -> u32 {
		match self {
			CompareFunction::Never => {
				glow::NEVER
			}
			CompareFunction::Less => {
				glow::LESS
			}
			CompareFunction::Equal => {
				glow::EQUAL
			}
			CompareFunction::LessEqual => {
				glow::LEQUAL
			}
			CompareFunction::Greater => {
				glow::GREATER
			}
			CompareFunction::NotEqual => {
				glow::NOTEQUAL
			}
			CompareFunction::GreaterEqual => {
				glow::GEQUAL
			}
			CompareFunction::Always => {
				glow::ALWAYS
			}
		}
	}

	//==============================================================================
	/// 보이는 앞면을 그리지 않는 깊이 비교인지. (원본 HIDDEN_DEPTH_COMPARE_INDEX_LIST, 그리기 줄이 선의 판에서 뺀다)
	//==============================================================================
	pub(crate) fn is_hidden_depth_compare(self) -> bool {
		matches!(self, CompareFunction::Never | CompareFunction::Greater | CompareFunction::NotEqual | CompareFunction::GreaterEqual)
	}
}

//==============================================================================
/// 스텐실 연산. (판의 스텐실 값을 바꾸는 법, 유니티 StencilOp, WebGPU GPUStencilOperation 과 같은 여덟)
///
/// # 예제
/// 지나간 자리의 스텐실에 기준값 쓰기
/// ```rust
/// use vanilla::{StencilOperation, StencilState};
///
/// let stencil_state = StencilState { reference: 3, pass_operation: StencilOperation::Replace, ..StencilState::default() };
/// assert_eq!(stencil_state.pass_operation, StencilOperation::Replace);
/// assert_eq!(stencil_state.fail_operation, StencilOperation::Keep);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StencilOperation {
	/// 그대로 둔다. (처음 값)
	#[default]
	Keep,
	/// 0 으로.
	Zero,
	/// 기준값으로.
	Replace,
	/// 1 을 더한다. (255 에서 멈춤)
	Increment,
	/// 1 을 뺀다. (0 에서 멈춤)
	Decrement,
	/// 비트를 뒤집는다.
	Invert,
	/// 1 을 더한다. (255 다음은 0)
	IncrementWrap,
	/// 1 을 뺀다. (0 다음은 255)
	DecrementWrap,
}

impl StencilOperation {
	//==============================================================================
	/// GL 의 열거 값. (원본 readStencilGlValue, KEEP, ZERO, REPLACE, INCR, DECR, INVERT, INCR_WRAP, DECR_WRAP)
	//==============================================================================
	pub(crate) fn to_gl(self) -> u32 {
		match self {
			StencilOperation::Keep => {
				glow::KEEP
			}
			StencilOperation::Zero => {
				glow::ZERO
			}
			StencilOperation::Replace => {
				glow::REPLACE
			}
			StencilOperation::Increment => {
				glow::INCR
			}
			StencilOperation::Decrement => {
				glow::DECR
			}
			StencilOperation::Invert => {
				glow::INVERT
			}
			StencilOperation::IncrementWrap => {
				glow::INCR_WRAP
			}
			StencilOperation::DecrementWrap => {
				glow::DECR_WRAP
			}
		}
	}
}

//==============================================================================
/// 스텐실 상태. (그리기 하나가 스텐실을 어떻게 견주고 바꾸는지)
/// - 재질(MaterialBase::set_stencil_state)이나 그리기 꼴(ToonDrawOptions 의 stencil_state)에 건다. 둘 다 있으면 그리기 꼴이 먼저다.
/// - 화소마다 (기준값 & 읽기 마스크) 와 (판의 값 & 읽기 마스크) 를 compare 로 견준다.
///   떨어지면 fail_operation, 통과했는데 깊이 시험에 떨어지면 depth_fail_operation, 둘 다 통과하면 pass_operation 으로 판의 값을 바꾼다. 쓰기 마스크의 비트만 바뀐다.
/// - 버린 화소(알파 시험, 디졸브, LOD 교차 페이드 디더)는 스텐실도 바꾸지 않는다. 그림자 깊이 판과 선의 판에는 걸지 않는다.
/// - 판에 스텐실이 있어야 한다. 엔진 화면(창과 엔진 화면 판)은 늘 있고, RenderTarget 과 PostProcessStack 은 생성 옵션 use_stencil 을 켠 것만 있다.
///   스텐실이 없는 판이면 스텐실 없이 그리고 한 번 알린다. (GL 이 스텐실 없는 판에서 늘 통과시키는 것과 같다)
/// - 2D 스텐실 자르기(돌아간 자르기, 둥근 자르기, 바깥 패스 동안의 자르기 사각형) 안의 화면에 바로 그리면 그 스텐실은 자르기 것이라 걸지 않고 한 번 알린다. 그런 자리는 use_stencil 을 켠 판에 그려 얹는다.
/// - 유니티 ShaderLab 의 Stencil { Ref, ReadMask, WriteMask, Comp, Pass, Fail, ZFail } 과 같은 칸이다.
///
/// # 예제
/// 얼굴 자리에 51 을 쓰고, 그 자리에만 그리기
/// ```rust
/// use vanilla::{CompareFunction, StencilOperation, StencilState};
///
/// let face_stencil = StencilState { reference: 51, pass_operation: StencilOperation::Replace, ..StencilState::default() };
/// let inside_face_stencil = StencilState { reference: 51, compare: CompareFunction::Equal, ..StencilState::default() };
/// assert_eq!(face_stencil.compare, CompareFunction::Always);
/// assert_eq!(inside_face_stencil.read_mask, 255);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilState {
	/// 기준값. (기본 0)
	pub reference: u8,
	/// 견주기. (기본 Always)
	pub compare: CompareFunction,
	/// 스텐실과 깊이를 모두 통과했을 때의 연산. (기본 Keep)
	pub pass_operation: StencilOperation,
	/// 스텐실에서 떨어졌을 때의 연산. (기본 Keep)
	pub fail_operation: StencilOperation,
	/// 스텐실은 통과하고 깊이에서 떨어졌을 때의 연산. (기본 Keep)
	pub depth_fail_operation: StencilOperation,
	/// 견주기 앞에 두 값에 곱하는 비트. (기본 255)
	pub read_mask: u8,
	/// 바꿀 수 있는 비트. (기본 255)
	pub write_mask: u8,
}

impl Default for StencilState {
	//==============================================================================
	/// 기본값. (늘 통과하고 아무것도 바꾸지 않는다)
	//==============================================================================
	fn default() -> StencilState {
		StencilState { reference: 0, compare: CompareFunction::Always, pass_operation: StencilOperation::Keep, fail_operation: StencilOperation::Keep, depth_fail_operation: StencilOperation::Keep, read_mask: 255, write_mask: 255 }
	}
}

impl StencilState {
	//==============================================================================
	/// 판을 바꾸는지. (원본 isStencilWriting, 쓰기 마스크가 0 이 아니고 Keep 이 아닌 연산이 있으면)
	//==============================================================================
	pub(crate) fn is_writing(&self) -> bool {
		self.write_mask != 0 && (self.pass_operation != StencilOperation::Keep || self.fail_operation != StencilOperation::Keep || self.depth_fail_operation != StencilOperation::Keep)
	}

	//==============================================================================
	/// 걸 것이 있는 상태만 남기기. (원본 readStencilOperationBits 의 -1, 견줄 것도 바꿀 것도 없으면 None 이라 스텐실을 켜지 않는다)
	//==============================================================================
	pub(crate) fn read_active(stencil_state: Option<StencilState>) -> Option<StencilState> {
		stencil_state.filter(|stencil_state| stencil_state.compare != CompareFunction::Always || stencil_state.is_writing())
	}
}
