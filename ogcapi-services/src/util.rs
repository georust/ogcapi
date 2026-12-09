#[cfg(feature = "processes")]
use axum::http::HeaderMap;
#[cfg(any(feature = "features", feature = "processes"))]
use axum::http::HeaderName;
use tracing::error;
use url::Url;

/// `url` with `segments` added to its path, each a segment of its own (an id
/// holding `/`, `?` or `#` addresses no other resource), without its query.
pub(crate) fn url_plus_segments(mut url: Url, segments: &[&str]) -> anyhow::Result<Url> {
    url.set_query(None);
    url.set_fragment(None);
    let Ok(mut path) = url.path_segments_mut() else {
        anyhow::bail!("Cannot modify path segments of a URL without a base");
    };
    path.pop_if_empty().extend(segments);
    drop(path);
    Ok(url)
}

/// `url` with its last `remove` segments replaced by `segments`, as
/// [`url_plus_segments`] adds them.
#[cfg(any(feature = "edr", feature = "features", feature = "processes"))]
pub(crate) fn url_replace_segments(
    mut url: Url,
    remove: usize,
    segments: &[&str],
) -> anyhow::Result<Url> {
    let Ok(mut path) = url.path_segments_mut() else {
        anyhow::bail!("Cannot modify path segments of a URL without a base");
    };
    path.pop_if_empty();
    for _ in 0..remove {
        path.pop();
    }
    drop(path);
    url_plus_segments(url, segments)
}

/// The offsets of the pages before and after a page at `offset` of at most
/// `limit` items, of which `returned` were answered and, where known,
/// `matched` match: none before the first page, none after the last.
#[cfg(any(feature = "features", feature = "processes", feature = "stac"))]
pub(crate) fn neighbours(
    offset: usize,
    limit: usize,
    returned: usize,
    matched: Option<u64>,
) -> (Option<usize>, Option<usize>) {
    let previous = (offset > 0).then(|| offset.saturating_sub(limit));
    let further = match matched {
        Some(matched) => matched > offset.saturating_add(limit) as u64,
        None => limit > 0 && returned == limit,
    };
    (previous, further.then(|| offset.saturating_add(limit)))
}

/// The header of a request's preferences (RFC 7240, section 2).
#[cfg(feature = "processes")]
const PREFER: HeaderName = HeaderName::from_static("prefer");

/// The header of the preferences a response honored (RFC 7240, section 3).
#[cfg(feature = "processes")]
pub(crate) const PREFERENCE_APPLIED: HeaderName = HeaderName::from_static("preference-applied");

/// The preferences of a request, in every `Prefer` header, each as stated.
#[cfg(feature = "processes")]
fn preferences(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    headers
        .get_all(PREFER)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
}

/// Whether a request states the preference `token`, with any parameters.
#[cfg(feature = "processes")]
pub(crate) fn prefers(headers: &HeaderMap, token: &str) -> bool {
    preferences(headers).any(|preference| {
        preference
            .split(';')
            .next()
            .is_some_and(|name| name.trim().eq_ignore_ascii_case(token))
    })
}

/// Helper function to read-lock a `RwLock`, recovering from poisoning if necessary.
pub fn read_lock<T>(lock: &std::sync::RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    match lock.read() {
        Ok(guard) => guard,
        Err(poisoned) => {
            error!("RwLock was poisoned, attempting to recover.");
            poisoned.into_inner()
        }
    }
}

/// Helper function to write-lock a `RwLock`, recovering from poisoning if necessary.
pub fn write_lock<T>(lock: &std::sync::RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    match lock.write() {
        Ok(guard) => guard,
        Err(poisoned) => {
            error!("RwLock was poisoned, attempting to recover.");
            poisoned.into_inner()
        }
    }
}

/// The header of the coordinate reference system of a body (Part 2,
/// /req/crs/ogc-crs-header).
#[cfg(feature = "features")]
pub(crate) const CONTENT_CRS: HeaderName = HeaderName::from_static("content-crs");
