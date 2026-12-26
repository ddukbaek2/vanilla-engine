//==============================================================================
//! 셰이더 프로그램.
//! - 글은 GLSL ES 3.00 (#version 300 es) 이다. 짓기, 끝났는지 묻기, 자리 찾기, 지우기는 그래픽 장치가 한다. (GlContext 의 create_device_program 같은 앞단 함수, 데스크탑 GL 3.3 의 머리 바꾸기도 OpenGL 장치 안이다)
//! - 유니폼 / 어트리뷰트 위치는 처음 물을 때 읽어 담아 둔다.
//! - 그래픽 장치에는 프로그램마다 이름을 준다. (오류 글과 GPU 디버그 도구에 나온다) 공개 함수로 지으면 부른 자리(파일 이름:줄)이고, 엔진이 한곳에서 여럿을 지으면 무슨 셰이더인지다. (create_named)
//==============================================================================
use crate::core::glcontext::{GlContext, GlContextIdentity};
use crate::core::graphicsdevice::ProgramDescriptor;
use std::cell::RefCell;
use crate::core::graphicsdevice::gldevice::HandleTable;

/// 엔진이 이름으로 정한 뼈 행렬 유니폼 블록의 이름. (링크한 프로그램에 이 이름의 블록이 있으면 JOINT_BLOCK_BINDING 자리에 묶는다, 원본 JOINT_BLOCK_NAME)
/// - 뼈 행렬 같은 큰 배열은 기본 블록 유니폼 한도(WebGL2 가 보장하는 최솟값 256 칸)에 들지 않아 유니폼 블록으로 넘긴다.
///   (툰 재질 블록 0, 바깥선 블록 1, 프레임 블록 2 는 툰 렌더러가 따로 묶는다)
pub const JOINT_BLOCK_NAME: &str = "JointBlock";
/// 뼈 행렬 유니폼 블록의 바인딩 자리. (원본 JOINT_BLOCK_BINDING)
pub const JOINT_BLOCK_BINDING: u32 = 3;
/// 환경광 유니폼 블록의 이름. (원본 ENVIRONMENT_BLOCK_NAME, 환경맵을 받는 셰이더의 확산 바탕빛과 반사 설정, graphics3d/environmentlight.rs)
pub(crate) const ENVIRONMENT_BLOCK_NAME: &str = "EnvironmentLight";
/// 환경광 유니폼 블록의 바인딩 자리. (원본 ENVIRONMENT_BLOCK_BINDING)
pub(crate) const ENVIRONMENT_BLOCK_BINDING: u32 = 4;
/// 엔진이 이름으로 정한 유니폼 블록. (어느 프로그램이든 링크한 뒤 그 이름의 블록이 있으면 그 자리에 묶는다, 원본 bindKnownBlocks)
const KNOWN_BLOCK_LIST: [(&str, u32); 2] = [(JOINT_BLOCK_NAME, JOINT_BLOCK_BINDING), (ENVIRONMENT_BLOCK_NAME, ENVIRONMENT_BLOCK_BINDING)];

//==============================================================================
/// 참조 프로그램의 쓰임. (원본 ReferenceShaderProgram 의 referenceUse, 공통 길로 그리는 SkinnedModelRenderer 가 내준 프로그램을 게임이 직접 썼는지)
/// - 프로그램에 무엇을 바꾸려면 프로그램 객체(get_program)나 유니폼 위치(get_uniform_location)를 받거나 쓰게(use_program) 해야 하므로 이 셋이 길목이다. 재질에 참조로 넘기기만 하는 것은 지나지 않는다.
/// - 렌더러를 붙들지 않게 쓰임만 나눠 쥔다. (모형 자산이 참조 프로그램을 오래 쥔다)
//==============================================================================
#[derive(Debug, Default)]
pub(crate) struct ProgramUse {
	/// 렌더러가 스스로 쓰는 중인지. (그동안은 적지 않는다)
	is_own_use: std::cell::Cell<bool>,
	/// 렌더러 밖에서 쓴 적이 있는지.
	is_touched: std::cell::Cell<bool>,
}

impl ProgramUse {
	//==============================================================================
	/// 렌더러 밖에서 쓴 적이 있는지.
	//==============================================================================
	pub(crate) fn is_touched(&self) -> bool {
		self.is_touched.get()
	}

	//==============================================================================
	/// 렌더러가 스스로 쓰기 시작. (돌려준 것을 놓을 때까지)
	//==============================================================================
	pub(crate) fn begin_own_use(&self) -> ProgramOwnUse<'_> {
		ProgramOwnUse { program_use: self, previous: self.is_own_use.replace(true) }
	}

	//==============================================================================
	/// 쓰임에 적기. (렌더러가 스스로 쓰는 동안은 적지 않는다)
	//==============================================================================
	fn mark_touched(&self) {
		if !self.is_own_use.get() {
			self.is_touched.set(true);
		}
	}
}

//==============================================================================
/// 렌더러가 스스로 참조 프로그램을 쓰는 동안 쥐는 것. (놓으면 앞의 상태로 돌린다)
//==============================================================================
pub(crate) struct ProgramOwnUse<'a> {
	program_use: &'a ProgramUse,
	previous: bool,
}

impl Drop for ProgramOwnUse<'_> {
	//==============================================================================
	/// 놓기.
	//==============================================================================
	fn drop(&mut self) {
		self.program_use.is_own_use.set(self.previous);
	}
}

//==============================================================================
/// 부른 자리의 이름. ("파일 이름:줄", 폴더는 뺀다, 이름을 주지 않고 지은 프로그램의 이름이다)
///
/// # 인자
/// - `location`: `#[track_caller]` 를 단 함수에서 읽은 자리.
//==============================================================================
pub(crate) fn describe_caller(location: &std::panic::Location) -> String {
	let file_name = location.file().rsplit(['/', '\\']).next().unwrap_or_default();
	format!("{}:{}", file_name, location.line())
}

//==============================================================================
/// 셰이더 프로그램. (버텍스, 프래그먼트 셰이더를 링크한 GL 프로그램과 유니폼, 어트리뷰트 위치 캐시)
/// - 소스는 GLSL ES 3.00 으로 쓴다. 데스크탑은 머리만 #version 330 core 로 바꿔 컴파일한다.
/// - GL 컨텍스트를 들지 않고 함수마다 받는다. (Graphic 의 get_gl)
///
/// # 예제
/// 단색 프로그램을 만들고 유니폼 올리기
/// ```rust,no_run
/// use vanilla::{Graphic, ShaderProgram};
///
/// const VERTEX_SHADER_SOURCE: &str = "#version 300 es
/// in vec2 vertexPosition;
/// void main() {
/// 	gl_Position = vec4(vertexPosition, 0.0, 1.0);
/// }
/// ";
///
/// const FRAGMENT_SHADER_SOURCE: &str = "#version 300 es
/// precision highp float;
/// uniform vec4 mainColor;
/// out vec4 outputColor;
/// void main() {
/// 	outputColor = mainColor;
/// }
/// ";
///
/// fn create_program(graphic: &Graphic) -> Result<ShaderProgram, String> {
/// 	let gl = graphic.get_gl();
/// 	let shader_program = ShaderProgram::create_with_attribute_locations(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE, &[("vertexPosition", 0)])?;
/// 	shader_program.use_program(gl);
/// 	let main_color_location = shader_program.get_uniform_location(gl, "mainColor");
/// 	unsafe {
/// 		gl.uniform_4_f32(main_color_location.as_ref(), 1.0, 0.5, 0.0, 1.0);
/// 	}
/// 	assert_eq!(shader_program.get_attribute_location(gl, "vertexPosition"), Some(0));
/// 	Ok(shader_program)
/// }
/// ```
//==============================================================================
pub struct ShaderProgram {
	program: crate::core::graphic::GlProgram,
	uniform_location_table: RefCell<HandleTable<String, Option<crate::core::graphic::GlUniformLocation>>>,
	attribute_location_table: RefCell<HandleTable<String, Option<u32>>>,
	/// 짓기를 맡긴 채 아직 끝내지 않았는지. (맡긴 셰이더와 끝났다고 확인한 것은 그래픽 장치가 기억한다)
	is_build_pending: std::cell::Cell<bool>,
	/// 지은 컨텍스트. (상태 캐시를 걸지 않은 컨텍스트면 None)
	context_identity: Option<GlContextIdentity>,
	/// 참조 프로그램이면 그 쓰임. (watch_use, 아니면 None)
	program_use: Option<std::rc::Rc<ProgramUse>>,
}

// 시험이 지은 프로그램 수를 셀 때. (그리기 프레임이 프로그램을 짓는지 보는 시험)
#[cfg(test)]
thread_local! {
	pub(crate) static BUILT_PROGRAM_COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
	/// 시험이 지은 프로그램의 (정점, 조각) 소스 글. (렌더러가 짓는 소스가 read_variant_program_sources 와 같은지 보는 시험)
	pub(crate) static BUILT_SOURCE_LOG: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl ShaderProgram {
	//==============================================================================
	/// 이름을 주고 짓기. (바로 짓기와 맡기기의 같은 몸, 바로 지으면 결과까지 보고 짓지 못한 까닭을 준다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `name`: 이름. (그래픽 장치의 오류 글과 디버그 도구에 나온다)
	/// - `vertex_shader_source`, `fragment_shader_source`: 두 셰이더의 소스. (GLSL ES 3.00)
	/// - `attribute_location_list`: (어트리뷰트 이름, 위치) 목록.
	/// - `is_deferred`: 맡기기만 하는지.
	//==============================================================================
	pub(crate) fn create_named(gl: &GlContext, name: &str, vertex_shader_source: &str, fragment_shader_source: &str, attribute_location_list: &[(&str, u32)], is_deferred: bool) -> Result<ShaderProgram, String> {
		#[cfg(test)]
		{
			BUILT_PROGRAM_COUNT.with(|count| count.set(count.get() + 1));
			BUILT_SOURCE_LOG.with(|log| log.borrow_mut().push((String::from(vertex_shader_source), String::from(fragment_shader_source))));
		}
		let program = gl.create_device_program(&ProgramDescriptor {
			label: name,
			vertex_source: vertex_shader_source,
			fragment_source: fragment_shader_source,
			attribute_locations: attribute_location_list,
			uniform_blocks: &KNOWN_BLOCK_LIST,
			is_deferred,
		})?;
		Ok(ShaderProgram {
			program,
			uniform_location_table: RefCell::default(),
			attribute_location_table: RefCell::default(),
			is_build_pending: std::cell::Cell::new(is_deferred),
			context_identity: gl.read_identity(),
			program_use: None,
		})
	}

	//==============================================================================
	/// 생성. (컴파일 / 링크 실패면 로그를 담은 오류, 그때까지 지은 셰이더와 프로그램은 지운다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic 의 get_gl)
	/// - `vertex_shader_source`: 버텍스 셰이더 소스. (GLSL ES 3.00)
	/// - `fragment_shader_source`: 프래그먼트 셰이더 소스. (GLSL ES 3.00)
	///
	/// # 돌려줌
	/// 링크한 프로그램. 셰이더 컴파일이나 프로그램 링크에 실패하면 정보 로그를 담은 Err, GL 객체를 만들지 못하면 그 오류 글을 담은 Err.
	//==============================================================================
	#[track_caller]
	pub fn new(gl: &GlContext, vertex_shader_source: &str, fragment_shader_source: &str) -> Result<ShaderProgram, String> {
		ShaderProgram::create_with_attribute_locations(gl, vertex_shader_source, fragment_shader_source, &[])
	}

	//==============================================================================
	/// 어트리뷰트 위치를 링크 전에 고정해 생성. (원본 생성자의 attributeLocationTable 인자, 다른 프로그램의 버텍스 어레이를 함께 쓸 때)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `vertex_shader_source`: 버텍스 셰이더 소스. (GLSL ES 3.00)
	/// - `fragment_shader_source`: 프래그먼트 셰이더 소스. (GLSL ES 3.00)
	/// - `attribute_location_list`: (어트리뷰트 이름, 위치) 목록. (링크 전에 bind_attrib_location 으로 건다, 비면 new 와 같다)
	///
	/// # 돌려줌
	/// 링크한 프로그램. 셰이더 컴파일이나 프로그램 링크에 실패하면 정보 로그를 담은 Err, GL 객체를 만들지 못하면 그 오류 글을 담은 Err.
	//==============================================================================
	#[track_caller]
	pub fn create_with_attribute_locations(gl: &GlContext, vertex_shader_source: &str, fragment_shader_source: &str, attribute_location_list: &[(&str, u32)]) -> Result<ShaderProgram, String> {
		ShaderProgram::create_named(gl, &describe_caller(std::panic::Location::caller()), vertex_shader_source, fragment_shader_source, attribute_location_list, false)
	}

	//==============================================================================
	/// 컴파일과 링크를 맡기기만 하고 결과는 확인하지 않는 생성. (원본 생성자의 isDeferred, finish_build 를 불러야 쓸 수 있다)
	/// - KHR_parallel_shader_compile 이 있으면 드라이버가 뒤에서 짓고 is_build_complete 로 주 스레드를 막지 않고 끝을 물을 수 있다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `vertex_shader_source`: 버텍스 셰이더 소스. (GLSL ES 3.00)
	/// - `fragment_shader_source`: 프래그먼트 셰이더 소스. (GLSL ES 3.00)
	/// - `attribute_location_list`: (어트리뷰트 이름, 위치) 목록. (링크 전에 건다)
	///
	/// # 돌려줌
	/// 맡긴 프로그램. 컴파일이나 링크 오류는 finish_build 가 알린다. GL 객체를 만들지 못하면 그 오류 글을 담은 Err.
	///
	/// # 예제
	/// 맡겨 두었다가 끝나면 끝내 쓰기
	/// ```rust,no_run
	/// use vanilla::{Graphic, ShaderProgram};
	///
	/// const VERTEX_SHADER_SOURCE: &str = "#version 300 es
	/// in vec2 vertexPosition;
	/// void main() {
	/// 	gl_Position = vec4(vertexPosition, 0.0, 1.0);
	/// }
	/// ";
	///
	/// const FRAGMENT_SHADER_SOURCE: &str = "#version 300 es
	/// precision highp float;
	/// out vec4 outputColor;
	/// void main() {
	/// 	outputColor = vec4(1.0);
	/// }
	/// ";
	///
	/// fn build(graphic: &Graphic) -> Result<ShaderProgram, String> {
	/// 	let gl = graphic.get_gl();
	/// 	let shader_program = ShaderProgram::create_deferred(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE, &[("vertexPosition", 0)])?;
	/// 	assert!(shader_program.is_deferred());
	/// 	// Finish it once it is done. (finish_build waits until done if it is not)
	/// 	if shader_program.is_build_complete(gl) {
	/// 		shader_program.finish_build(gl)?;
	/// 	}
	/// 	Ok(shader_program)
	/// }
	/// ```
	//==============================================================================
	#[track_caller]
	pub fn create_deferred(gl: &GlContext, vertex_shader_source: &str, fragment_shader_source: &str, attribute_location_list: &[(&str, u32)]) -> Result<ShaderProgram, String> {
		ShaderProgram::create_named(gl, &describe_caller(std::panic::Location::caller()), vertex_shader_source, fragment_shader_source, attribute_location_list, true)
	}

	//==============================================================================
	/// 지은 컨텍스트를 가르는 값. (상태 캐시를 걸지 않은 컨텍스트면 None)
	//==============================================================================
	pub(crate) fn get_context_identity(&self) -> Option<GlContextIdentity> {
		self.context_identity
	}

	//==============================================================================
	/// 병렬 셰이더 컴파일 확장이 있는지. (원본 isParallelCompileSupported, KHR_parallel_shader_compile, 웹은 같은 확장)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 돌려줌
	/// 있으면 true. (있으면 컴파일과 링크를 맡기고 주 스레드를 막지 않고 끝을 물을 수 있다)
	//==============================================================================
	pub fn is_parallel_compile_supported(gl: &GlContext) -> bool {
		gl.get_limits().has_parallel_program_build
	}

	//==============================================================================
	/// 짓기를 맡긴 채 아직 끝내지 않았는지. (create_deferred 로 지었고 finish_build 를 아직 안 불렀으면 true)
	///
	/// # 돌려줌
	/// 맡긴 짓기가 아직 안 끝났으면 true.
	//==============================================================================
	pub fn is_deferred(&self) -> bool {
		self.is_build_pending.get()
	}

	//==============================================================================
	/// 맡긴 짓기가 끝났는지. (원본 isBuildComplete, 맡기지 않았거나 이미 끝냈으면 true, 확장이 없으면 true, 물을 뿐 멈추지 않는다)
	///
	/// # 인자
	/// - `gl`: 프로그램을 만든 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 끝났으면 true. (true 여도 finish_build 로 결과를 확인해야 쓴다)
	//==============================================================================
	pub fn is_build_complete(&self, gl: &GlContext) -> bool {
		!self.is_build_pending.get() || gl.is_device_program_built(self.program)
	}

	//==============================================================================
	/// 맡긴 짓기 끝내기. (원본 finishBuild, 컴파일과 링크 결과를 확인한다, 안 끝났으면 끝날 때까지 기다린다, 맡기지 않았거나 이미 끝냈으면 아무것도 하지 않는다)
	/// - 실패하면 셰이더와 프로그램을 지우고 정보 로그를 담은 Err 를 돌려준다. (생성자와 같은 글)
	///
	/// # 인자
	/// - `gl`: 프로그램을 만든 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 성공하면 Ok. 컴파일이나 링크에 실패하면 Err.
	//==============================================================================
	pub fn finish_build(&self, gl: &GlContext) -> Result<(), String> {
		if !self.is_build_pending.replace(false) {
			return Ok(());
		}
		gl.finish_device_program(self.program)
	}

	//==============================================================================
	/// 사용. (원본 useProgram, 상태 캐시가 이미 이 프로그램을 쓴다고 기억하면 GL 에 다시 걸지 않는다)
	///
	/// # 인자
	/// - `gl`: 프로그램을 만든 GL 컨텍스트.
	//==============================================================================
	pub fn use_program(&self, gl: &GlContext) {
		self.mark_used();
		if crate::core::glstatecache::is_program_in_use(gl, Some(self.program)) {
			return;
		}
		unsafe {
			crate::core::glstatecache::use_program(gl, Some(self.program));
		}
	}

	//==============================================================================
	/// 유니폼 위치 반환.
	//==============================================================================
	/// 웹 판 때문에 clone 을 쓴다. (데스크탑에서는 Copy 라 clippy 가 말린다)
	///
	/// # 인자
	/// - `gl`: 프로그램을 만든 GL 컨텍스트.
	/// - `name`: 유니폼 이름. (셰이더 소스의 이름 그대로)
	///
	/// # 돌려줌
	/// 유니폼 위치. 그 이름의 활성 유니폼이 없으면 None. (처음 물을 때 읽고, 없다는 것까지 담아 둔다)
	#[allow(clippy::clone_on_copy)]
	pub fn get_uniform_location(&self, gl: &GlContext, name: &str) -> Option<crate::core::graphic::GlUniformLocation> {
		self.mark_used();
		let mut uniform_location_table = self.uniform_location_table.borrow_mut();
		if let Some(location) = uniform_location_table.get(name) {
			// 웹의 위치 객체는 Copy 가 아니라 복제한다. (데스크탑은 정수 하나라 복사와 같다)
			return location.clone();
		}
		let location = gl.find_device_uniform(self.program, name);
		uniform_location_table.insert(name.to_string(), location.clone());
		location
	}

	//==============================================================================
	/// 어트리뷰트 위치 반환.
	///
	/// # 인자
	/// - `gl`: 프로그램을 만든 GL 컨텍스트.
	/// - `name`: 어트리뷰트 이름. (셰이더 소스의 이름 그대로)
	///
	/// # 돌려줌
	/// 어트리뷰트 위치. 그 이름의 활성 어트리뷰트가 없으면 None. (처음 물을 때 읽고 담아 둔다)
	//==============================================================================
	pub fn get_attribute_location(&self, gl: &GlContext, name: &str) -> Option<u32> {
		let mut attribute_location_table = self.attribute_location_table.borrow_mut();
		if let Some(location) = attribute_location_table.get(name) {
			return *location;
		}
		let location = gl.find_device_attribute(self.program, name);
		attribute_location_table.insert(name.to_string(), location);
		location
	}

	//==============================================================================
	/// GL 프로그램 반환.
	///
	/// # 돌려줌
	/// 링크한 GL 프로그램 객체.
	//==============================================================================
	pub fn get_program(&self) -> crate::core::graphic::GlProgram {
		self.mark_used();
		self.program
	}

	//==============================================================================
	/// 쓰임을 적게 하기. (공통 길로 그리는 SkinnedModelRenderer 가 내주는 참조 프로그램)
	//==============================================================================
	pub(crate) fn watch_use(mut self, program_use: std::rc::Rc<ProgramUse>) -> ShaderProgram {
		self.program_use = Some(program_use);
		self
	}

	//==============================================================================
	/// 쓰임에 적기. (참조 프로그램만)
	//==============================================================================
	fn mark_used(&self) {
		if let Some(program_use) = self.program_use.as_ref() {
			program_use.mark_touched();
		}
	}

	//==============================================================================
	/// 지우기. (원본 destroy, 쓰는 중인 프로그램이면 먼저 풀고, 맡긴 짓기가 남았으면 그 셰이더도 지운다)
	/// - GL 은 쓰는 중인 프로그램을 지워도 다른 프로그램을 쓰게 할 때까지 쓰는 프로그램(CURRENT_PROGRAM)으로 남겨 두고,
	///   다른 프로그램을 쓴 뒤 그 이름을 다시 쓰게 하면 오류다. (OpenGL ES 3.0 과 데스크탑 GL 명세 DeleteProgram 의 늦춘 지우기, 데스크탑은 이름이 사라져 INVALID_VALUE, WebGL 2.0 은 지운 객체를 쓰면 INVALID_OPERATION)
	///   그래서 그리기 앞에 쓰는 프로그램을 적어 두었다 뒤에 되돌리는 쪽(ToonRenderer, ScreenOutline, ToonVfx)이 다음 프레임에 지운 프로그램을 다시 건다.
	///   지우기 앞에 use_program(None) 으로 풀어 둔다. (bgfx 의 ProgramGL::destroy 와 같은 꼴, 상태 캐시도 None 을 기억한다)
	/// - 쓰는 프로그램은 상태 캐시가 있으면 GL 에 묻지 않고 읽는다.
	///
	/// # 인자
	/// - `gl`: 프로그램을 만든 GL 컨텍스트.
	///
	/// # 예제
	/// 쓰던 프로그램을 지운 뒤에도 쓰는 프로그램이 지운 것으로 남지 않는다
	/// ```rust,no_run
	/// use vanilla::{Graphic, ShaderProgram};
	///
	/// const VERTEX_SHADER_SOURCE: &str = "#version 300 es\nvoid main() {\n\tgl_Position = vec4(0.0, 0.0, 0.0, 1.0);\n}\n";
	/// const FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0);\n}\n";
	///
	/// fn destroy_program_in_use(graphic: &Graphic) -> Result<(), String> {
	/// 	let gl = graphic.get_gl();
	/// 	let shader_program = ShaderProgram::new(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE)?;
	/// 	shader_program.use_program(gl);
	/// 	shader_program.destroy(gl);
	/// 	let current_program = unsafe { gl.get_parameter_program(glow::CURRENT_PROGRAM) };
	/// 	println!("{}", current_program.is_none());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		if crate::core::graphic::read_program_binding(gl) == Some(self.program) {
			unsafe {
				crate::core::glstatecache::use_program(gl, None);
			}
		}
		self.is_build_pending.set(false);
		gl.delete_device_program(self.program);
	}
}

//==============================================================================
/// 셰이더 짓기 실패 알리기. (엔진이 짓는 프로그램이 실패해 건너뛰기로 할 때 부른다, 원본 reportShaderBuildFailure)
/// - 컨텍스트를 이미 잃은 뒤의 실패는 셰이더 탓이 아니다. 알리지 않고 false 를 돌려, 부른 쪽이 실패를 기억하지 않고 되살린 뒤 다시 짓게 한다.
/// - 그 밖의 실패는 엔진의 그래픽 오류 리스너(add_graphic_error_listener)에 { kind, name, error } 를 한 번 알리고 true 를 돌려 기억하게 한다.
///
/// # 인자
/// - `gl`: 프로그램을 짓던 컨텍스트.
/// - `name`: 짓지 못한 것의 이름.
/// - `error`: 실패한 까닭.
///
/// # 돌려줌
/// 셰이더 탓이라 실패를 기억해도 되면 true. (컨텍스트를 잃은 탓이면 false)
//==============================================================================
pub(crate) fn report_shader_build_failure(gl: &GlContext, name: &str, error: &str) -> bool {
	if gl.is_context_lost() {
		return false;
	}
	if let Ok(engine) = crate::core::globalengine::get_global_engine() {
		engine.dispatch_graphic_error(&crate::core::engine::GraphicError { kind: crate::core::engine::GraphicErrorKind::ShaderBuildFailed, name: String::from(name), error: String::from(error) });
	}
	true
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
	use super::*;
	use crate::core::imagetexturecache::fake_gl::{self, FakeGlObject};

	//==============================================================================
	/// 셰이더 짓기 실패는 그래픽 오류 리스너에 한 번 알리고 기억하게 하고, 컨텍스트를 잃은 뒤의 실패는 알리지도 기억하게 하지도 않는다. (가짜 GL)
	//==============================================================================
	#[test]
	fn reports_shader_build_failure_unless_context_lost() {
		use crate::core::engine::{Engine, EngineConfiguration, GraphicError, GraphicErrorKind, GraphicErrorListener};
		use std::rc::Rc;
		let engine = Engine::new(EngineConfiguration::new());
		let received_list: Rc<RefCell<Vec<GraphicError>>> = Rc::new(RefCell::new(Vec::new()));
		let listener_received_list = received_list.clone();
		let graphic_error_listener: GraphicErrorListener = Rc::new(RefCell::new(move |graphic_error: &GraphicError| {
			listener_received_list.borrow_mut().push(graphic_error.clone());
		}));
		engine.add_graphic_error_listener(&graphic_error_listener);
		let gl = fake_gl::create_context();
		let gl_context: &GlContext = &gl;
		assert!(report_shader_build_failure(gl_context, "stripe", "compile failed"));
		assert_eq!(*received_list.borrow(), vec![GraphicError { kind: GraphicErrorKind::ShaderBuildFailed, name: String::from("stripe"), error: String::from("compile failed") }]);
		GlContext::set_context_lost(true);
		assert!(gl_context.is_context_lost());
		assert!(!report_shader_build_failure(gl_context, "stripe", "lost"));
		assert_eq!(received_list.borrow().len(), 1);
		GlContext::set_context_lost(false);
		assert!(!gl_context.is_context_lost());
	}

	//==============================================================================
	/// 프래그먼트 셰이더나 프로그램을 못 지으면 먼저 지은 셰이더를 지운다. (가짜 GL)
	//==============================================================================
	#[test]
	fn failure_deletes_created_shaders() {
		let gl = fake_gl::create_context();
		fake_gl::fail_after(FakeGlObject::Shader, 1);
		assert!(ShaderProgram::new(&gl, "", "").is_err());
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Shader), 0);
		let gl = fake_gl::create_context();
		fake_gl::fail_after(FakeGlObject::Program, 0);
		assert!(ShaderProgram::new(&gl, "", "").is_err());
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Shader), 0);
		let gl = fake_gl::create_context();
		let shader_program = ShaderProgram::new(&gl, "", "").expect("shader program");
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Shader), 0);
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Program), 1);
		unsafe {
			crate::core::glstatecache::delete_program(&gl, shader_program.get_program());
		}
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Program), 0);
	}
}
