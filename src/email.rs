use chrono::{DateTime, TimeZone, Utc};
use imap::Session;
use log::debug;
use mailparse::*;

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use super::blog::{Image, PostInfo, Thumbnail};
use super::settings::Settings;
use super::signatureblock;

use super::conventions;
use conventions::FileConventions;

use super::mishaps::Mishap;

use super::image::thumbnail;

pub fn fetch<T: Read + Write>(
    settings: &Settings,
    imap_session: &mut Session<T>,
) -> Result<Option<String>, Mishap> {
    // fetch message number 1 in this mailbox, along with its RFC822 field.
    // RFC 822 dictates the format of the body of e-mails

    let sequence_set = "1";
    let messages = imap_session.fetch(sequence_set, "RFC822")?;
    let message = if let Some(m) = messages.iter().next() {
        m
    } else {
        return Ok(None);
    };

    // The body will be the mime content of the message (including heeader)
    let body = message.body().expect("message did not have a body!");
    let body = std::str::from_utf8(body)
        .expect("message was not valid utf-8")
        .to_string();

    if settings.expunge {
        imap_session.store(sequence_set, "+FLAGS (\\Seen \\Deleted)")?;
        let _msg_sequence_numbers = imap_session.expunge()?;
    }

    Ok(Some(body))
}

pub fn parse(mime_msg: &str) -> Result<ParsedMail<'_>, Mishap> {
    let bytes = mime_msg.as_bytes();
    let result = mailparse::parse_mail(bytes)?;
    Ok(result)
}

pub fn extract(settings: &Settings, out_dir: &Path, mail: ParsedMail) -> Result<PostInfo, Mishap> {
    if settings.show_outline {
        // Debug output to show the structure of the MIME message
        outline(&mail);
    }

    let sender: String = sender(&mail)?.unwrap_or_else(|| String::from("Someone"));
    let subject: Option<String> = mail.headers.get_first_value("Subject");
    let content: Option<String> = body(&mail)?.map(signatureblock::remove);
    let date: DateTime<Utc> = date(&mail)?.unwrap_or_else(Utc::now);

    // The blog post title will be the subject line, and if that's missing use the body text
    let title = &subject
        .filter(|str| !str.is_empty())
        .or_else(|| content.clone())
        .unwrap_or_else(|| String::from("Untitled"));

    let slug = slug::slugify(title);

    let conventions = FileConventions::new(
        out_dir,
        &settings.media_path,
        &settings.posts_path,
        &date,
        &slug,
    )?;

    let attachments = attachments(&conventions, settings.width, &mail)?;

    let info = PostInfo::new(
        title.to_string(),
        sender,
        content,
        date,
        conventions.permalink(),
        attachments,
        conventions.post_path(),
        conventions.post_filename(),
    );

    debug!("{:#?}", &info);

    Ok(info)
}

fn date(mail: &ParsedMail) -> Result<Option<DateTime<Utc>>, Mishap> {
    match mail.headers.get_first_value("Date") {
        None => Ok(None),
        Some(str) => dateparse(&str)
            .map_err(|e| Mishap::EmailField(e.to_string()))
            .and_then(|seconds| {
                Utc.timestamp_millis_opt(1000_i64 * seconds)
                    .single()
                    .ok_or(Mishap::EmailField(
                        "Invalid date when treated as UTC ms".to_owned(),
                    ))
            })
            .map(Some),
    }
}

fn sender(mail: &ParsedMail) -> Result<Option<String>, MailParseError> {
    let sender_text: Option<String> = mail.headers.get_first_value("From");
    match sender_text {
        None => Ok(None),
        Some(str) => match addrparse(&str) {
            Err(err) => Err(err),
            Ok(addrs) if addrs.is_empty() => Ok(None),
            Ok(addrs) => Ok(addrs
                .extract_single_info()
                .and_then(|info| info.display_name)),
        },
    }
}

fn body(mail: &ParsedMail) -> Result<Option<String>, MailParseError> {
    if mail.ctype.mimetype == "text/plain" {
        mail.get_body().map(Some)
    } else if mail.subparts.is_empty() {
        Ok(None)
    } else {
        let parts: Result<Vec<Option<String>>, MailParseError> =
            mail.subparts.iter().map(body).collect();

        let valid_parts: Result<Vec<String>, MailParseError> =
            parts.map(|os| os.into_iter().flatten().collect());

        match valid_parts {
            Ok(vec) if vec.is_empty() => Ok(None),
            Err(err) => Err(err),
            Ok(vec) => Ok(Some(vec[0].clone())),
        }
    }
}

fn to_vec<T>(o: Option<T>) -> Vec<T> {
    match o {
        Some(v) => vec![v],
        None => Vec::new(),
    }
}

fn find_attachemnts<'a>(mail: &'a ParsedMail<'a>) -> Vec<&'a ParsedMail<'a>> {
    let head: Vec<&ParsedMail> =
        to_vec(Some(mail).filter(|m| m.ctype.mimetype.starts_with("image")));

    let tail = mail.subparts.iter().flat_map(find_attachemnts);

    head.into_iter().chain(tail).collect()
}

fn attachments(
    conventions: &FileConventions,
    width: u16,
    mail: &ParsedMail,
) -> Result<Vec<Image>, Mishap> {
    let mut images = Vec::new();

    for (count, part) in find_attachemnts(mail).iter().enumerate() {
        let mimetype = part.ctype.mimetype.clone();
        let (filename, relative_path) = conventions.attachment_paths(count, &mimetype);
        let bytes = part.get_body_raw()?;
        let _file = save_raw_body(&filename, bytes)?;

        let (thumb_filename, thumb_url) = conventions.thumbnail_paths(count);
        let (width, height) = thumbnail(&filename, &thumb_filename, width)?;

        let thumbnail = Thumbnail {
            file: thumb_filename,
            relative_path: thumb_url,
            width,
            height,
        };

        images.push(Image {
            file: filename,
            relative_path,
            thumbnail,
            mimetype,
        });
    }

    Ok(images)
}

fn save_raw_body(filename: &Path, bytes: Vec<u8>) -> Result<File, Mishap> {
    let mut file = File::create(filename)?;
    file.write_all(bytes.as_slice())?;
    Ok(file)
}

fn outline(mail: &ParsedMail) {
    describe_child("+", mail);
}

fn describe_child(prefix: &str, mail: &ParsedMail) {
    println!(
        "{} {:?} (children: {})",
        &prefix,
        &mail.ctype,
        &mail.subparts.len()
    );
    let indent = String::from("--") + prefix;
    for child in mail.subparts.iter() {
        describe_child(&indent, child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires ImageMagick 7"]
    fn animated_attachment_keeps_its_original_and_has_one_jpeg_thumbnail() {
        // A two-frame, 12 x 8 GIF inside a multipart message.
        let mail = parse(concat!(
            "Content-Type: multipart/mixed; boundary=part\r\n\r\n",
            "--part\r\nContent-Type: image/gif\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "R0lGODlhDAAIAPAAAAAA/wAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQAAAAAACwAAAAA\r\n",
            "DAAIAAACCISPqcvtD2MqACH5BAAAAAAALAAAAAAMAAgAgP+lAAAAAAIIhI+py+0PYyoAOw==\r\n",
            "--part--\r\n",
        ))
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("media")).unwrap();
        let date = Utc.with_ymd_and_hms(2020, 1, 15, 0, 0, 0).unwrap();
        let paths = FileConventions::new(root.path(), "media", "posts", &date, "test").unwrap();

        let images = attachments(&paths, 6, &mail).unwrap();
        assert_eq!(images.len(), 1);
        let image = &images[0];
        assert_eq!(image.mimetype, "image/gif");
        assert_eq!(image.relative_path, "/media/2020/2020-01-15-test-0.gif");
        assert_eq!(
            std::fs::read(&image.file).unwrap(),
            mail.subparts[0].get_body_raw().unwrap()
        );
        let thumb = &image.thumbnail;
        assert_eq!(
            thumb.relative_path,
            "/media/2020/2020-01-15-test-0-thumb.jpg"
        );
        assert!(thumb.file.is_file());
        assert_eq!((thumb.width, thumb.height), (6, 4));
    }
}
