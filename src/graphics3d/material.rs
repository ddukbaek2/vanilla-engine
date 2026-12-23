//==============================================================================
//! PBR 재질의 옛 이름. (원본 graphics3d/material.js, litmaterial.rs 의 LitMaterial 을 옛 이름으로 낸다)
//! - Material 은 LitMaterial 과 같은 타입이다. (Material::new, create_from_description 이 모두 그대로 돈다)
//! - 이 모듈 길로 부르던 코드가 그대로 돌게 남겨 둔다. 새 코드는 LitMaterial 을 쓴다. 다음 판부터 Material 은 모든 재질의 바탕의 이름이 된다.
//!
//! # 예제
//! 옛 이름과 새 이름은 같은 타입
//! ```rust
//! use vanilla::{LitMaterial, LitMaterialOptions, Material};
//!
//! let material: Material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.5, ..LitMaterialOptions::default() });
//! assert_eq!(material.get_roughness_factor(), 0.5);
//! ```
//==============================================================================
pub use crate::graphics3d::litmaterial::*;

/// PBR 재질의 옛 이름. (LitMaterial 과 같은 타입)
pub type Material = LitMaterial;
