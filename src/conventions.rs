use chrono::{DateTime, Utc};
use std::fs;
use std::io::Error;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug)]
pub struct FileConventions {
    post_media_dir: PathBuf,
    post_media_url: String,
    permalink: String,
    stem: String,
    post_path: String,
    post_filename: PathBuf,
}

impl FileConventions {
    pub fn new(
        output_dir: &Path,
        media_path: &str,
        posts_path: &str,
        date: &DateTime<Utc>,
        slug: &str,
    ) -> Result<FileConventions, Error> {
        // Media (i.e., images) will be in seperate yearly subdirectories:
        let mut post_media_dir = output_dir.to_path_buf();
        post_media_dir.push(media_path);
        let year = date.format("%Y").to_string();
        post_media_dir.push(&year);

        if !post_media_dir.exists() {
            fs::create_dir(&post_media_dir)?;
        }

        // Corresponding URL:
        let post_media_url = format!("/{}/{}", &media_path, &year);

        // All filenames will start with this pattern:
        let stem = format!("{}-{}", date.format("%Y-%m-%d"), slug);

        // The blog post is a single filename:
        let mut post_filename = output_dir.to_path_buf();
        post_filename.push(posts_path);
        post_filename.push(format!("{}.md", stem));

        let post_path = format!("{}/{}.md", &posts_path, stem);

        // The permalink is the slug, with no date information:
        let permalink = format!("/{}", &slug);

        Ok(FileConventions {
            post_media_dir,
            post_media_url,
            permalink,
            stem,
            post_path,
            post_filename,
        })
    }

    pub fn post_filename(&self) -> PathBuf {
        self.post_filename.clone()
    }

    pub fn post_path(&self) -> String {
        self.post_path.clone()
    }

    pub fn permalink(&self) -> String {
        self.permalink.clone()
    }

    pub fn attachment_paths(&self, count: usize, mimetype: &str) -> (PathBuf, String) {
        // Only allow known extensions in paths derived from email headers.
        let extension = match mimetype {
            "image/png" | "image/x-png" => "png",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/avif" => "avif",
            "image/heic" => "heic",
            "image/heif" => "heif",
            "image/bmp" | "image/x-ms-bmp" => "bmp",
            "image/tiff" => "tiff",
            // Preserve existing names for JPEGs and unrecognized image types.
            _ => "jpg",
        };
        self.media_paths(format!("{}-{}.{}", self.stem, count, extension))
    }

    pub fn thumbnail_paths(&self, count: usize) -> (PathBuf, String) {
        self.media_paths(format!("{}-{}-thumb.jpg", self.stem, count))
    }

    fn media_paths(&self, name: String) -> (PathBuf, String) {
        (
            self.post_media_dir.join(&name),
            format!("{}/{}", self.post_media_url, name),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn attachment_paths_use_the_same_extension_on_disk_and_in_urls() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("media")).unwrap();
        let date = Utc.with_ymd_and_hms(2020, 1, 15, 0, 0, 0).unwrap();
        let paths = FileConventions::new(root.path(), "media", "posts", &date, "test").unwrap();

        for (mimetype, extension) in [
            ("image/jpeg", "jpg"),
            ("image/png", "png"),
            ("image/x-png", "png"),
            ("image/gif", "gif"),
            ("image/webp", "webp"),
            ("image/avif", "avif"),
            ("image/heic", "heic"),
            ("image/heif", "heif"),
            ("image/bmp", "bmp"),
            ("image/x-ms-bmp", "bmp"),
            ("image/tiff", "tiff"),
            ("image/unknown", "jpg"),
        ] {
            let (file, url) = paths.attachment_paths(2, mimetype);
            let expected = format!("media/2020/2020-01-15-test-2.{extension}");
            assert_eq!(file, root.path().join(&expected));
            assert_eq!(url, format!("/{expected}"));
        }

        let (file, url) = paths.thumbnail_paths(2);
        assert_eq!(
            file,
            root.path().join("media/2020/2020-01-15-test-2-thumb.jpg")
        );
        assert_eq!(url, "/media/2020/2020-01-15-test-2-thumb.jpg");
    }
}
