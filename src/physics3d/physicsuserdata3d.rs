//==============================================================================
//! 물리의 사용자 값. (몸, 모양, 관절, 그 정의에 붙이는 아무 값)
//! - 원본의 userData(아무 값, 기본 null)와 같은 뜻이다.
//! - 값은 `Rc<dyn Any>` 로 나눠 든다. 복제하면 같은 값을 가리키고, 견줌(==)은 같은 값을 가리키는지(Rc::ptr_eq)다.
//!   원본 객체 참조의 === 와 같은 뜻이다. 비어 있는 둘은 같다(원본 null === null).
//! - 원본과 다른 점: 원본은 수, 글 같은 원시 값도 === 로 값을 견주지만, 러스트는 감싼 값마다 따로 견준다. 같은 수를 두 번 감싸면 다르다.
//==============================================================================
use std::any::Any;
use std::fmt;
use std::rc::Rc;

//==============================================================================
/// 물리의 사용자 값.
///
/// # 예제
/// 몸에 사용자 값을 붙이고 다시 꺼내기
/// ```
/// use vanilla::{BodyDefinition3D, PhysicsUserData3D, PhysicsWorld3D, WorldDefinition3D};
///
/// let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
/// let mut body_definition = BodyDefinition3D::new();
/// body_definition.user_data = PhysicsUserData3D::new(String::from("player"));
/// let body_id = world.create_body(&body_definition);
/// let user_data = world.get_body(body_id).expect("body").get_user_data();
/// assert_eq!(user_data.get::<String>().map(String::as_str), Some("player"));
/// assert!(*user_data == body_definition.user_data);
/// ```
//==============================================================================
#[derive(Clone, Default)]
pub struct PhysicsUserData3D {
	value: Option<Rc<dyn Any>>,
}

impl PhysicsUserData3D {
	//==============================================================================
	/// 값을 감싸 만들기.
	///
	/// # 인자
	/// - `value`: 붙일 값.
	///
	/// # 돌려줌
	/// 그 값을 가리키는 사용자 값.
	//==============================================================================
	pub fn new<T: Any>(value: T) -> PhysicsUserData3D {
		PhysicsUserData3D {
			value: Some(Rc::new(value)),
		}
	}

	//==============================================================================
	/// 이미 나눠 든 값으로 만들기.
	///
	/// # 인자
	/// - `value`: 나눠 든 값. (같은 Rc 로 만든 사용자 값끼리는 같다)
	///
	/// # 돌려줌
	/// 그 값을 가리키는 사용자 값.
	//==============================================================================
	pub fn from_rc(value: Rc<dyn Any>) -> PhysicsUserData3D {
		PhysicsUserData3D {
			value: Some(value),
		}
	}

	//==============================================================================
	/// 비었는지. (원본 null)
	///
	/// # 돌려줌
	/// 값이 없으면 true.
	//==============================================================================
	pub fn is_none(&self) -> bool {
		self.value.is_none()
	}

	//==============================================================================
	/// 값을 그 꼴로 읽기.
	///
	/// # 돌려줌
	/// 값이 있고 꼴이 T 면 그 값, 아니면 None.
	//==============================================================================
	pub fn get<T: Any>(&self) -> Option<&T> {
		self.value.as_ref().and_then(|value| value.downcast_ref::<T>())
	}

	//==============================================================================
	/// 나눠 든 값 반환.
	///
	/// # 돌려줌
	/// 값이 있으면 그 Rc 의 복제, 없으면 None.
	//==============================================================================
	pub fn get_rc(&self) -> Option<Rc<dyn Any>> {
		self.value.clone()
	}
}

impl PartialEq for PhysicsUserData3D {
	//==============================================================================
	/// 둘 다 비었거나 같은 값(Rc 가 같은 자리)을 가리키면 같다. (원본의 === 와 같다)
	//==============================================================================
	fn eq(&self, other: &PhysicsUserData3D) -> bool {
		match (&self.value, &other.value) {
			(None, None) => true,
			(Some(left), Some(right)) => Rc::ptr_eq(left, right),
			_ => false,
		}
	}
}

impl fmt::Debug for PhysicsUserData3D {
	//==============================================================================
	/// 비었으면 PhysicsUserData3D(null), 값이 있으면 그 자리 주소를 적는다.
	//==============================================================================
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match &self.value {
			None => formatter.write_str("PhysicsUserData3D(null)"),
			Some(value) => write!(formatter, "PhysicsUserData3D({:p})", Rc::as_ptr(value)),
		}
	}
}
