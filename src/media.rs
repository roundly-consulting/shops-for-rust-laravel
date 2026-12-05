//! Catalog media (the PHP `ConfiguresCatalogMedia`): the settings every catalog bucket shares,
//! and the URL rule the catalog readers share.

use media_library_for_rust_laravel::{Media, MediaBucket, ModelMedia, ModelRef};

use crate::config::ShopsConfig;
use crate::error::ShopsError;

/// The web image types every catalog bucket accepts.
pub const CATALOG_IMAGE_MIME_TYPES: [&str; 5] = ["image/jpeg", "image/png", "image/webp", "image/gif", "image/avif"];

/// The package settings as the media registration reads them (the defaults when the section is
/// missing; a junk width or size is left out here and fails the boot instead).
pub(crate) fn settings(config: &laravel::config::Config) -> ShopsConfig {
    config.get::<ShopsConfig>().cloned().unwrap_or_default()
}

/// A catalog bucket called `name`: web images, the configured disk, visibility, responsive
/// width ladder and size cap.
pub(crate) fn catalog_bucket(name: &str, settings: &ShopsConfig) -> MediaBucket {
    let mut bucket = MediaBucket::new(name).accepts_mime_types(CATALOG_IMAGE_MIME_TYPES);
    if let Some(disk) = settings.media_disk() {
        bucket = bucket.use_disk(disk);
    }
    bucket = if settings.media_public {
        bucket.public()
    } else {
        bucket.private()
    };
    bucket = bucket.responsive_widths(settings.responsive_widths().ok().flatten());
    if let Ok(Some(size)) = settings.max_file_size() {
        bucket = bucket.max_file_size(size);
    }
    bucket
}

/// The URL of a catalog image: `variant` when it has been generated, else the original. No
/// image: the bucket's first media URL (its fallback URL, else `""`).
pub(crate) async fn url(
    owner: ModelRef,
    bucket: &str,
    media: Option<&Media>,
    variant: &str,
) -> Result<String, ShopsError> {
    let Some(media) = media else {
        return Ok(ModelMedia::new(owner).url(bucket, "").await?);
    };
    let variant = if variant.is_empty() || media.has_generated_variant(variant) {
        variant
    } else {
        ""
    };
    let library = media_library_for_rust_laravel::media_library().await?;
    Ok(library.url(media, variant).await?)
}
