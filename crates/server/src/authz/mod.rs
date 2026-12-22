//! Access control: roles, RBAC, route policy, and the enforcement gate.

pub mod enforce;
pub mod policy;
pub mod rbac;

pub use enforce::{enforce, AuthContext, CSRF_HEADER, STEP_UP_WINDOW_SECS};
pub use policy::{PolicyEntry, RoutePolicy, StepUp};
pub use rbac::{require_any_role, require_role, Role, RoleError};
