/// Format a signed bigint as PostgreSQL 13 pg_size_pretty does, keeping
/// one extra bit at each unit transition for rounding away from zero.
pub fn pretty_size(bytes: i64) -> String {
    // PostgreSQL 13 also prints INT64_MIN literally in bytes.
    if bytes == i64::MIN || bytes.unsigned_abs() < 10240 {
        return format!("{bytes} bytes");
    }
    let mut twice = bytes / 512;
    for unit in ["kB", "MB", "GB"] {
        if twice.unsigned_abs() < 20479 {
            return format!("{} {unit}", (twice + twice.signum()) / 2);
        }
        twice /= 1024;
    }
    format!("{} TB", (twice + twice.signum()) / 2)
}
