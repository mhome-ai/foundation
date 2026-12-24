//! Response headers shared by the native file gateway and Host read adapter.
pub(crate) const RESPONSE_HEADERS: &[&str] = &[
    "content-type",
    "content-length",
    "content-range",
    "accept-ranges",
    "etag",
    "last-modified",
    "content-encoding",
    "content-disposition",
    "retry-after",
    "x-meow-object-id",
    "x-meow-content-sha256",
];
