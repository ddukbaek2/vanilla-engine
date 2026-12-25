//==============================================================================
//! 절차 하늘. (원본 graphics3d/proceduralsky.js, 그림 없이 해 방향과 색 몇으로 지은 하늘, 유니티 Procedural Skybox 와 언리얼 SkyAtmosphere 의 가벼운 자리)
//! - 꼭대기 색에서 지평선 색으로 이어지는 하늘, 그 아래의 땅 색, 해 둘레의 후광, 해 원반이다. 해가 낮아지면 지평선과 해가 노을 색으로 물들고(해 쪽이 더), 지평선 아래로 내려가면 어두워진다.
//! - 배경으로 그릴 뿐 아니라 환경광과 반사의 재료다. (EnvironmentMap::create_from_sky) .hdr 파일이 없어도 금속이 하늘을 비춘다.
//!   해 원반은 배경에만 그린다. 환경광과 반사에는 후광까지만 넣는다. 해의 빛과 반짝임은 장면 빛의 해(방향광)가 이미 내므로 두 번 세지 않는다. (언리얼 Sky Light 가 해 원반을 빼는 것과 같다)
//! - 해 방향은 빛이 나아가는 쪽이고 LightEnvironment 의 해 방향과 뜻이 같다. 처음에는 그 장면 빛의 해를 따른다. (set_sun_direction 을 부르면 그 값으로 굳는다, set_sun_following 으로 다시 따른다)
//! - 색은 모두 선형이고 1 을 넘어도 된다. 고치면 판 번호(get_version)가 오르고, 이 하늘로 지은 환경맵이 다음 프레임에 다시 지어진다.
//! - 환경맵이 하늘을 갖는다. 지은 뒤에는 EnvironmentMap::get_sky_mut 으로 고친다. (원본은 하늘 객체를 같이 쥔다)
//==============================================================================

/// 셰이더에 넘기는 값의 수. (read_uniform_values, vec4 일곱)
pub(crate) const PROCEDURAL_SKY_VECTOR_COUNT: usize = 7;

/// 절차 하늘의 셰이더 셈. (원본 PROCEDURAL_SKY_GLSL, ProceduralSky::read_radiance 와 같은 셈, 방향은 하늘 공간의 단위 벡터)
/// - proceduralSky 의 칸: 0 해 쪽 방향, 1 꼭대기 색, 2 지평선 색, 3 땅 색, 4 노을 색, 5 해 색(셋 다 선형)과, 6 의 x 해 반지름, y 해 밝기, z 후광 세기.
macro_rules! procedural_sky_glsl {
	() => {
		"uniform vec4 proceduralSky[7];
vec3 readProceduralSky(vec3 direction, float sunDiscAmount) {
	vec3 toSun = proceduralSky[0].xyz;
	float day = mix(0.015, 1.0, smoothstep(-0.16, 0.14, toSun.y));
	float low = 1.0 - smoothstep(0.02, 0.38, toSun.y);
	float sunCosine = dot(direction, toSun);
	float toward = 0.5 + 0.5 * sunCosine;
	vec3 horizon = mix(proceduralSky[2].rgb, proceduralSky[4].rgb, low * mix(0.2, 1.0, toward * toward * toward));
	vec3 sunTint = mix(proceduralSky[5].rgb, proceduralSky[4].rgb, low);
	vec3 sky = mix(proceduralSky[1].rgb, horizon, exp(-5.0 * max(direction.y, 0.0)));
	float forward = max(sunCosine, 0.0);
	sky += sunTint * (proceduralSky[6].z * (0.25 * pow(forward, 6.0) + 0.75 * pow(forward, 96.0)));
	float discDistance = length(direction - toSun);
	sky += sunTint * (sunDiscAmount * proceduralSky[6].y * (1.0 - smoothstep(0.85 * proceduralSky[6].x, proceduralSky[6].x, discDistance)));
	return mix(proceduralSky[3].rgb, sky, smoothstep(-0.03, 0.0, direction.y)) * day;
}
"
	};
}
pub(crate) use procedural_sky_glsl;

//==============================================================================
/// 단위 벡터로. (길이 0 이면 아래쪽)
//==============================================================================
fn normalize_direction(direction: [f64; 3]) -> [f64; 3] {
	let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
	if length.is_nan() || length <= 0.0 {
		return [0.0, -1.0, 0.0];
	}
	direction.map(|value| value / length)
}

//==============================================================================
/// GLSL smoothstep.
//==============================================================================
fn read_smooth_step(edge0: f64, edge1: f64, value: f64) -> f64 {
	let amount = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
	amount * amount * (3.0 - 2.0 * amount)
}

//==============================================================================
/// 절차 하늘의 해 원반과 후광. (원본 getSun 의 객체, ProceduralSky::set_sun)
///
/// # 예제
/// 해 원반을 키우고 후광을 세게
/// ```rust
/// use vanilla::{ProceduralSky, ProceduralSkySun};
///
/// let mut sky = ProceduralSky::new();
/// sky.set_sun(ProceduralSkySun { radius: 0.05, glow_strength: 0.8, ..ProceduralSkySun::default() });
/// assert_eq!(sky.get_sun().radius, 0.05);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProceduralSkySun {
	/// 색. (선형)
	pub color: [f64; 3],
	/// 반지름 각. (라디안, 0 이면 원반 없음)
	pub radius: f64,
	/// 원반의 밝기. (색에 곱한다)
	pub brightness: f64,
	/// 둘레 후광의 세기.
	pub glow_strength: f64,
}

impl Default for ProceduralSkySun {
	//==============================================================================
	/// 기본값. (맑은 낮의 해)
	//==============================================================================
	fn default() -> Self {
		ProceduralSkySun { color: [1.0, 0.93, 0.8], radius: 0.02, brightness: 20.0, glow_strength: 0.4 }
	}
}

//==============================================================================
/// 절차 하늘. (머리말 참고)
///
/// # 예제
/// 저녁 하늘을 배경과 환경광으로 쓰기
/// ```rust,no_run
/// use vanilla::{EnvironmentMap, EnvironmentMapOptions, GlContext, ProceduralSky, ToonRenderer};
///
/// fn set_evening(gl: &GlContext, renderer: &mut ToonRenderer) -> Result<EnvironmentMap, String> {
/// 	let mut sky = ProceduralSky::new();
/// 	sky.set_zenith_color([0.08, 0.16, 0.42]);
/// 	let environment_map = EnvironmentMap::create_from_sky(gl, sky, EnvironmentMapOptions::default())?;
/// 	let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
/// 	light_environment.set_light([-0.9, -0.12, -0.3], [1.2, 0.7, 0.4], [0.3, 0.3, 0.4], [0.1, 0.1, 0.1]);
/// 	light_environment.set_environment_map(Some(&environment_map));
/// 	light_environment.set_sky_visible(true);
/// 	Ok(environment_map)
/// }
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ProceduralSky {
	version: u64,
	sun_direction: [f64; 3],
	/// 환경맵을 받은 장면 빛의 해 방향을 따르는지. (처음 따름, set_sun_direction 을 부르면 끈다)
	is_sun_following: bool,
	zenith_color: [f64; 3],
	horizon_color: [f64; 3],
	ground_color: [f64; 3],
	sunset_color: [f64; 3],
	sun: ProceduralSkySun,
}

impl Default for ProceduralSky {
	//==============================================================================
	/// 기본값. (맑은 낮 하늘)
	//==============================================================================
	fn default() -> Self {
		ProceduralSky::new()
	}
}

impl ProceduralSky {
	//==============================================================================
	/// 생성. (맑은 낮 하늘)
	///
	/// # 돌려줌
	/// 새 하늘.
	//==============================================================================
	pub fn new() -> ProceduralSky {
		ProceduralSky {
			version: 1,
			sun_direction: normalize_direction([-0.4, -1.0, -0.3]),
			is_sun_following: true,
			zenith_color: [0.16, 0.32, 0.64],
			horizon_color: [0.55, 0.7, 0.86],
			ground_color: [0.2, 0.185, 0.17],
			sunset_color: [1.0, 0.42, 0.16],
			sun: ProceduralSkySun::default(),
		}
	}

	//==============================================================================
	/// 판 번호 반환. (고칠 때마다 오른다)
	///
	/// # 돌려줌
	/// 판 번호.
	//==============================================================================
	pub fn get_version(&self) -> u64 {
		self.version
	}

	//==============================================================================
	/// 해가 비추는 방향 설정. (빛이 나아가는 쪽, 부르면 장면 빛의 해를 따르지 않는다)
	/// - 이름이 같은 SkinnedModelRenderer::set_sun_direction(x, y, z)은 반대로 면에서 해 쪽을 받는다.
	///   바꾸는 법: sky.set_sun_direction([-x, -y, -z]) 와 skinned_model_renderer.set_sun_direction(x, y, z) 가 같은 해다.
	///
	/// # 인자
	/// - `sun_direction`: 방향. (길이는 1 로 맞춘다, Vector3 면 `into()` 로 넘긴다)
	//==============================================================================
	pub fn set_sun_direction(&mut self, sun_direction: [f64; 3]) {
		self.is_sun_following = false;
		self.apply_sun_direction(sun_direction);
	}

	//==============================================================================
	/// 해가 비추는 방향 걸기. (원본 applySunDirection, 따름을 건드리지 않는다, 값이 그대로면 판 번호를 올리지 않는다)
	//==============================================================================
	pub(crate) fn apply_sun_direction(&mut self, sun_direction: [f64; 3]) {
		let direction = normalize_direction(sun_direction);
		if direction == self.sun_direction {
			return;
		}
		self.sun_direction = direction;
		self.version += 1;
	}

	//==============================================================================
	/// 해가 비추는 방향 반환.
	///
	/// # 돌려줌
	/// 단위 방향. (빛이 나아가는 쪽)
	//==============================================================================
	pub fn get_sun_direction(&self) -> [f64; 3] {
		self.sun_direction
	}

	//==============================================================================
	/// 장면 빛의 해를 따를지 설정. (true 면 이 하늘의 환경맵을 받은 LightEnvironment 의 해 방향을 프레임마다 따른다)
	///
	/// # 인자
	/// - `is_following`: 따를지.
	//==============================================================================
	pub fn set_sun_following(&mut self, is_following: bool) {
		self.is_sun_following = is_following;
	}

	//==============================================================================
	/// 장면 빛의 해를 따르는지 반환.
	///
	/// # 돌려줌
	/// 따르면 true. (처음 true)
	//==============================================================================
	pub fn is_sun_following(&self) -> bool {
		self.is_sun_following
	}

	//==============================================================================
	/// 꼭대기 색 설정.
	///
	/// # 인자
	/// - `color`: 선형 색.
	//==============================================================================
	pub fn set_zenith_color(&mut self, color: [f64; 3]) {
		self.zenith_color = color;
		self.version += 1;
	}

	//==============================================================================
	/// 꼭대기 색 반환.
	///
	/// # 돌려줌
	/// 선형 색.
	//==============================================================================
	pub fn get_zenith_color(&self) -> [f64; 3] {
		self.zenith_color
	}

	//==============================================================================
	/// 지평선 색 설정.
	///
	/// # 인자
	/// - `color`: 선형 색.
	//==============================================================================
	pub fn set_horizon_color(&mut self, color: [f64; 3]) {
		self.horizon_color = color;
		self.version += 1;
	}

	//==============================================================================
	/// 지평선 색 반환.
	///
	/// # 돌려줌
	/// 선형 색.
	//==============================================================================
	pub fn get_horizon_color(&self) -> [f64; 3] {
		self.horizon_color
	}

	//==============================================================================
	/// 땅 색 설정. (지평선 아래)
	///
	/// # 인자
	/// - `color`: 선형 색.
	//==============================================================================
	pub fn set_ground_color(&mut self, color: [f64; 3]) {
		self.ground_color = color;
		self.version += 1;
	}

	//==============================================================================
	/// 땅 색 반환.
	///
	/// # 돌려줌
	/// 선형 색.
	//==============================================================================
	pub fn get_ground_color(&self) -> [f64; 3] {
		self.ground_color
	}

	//==============================================================================
	/// 노을 색 설정. (해가 낮을 때 지평선과 해가 물드는 색)
	///
	/// # 인자
	/// - `color`: 선형 색.
	//==============================================================================
	pub fn set_sunset_color(&mut self, color: [f64; 3]) {
		self.sunset_color = color;
		self.version += 1;
	}

	//==============================================================================
	/// 노을 색 반환.
	///
	/// # 돌려줌
	/// 선형 색.
	//==============================================================================
	pub fn get_sunset_color(&self) -> [f64; 3] {
		self.sunset_color
	}

	//==============================================================================
	/// 해 원반과 후광 설정. (음수는 0 으로)
	///
	/// # 인자
	/// - `sun`: 해 원반과 후광. (바꿀 칸만 고치려면 `..sky.get_sun()`)
	///
	/// # 예제
	/// 크고 흐린 해
	/// ```rust
	/// use vanilla::{ProceduralSky, ProceduralSkySun};
	///
	/// let mut sky = ProceduralSky::new();
	/// sky.set_sun(ProceduralSkySun { radius: 0.05, brightness: 6.0, glow_strength: 0.8, ..sky.get_sun() });
	/// assert_eq!(sky.get_sun().radius, 0.05);
	/// assert_eq!(sky.get_sun().color[0], 1.0);
	/// ```
	//==============================================================================
	pub fn set_sun(&mut self, sun: ProceduralSkySun) {
		self.sun = ProceduralSkySun { color: sun.color, radius: sun.radius.max(0.0), brightness: sun.brightness.max(0.0), glow_strength: sun.glow_strength.max(0.0) };
		self.version += 1;
	}

	//==============================================================================
	/// 해 원반과 후광 반환.
	///
	/// # 돌려줌
	/// 해 원반과 후광.
	//==============================================================================
	pub fn get_sun(&self) -> ProceduralSkySun {
		self.sun
	}

	//==============================================================================
	/// 셰이더에 넘길 값 짓기. (원본 readUniformValues, procedural_sky_glsl 의 proceduralSky)
	//==============================================================================
	pub(crate) fn read_uniform_values(&self) -> [f32; PROCEDURAL_SKY_VECTOR_COUNT * 4] {
		let has_disc = self.sun.radius > 0.0;
		let vector_list = [
			self.sun_direction.map(|value| -value),
			self.zenith_color,
			self.horizon_color,
			self.ground_color,
			self.sunset_color,
			self.sun.color,
			[if has_disc { self.sun.radius } else { 1.0 }, if has_disc { self.sun.brightness } else { 0.0 }, self.sun.glow_strength],
		];
		let mut values = [0f32; PROCEDURAL_SKY_VECTOR_COUNT * 4];
		for (index, vector) in vector_list.iter().enumerate() {
			for channel in 0..3 {
				values[index * 4 + channel] = vector[channel] as f32;
			}
		}
		values
	}

	//==============================================================================
	/// 그 방향의 하늘 색 읽기. (셰이더 readProceduralSky 와 같은 셈)
	///
	/// # 인자
	/// - `direction`: 단위 방향.
	/// - `is_sun_disc_included`: 해 원반을 넣을지. (false 면 환경광과 반사의 재료와 같은 색)
	///
	/// # 돌려줌
	/// 선형 색.
	///
	/// # 예제
	/// 안개 색을 하늘 지평선에 맞추기
	/// ```rust
	/// use vanilla::{LightEnvironment, ProceduralSky};
	///
	/// let sky = ProceduralSky::new();
	/// let mut light_environment = LightEnvironment::new();
	/// light_environment.set_fog(sky.read_radiance([0.0, 0.0, -1.0], false), 30.0, 120.0);
	/// assert!(light_environment.get_fog().unwrap().color[2] > 0.0);
	/// ```
	//==============================================================================
	pub fn read_radiance(&self, direction: [f64; 3], is_sun_disc_included: bool) -> [f64; 3] {
		let to_sun = self.sun_direction.map(|value| -value);
		let day = 0.015 + 0.985 * read_smooth_step(-0.16, 0.14, to_sun[1]);
		let low = 1.0 - read_smooth_step(0.02, 0.38, to_sun[1]);
		let sun_cosine = direction[0] * to_sun[0] + direction[1] * to_sun[1] + direction[2] * to_sun[2];
		let toward = 0.5 + 0.5 * sun_cosine;
		let sunset_amount = low * (0.2 + 0.8 * toward * toward * toward);
		let horizon_amount = (-5.0 * direction[1].max(0.0)).exp();
		let forward = sun_cosine.max(0.0);
		let glow = self.sun.glow_strength * (0.25 * forward.powi(6) + 0.75 * forward.powi(96));
		let disc = if is_sun_disc_included && self.sun.radius > 0.0 {
			let distance = ((direction[0] - to_sun[0]).powi(2) + (direction[1] - to_sun[1]).powi(2) + (direction[2] - to_sun[2]).powi(2)).sqrt();
			self.sun.brightness * (1.0 - read_smooth_step(0.85 * self.sun.radius, self.sun.radius, distance))
		}
		else {
			0.0
		};
		let sky_amount = read_smooth_step(-0.03, 0.0, direction[1]);
		std::array::from_fn(|channel| {
			let horizon = self.horizon_color[channel] + (self.sunset_color[channel] - self.horizon_color[channel]) * sunset_amount;
			let sun_tint = self.sun.color[channel] + (self.sunset_color[channel] - self.sun.color[channel]) * low;
			let sky = self.zenith_color[channel] + (horizon - self.zenith_color[channel]) * horizon_amount + sun_tint * (glow + disc);
			(self.ground_color[channel] + (sky - self.ground_color[channel]) * sky_amount) * day
		})
	}
}
