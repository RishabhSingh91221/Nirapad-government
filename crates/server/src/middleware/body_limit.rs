//! Body size limits: 64 KiB default, 5 MiB on upload routes.

pub const DEFAULT_LIMIT: usize = 64 * 1024;
pub const UPLOAD_LIMIT: usize = 5 * 1024 * 1024;

pub fn limit_for_path(path: &str) -> usize {
    if path.starts_with("/v1/uploads") || path.starts_with("/v1/media") {
        UPLOAD_LIMIT
    } else {
        DEFAULT_LIMIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_gets_larger_limit() {
        assert_eq!(limit_for_path("/v1/uploads"), UPLOAD_LIMIT);
        assert_eq!(limit_for_path("/v1/auth/login"), DEFAULT_LIMIT);
    }
}
