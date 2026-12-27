//==============================================================================
//! 셰이더 미리 링크. (vanilla.js core/graphic/shaderwarmer.js 의 ShaderWarmer)
//! - ShaderProgram 은 링크하자마자 결과를 물어 링크가 끝날 때까지 멈춘다. 셰이더 여럿을 처음 그릴 때 한꺼번에 지으면 그 프레임이 멈칫한다.
//! - 켤 때(로고, 로딩 동안) 같은 소스를 KHR_parallel_shader_compile 로 뒤에서 링크해 두면 드라이버(웹은 브라우저)의 프로그램 캐시에 남아,
//!   나중에 ShaderProgram 이 같은 소스를 지을 때 금방 끝난다.
//! - 확장이 없으면 아무것도 하지 않는다. (확장 없이 링크를 걸어 두면 그 뒤의 그리기 명령이 링크를 기다려 오히려 멈출 수 있다)
//! - 링크 결과는 묻지 않고, 다 링크되면 프로그램과 셰이더를 지운다. (캐시는 남는다, 소스가 틀려도 여기서는 오류를 내지 않는다)
//! - 사용: ShaderWarmer::new(gl, &[(정점 소스, 조각 소스, 어트리뷰트 위치 목록)]) 뒤 매 프레임 update(gl).
//!   어트리뷰트 위치는 ShaderProgram::create_with_attribute_locations 에 넘길 것과 같게 줘야 캐시에 걸린다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlProgram;
use crate::core::graphicsdevice::ProgramDescriptor;
use crate::core::reachableprogram;
use crate::core::shaderprogram::describe_caller;

/// 미리 링크할 소스 하나. (정점 셰이더, 조각 셰이더, 어트리뷰트 위치 목록)
pub type ShaderWarmerSource<'a> = (&'a str, &'a str, &'a [(&'a str, u32)]);

//==============================================================================
/// 셰이더 미리 링크기. (KHR_parallel_shader_compile 로 뒤에서 링크해 드라이버의 프로그램 캐시에 남긴다)
/// - 켤 때(로고, 로딩 동안) 만들고 매 프레임 update 를 부른다. 확장이 없으면 아무것도 하지 않는다.
///
/// # 예제
/// 로딩 동안 미리 링크하고 다 됐는지 보기
/// ```rust,no_run
/// use vanilla::{Graphic, ShaderWarmer, ShaderWarmerSource};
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
/// const ATTRIBUTE_LOCATION_LIST: [(&str, u32); 1] = [("vertexPosition", 0)];
///
/// fn start_warming(graphic: &Graphic) -> ShaderWarmer {
/// 	let program_source_list: [ShaderWarmerSource; 1] = [(VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE, &ATTRIBUTE_LOCATION_LIST)];
/// 	ShaderWarmer::new(graphic.get_gl(), &program_source_list)
/// }
///
/// fn update_loading(graphic: &Graphic, shader_warmer: &mut ShaderWarmer) -> bool {
/// 	shader_warmer.update(graphic.get_gl());
/// 	shader_warmer.is_finished()
/// }
/// ```
//==============================================================================
pub struct ShaderWarmer {
	is_supported: bool,
	pending_program_list: Vec<GlProgram>,
}

impl ShaderWarmer {
	//==============================================================================
	/// 생성. (확장이 있으면 소스를 모두 컴파일하고 링크를 걸어 둔다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (Graphic 의 get_gl)
	/// - `program_source_list`: 미리 링크할 (버텍스 소스, 프래그먼트 소스, 어트리뷰트 위치 목록) 목록. (나중에 ShaderProgram 에 줄 것과 같게)
	///
	/// # 돌려줌
	/// 만든 워머. 확장이 없으면 아무것도 걸지 않아 is_finished 가 바로 true 다. (컴파일이나 링크가 틀려도 오류를 내지 않는다)
	//==============================================================================
	#[track_caller]
	pub fn new(gl: &GlContext, program_source_list: &[ShaderWarmerSource]) -> ShaderWarmer {
		let caller = std::panic::Location::caller();
		let is_supported = gl.get_limits().has_parallel_program_build;
		// 뒤에서 짓지 못하는 기계에서는 아래에서 짓지 않지만, 다른 기계에서는 짓는다.
		reachableprogram::note_once(("ShaderWarmer", program_source_list), |programs| {
			for (index, (vertex_shader_source, fragment_shader_source, _)) in program_source_list.iter().enumerate() {
				programs.add(&format!("{} [{}]", describe_caller(caller), index), vertex_shader_source, fragment_shader_source);
			}
		});
		let mut shader_warmer = ShaderWarmer { is_supported, pending_program_list: Vec::new() };
		if !is_supported {
			return shader_warmer;
		}
		for (index, (vertex_shader_source, fragment_shader_source, attribute_location_list)) in program_source_list.iter().enumerate() {
			let name = format!("{} [{}]", describe_caller(caller), index);
			// ShaderProgram 과 같은 차례로 컴파일하고 링크를 건다. 결과는 묻지 않아 지을 수 없는 것은 넘어간다.
			let descriptor = ProgramDescriptor { label: &name, vertex_source: vertex_shader_source, fragment_source: fragment_shader_source, attribute_locations: attribute_location_list, uniform_blocks: &[], is_deferred: true };
			if let Ok(program) = gl.create_device_program(&descriptor) {
				shader_warmer.pending_program_list.push(program);
			}
		}
		shader_warmer
	}

	//==============================================================================
	/// 매 프레임. (링크가 끝난 것을 지운다, 끝났는지 묻는 것은 기다리지 않는다)
	///
	/// # 인자
	/// - `gl`: new 에 준 것과 같은 GL 컨텍스트.
	//==============================================================================
	pub fn update(&mut self, gl: &GlContext) {
		self.pending_program_list.retain(|program| {
			let is_built = gl.is_device_program_built(*program);
			if is_built {
				gl.delete_device_program(*program);
			}
			!is_built
		});
	}

	//==============================================================================
	/// 다 링크했는지. (확장이 없어 하지 않았으면 처음부터 true)
	///
	/// # 돌려줌
	/// 링크를 기다리는 프로그램이 없으면 true.
	//==============================================================================
	pub fn is_finished(&self) -> bool {
		self.pending_program_list.is_empty()
	}

	//==============================================================================
	/// 확장을 쓸 수 있는지. (false 면 미리 링크를 하지 않는다)
	///
	/// # 돌려줌
	/// 확장 이름에 parallel_shader_compile 이 든 확장이 있으면 true.
	//==============================================================================
	pub fn is_supported(&self) -> bool {
		self.is_supported
	}
}
