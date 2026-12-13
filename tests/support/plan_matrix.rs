//! Pinned provider and corpus matrix shared by collection and reporting.

/// Freeze the complete input, including records absent from pruned metadata.
pub(crate) const INPUTS: [(&str, usize, &str); 3] = [
    (
        "demo",
        382,
        "e8b29501a41b85a964020d10002ca13c0af436fe91c9124ba4c7e57e8bb2f016",
    ),
    (
        "buh",
        636,
        "f2a2c40994c2d0039af3c3d1d01f0234a928a7b63f7e6c965b36dac9a2f7513c",
    ),
    (
        "unf",
        708,
        "15398f561b422cff267d3328e268fd760ea8f6d58deb55bd2813a82667df85bc",
    ),
];

/// Restrict SQL Server to the demo fixture in both offline and live runs.
pub(crate) fn providers(name: &str) -> &'static [&'static str] {
    match name {
        "demo" => &["postgres", "mssql"],
        "buh" | "unf" => &["postgres"],
        _ => &[],
    }
}
