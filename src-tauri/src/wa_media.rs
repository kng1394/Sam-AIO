use super::*;
use whatsapp_rust::{
    download::{ClientDownloadError, DownloadLimits, DownloadParams},
    features::{MediaReuploadRequest, MediaRetryResult},
    wacore::{download::Downloadable, types::message_ref::{MessageId, MessageRef}},
    waproto::codec,
};

fn part(msg: &wa::Message) -> Option<(&'static str, &dyn Downloadable, &str)> {
    if msg.is_view_once() {
        return None;
    }
    let base = msg.get_base_message();
    if let Some(img) = base.image_message.as_option() {
        Some((
            "photo",
            img,
            img.mimetype.as_deref().unwrap_or("image/jpeg"),
        ))
    } else if let Some(clip) = base.video_message.as_option() {
        Some((
            "video",
            clip,
            clip.mimetype.as_deref().unwrap_or("video/mp4"),
        ))
    } else if let Some(audio) = base.audio_message.as_option() {
        Some((
            "audio",
            audio,
            audio.mimetype.as_deref().unwrap_or("audio/ogg"),
        ))
    } else if let Some(sticker) = base.sticker_message.as_option() {
        Some(("sticker", sticker, "image/webp"))
    } else if let Some(doc) = base.document_message.as_option() {
        let mime = doc
            .mimetype
            .as_deref()
            .unwrap_or("application/octet-stream");
        match mime {
            "image/png" | "image/jpeg" | "image/webp" | "image/gif" | "image/heic" => {
                Some(("photo", doc, mime))
            }
            "video/mp4" | "video/quicktime" | "video/webm" => Some(("video", doc, mime)),
            _ => Some(("file", doc, mime)),
        }
    } else {
        None
    }
}

pub(super) fn store(db: &Connection, id: &str, mid: &str, msg: &wa::Message) -> Result<()> {
    if mid.is_empty() {
        return Ok(());
    }
    let Some((kind, file, _)) = part(msg) else {
        return Ok(());
    };
    let base = msg.get_base_message();
    let mut raw = vec![];
    codec::message_encode_into(base, &mut raw);
    let name = base
        .document_message
        .as_option()
        .and_then(|d| d.file_name.as_deref())
        .unwrap_or(match kind {
            "video" => "WhatsApp.mp4",
            "photo" => "WhatsApp.jpg",
            "audio" => "WhatsApp.ogg",
            "sticker" => "WhatsApp.webp",
            _ => "WhatsApp.bin",
        });
    let info = json!({"name":name,"kind":kind,"size":file.file_length(),"caption":base.get_caption().unwrap_or_default()});
    db.execute("INSERT INTO media(chat,mid,info,raw) VALUES(?,?,?,?) ON CONFLICT(chat,mid) DO UPDATE SET info=excluded.info,raw=excluded.raw",
        params![id,mid,info.to_string(),raw])?;
    Ok(())
}

pub(super) async fn download(db: &Archive, client: &Client, q: &Value) -> Result<Value> {
    let id = q["id"].as_str().ok_or_else(|| anyhow!("chat"))?;
    let mid = q["detail"]["mid"].as_str().ok_or_else(|| anyhow!("mid"))?;
    ensure!(supported(id));
    let (chat, raw, mine, author): (String, Vec<u8>, bool, String) = with_db(db, |db| {
        let chat = resolve(db, id)?;
        let (raw, mine, author) = db.query_row(
            "SELECT raw,mine,author FROM media JOIN messages USING(chat,mid) WHERE chat=? AND mid=?",
            params![chat, mid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).context("Không tìm thấy dữ liệu tệp trong lịch sử WhatsApp.")?;
        Ok((chat, raw, mine, author))
    })?;
    let msg = codec::message_decode(&raw)?;
    let (kind, file, declared) = part(&msg).ok_or_else(|| anyhow!("media"))?;
    let saving = q["op"] == "save";
    ensure!(saving || kind != "file");
    let max = if saving {
        128
    } else {
        match kind {
            "video" => 128,
            "photo" => 20,
            _ => 2,
        }
    } * 1024
        * 1024;
    ensure!(file.file_length().is_none_or(|n| n <= max), "Tệp vượt giới hạn tải.");
    let download = client.download(file, DownloadLimits::new(max + 1024, max)).await;
    let bytes = match download {
        Ok(bytes) => bytes,
        Err(ClientDownloadError::ReferenceRejected(_) | ClientDownloadError::NoHostsAfterRefresh(_)) => {
            let recovered: Result<Vec<u8>> = async {
                let chat: Jid = chat.parse()?;
                let sender: Option<Jid> = author.parse().ok();
                let target = MessageRef::new(&chat, MessageId::new(mid)?, sender.as_ref(), mine)?;
                let media_key = file.media_key().and_then(|key| key.try_into().ok())
                    .context("Thiếu khóa tệp.")?;
                let digest = file.file_sha256().context("Thiếu mã kiểm tra tệp.")?;
                let retry = client.media_reupload().request(&MediaReuploadRequest { target, media_key }).await?;
                let MediaRetryResult::Success { direct_path, .. } = retry else {
                    return Err(anyhow!("Điện thoại không còn bản gốc."));
                };
                let refreshed = DownloadParams::reupload(
                    direct_path, media_key, digest, file.file_length().unwrap_or(0), file.app_info(),
                )?;
                Ok(client.download(&refreshed, DownloadLimits::new(max + 1024, max)).await?)
            }.await;
            match recovered {
                Ok(bytes) => bytes,
                Err(_) if !saving && kind == "photo" => {
                    let thumbnail = msg.image_message.as_option().and_then(|image| image.jpeg_thumbnail.as_deref())
                        .filter(|bytes| bytes.starts_with(b"\xff\xd8"))
                        .context("Ảnh gốc đã hết hạn. Không có ảnh xem trước.")?;
                    return Ok(send_parts(q, thumbnail, "image/jpeg"));
                }
                Err(_) => return Err(anyhow!("Tệp đã hết hạn và điện thoại không gửi lại được.")),
            }
        }
        Err(error) => return Err(anyhow!("Không tải được tệp WhatsApp: {error}")),
    };
    ensure!(!bytes.is_empty(), "WhatsApp trả về tệp trống.");
    if saving {
        use std::io::Write;
        let path = Path::new(q["path"].as_str().ok_or_else(|| anyhow!("path"))?);
        let mut out =
            tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| anyhow!("folder"))?)?;
        out.write_all(&bytes)?;
        out.persist_noclobber(path)?;
        return Ok(Value::Null);
    }
    let mime = if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8") {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else {
        match declared.split(';').next().unwrap_or_default() {
            m @ ("video/mp4" | "video/webm" | "video/quicktime" | "image/avif" | "image/heic") => m,
            _ => return Err(anyhow!("Định dạng tệp này không hỗ trợ xem trực tiếp.")),
        }
    };
    Ok(send_parts(q, &bytes, mime))
}

fn send_parts(q: &Value, bytes: &[u8], mime: &str) -> Value {
    for chunk in bytes.chunks(256 * 1024) {
        emit(
            "waPart",
            json!({"seq":q["seq"],"data":STANDARD.encode(chunk)}),
        );
    }
    json!({"mime":mime})
}
