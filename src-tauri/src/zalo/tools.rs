use super::{json, visible, voice, AppCore, Value};
use base64::{engine::general_purpose::STANDARD, Engine};
use zalo_app::sync;

fn strval<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default().trim()
}
fn array(d: &Value) -> Result<Vec<String>, String> {
    let v: Vec<String> =
        serde_json::from_value(d["items"].clone()).map_err(|_| "Thiếu danh sách")?;
    if v.is_empty() || v.len() > 200 || v.iter().any(|s| s.trim().is_empty()) {
        return Err("Danh sách không hợp lệ".into());
    }
    Ok(v)
}
fn available(c: &AppCore, id: &str) -> bool {
    !id.is_empty()
        && c.db.is_conversation_hidden(id) == Ok(false)
        && c.db.conversation_pin(id).is_none()
}
fn labels(c: &AppCore) -> Value {
    c.db.setting("sam.labels")
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(Value::is_object)
        .unwrap_or(json!({}))
}
fn parsed(v: &Value) -> Value {
    v.as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_else(|| v.clone())
}
async fn play(c: &AppCore, id: &str, d: &Value) -> Result<Value, String> {
    let mid = strval(d, "msgId");
    let cid = strval(d, "cliMsgId");
    let ts = d["ts"].as_i64().ok_or("Thiếu thời gian")?;
    if c.db
        .is_message_trashed_or_hidden(id, Some(mid), Some(cid), ts)
        || c.db.is_message_deleted(id, Some(mid), Some(cid), ts)
    {
        return Err("Tin không khả dụng".into());
    }
    let (kind, _, raw) =
        c.db.find_message_raw_by_id(id, mid, cid)
            .ok_or("Thiếu tin thoại")?;
    if !matches!(kind.as_str(), "chat.voice" | "chat.voice.msg" | "voice") {
        return Err("Không phải tin thoại".into());
    }
    let v = parsed(&Value::String(raw));
    let p = parsed(&v["params"]);
    let url = [
        &p["m4a"],
        &v["href"],
        &v["voiceUrl"],
        &v["url"],
        &p["href"],
        &p["voiceUrl"],
        &p["url"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .find(|s| s.starts_with("https://"))
    .ok_or("Thiếu link âm thanh")?;
    let src = voice::VoiceSource::parse(url)?;
    let tmp = tempfile::tempdir().map_err(|_| "Không tạo được thư mục tạm")?;
    let saved = c
        .export_media_to_path(id, &src.download_url, &tmp.path().join("clip"))
        .await?;
    let clip = src.prepare(std::path::Path::new(&saved))?;
    let bytes = std::fs::read(clip.path()).map_err(|_| "Không đọc được âm thanh")?;
    let mime = mime_guess::from_path(clip.path())
        .first_raw()
        .unwrap_or("audio/mp4");
    Ok(json!(format!(
        "data:{mime};base64,{}",
        STANDARD.encode(bytes)
    )))
}

pub(super) async fn run(c: &AppCore, id: &str, d: &Value, q: &Value) -> Result<Value, String> {
    let a = strval(d, "action");
    let s = strval(d, "text");
    let uid = strval(d, "uid");
    let num = d["num"].as_i64().unwrap_or_default();
    let mid = strval(d, "msgId");
    let cid = strval(d, "cliMsgId");
    match a {
        "sync" => return sync::start(&std::sync::Arc::new(c.clone())).await,
        "full" => return sync::start_full(&std::sync::Arc::new(c.clone())).await,
        "cancel" => {
            sync::cancel(c).await?;
            return Ok(Value::Null);
        }
        "status" => return sync::status(&c.sync),
        "storage" => {
            let v = c.storage_summary();
            return Ok(
                json!({"db":v.db_bytes,"files":v.files_bytes,"thumbs":v.thumbs_bytes,"count":v.thumbs_count}),
            );
        }
        "clear" => return Ok(json!(c.clear_account_storage(&[], "images", true, false))),
        "labels" => {
            let mut v = labels(c);
            if let Some(m) = v.as_object_mut() {
                m.retain(|k, _| available(c, k));
            }
            return Ok(v);
        }
        "unhide" => {
            if s.len() != 4 || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err("Cần 4 chữ số".into());
            }
            tokio::time::sleep(std::time::Duration::from_millis(750)).await;
            let mut n = 0;
            for t in c.thread_pin_ids() {
                if c.verify_thread_pin(&t, s) {
                    c.set_thread_pin(&t, None)?;
                    n += 1;
                }
            }
            return if n > 0 {
                Ok(json!(n))
            } else {
                Err("Không tìm thấy hội thoại có mã này".into())
            };
        }
        "friends" => return Ok(json!(c.friends_list_refresh(d["force"] == true).await?)),
        "incoming" => return Ok(json!(c.friend_requests_incoming().await?)),
        "lookup" => return c.find_user_by_phone(s).await,
        "request" => return c.send_friend_request(uid, s).await,
        "accept" => return c.accept_friend_request(uid).await,
        "reject" => return c.reject_friend_request(uid).await,
        "unfriend" => return c.remove_friend(uid).await,
        "create" => return c.create_group(s, &array(d)?).await,
        "search" if id.is_empty() => {
            if s.is_empty() {
                return Err("Nhập nội dung cần tìm".into());
            }
            let rows = c.search_messages(None, s, 150)?;
            return Ok(visible(
                rows.into_iter()
                    .filter(|r| available(c, strval(r, "thread_id")))
                    .collect(),
            ));
        }
        _ => {}
    }
    if !available(c, id) {
        return Err("Hội thoại không khả dụng".into());
    }
    match a {
        "search" => Ok(visible(c.search_messages(Some(id), s, 150)?)),
        "around" => {
            let (rows, older, newer) = c.history_around(id, num, 35, 35)?;
            Ok(json!({"rows":visible(rows),"older":older,"newer":newer}))
        }
        "media" => c.thread_media(id).await,
        "voice" => play(c, id, d).await,
        "hide" => {
            if s.len() != 4 {
                return Err("Cần 4 chữ số".into());
            }
            c.set_thread_pin(id, Some(s))?;
            if c.db.conversation_pin(id).is_none() {
                return Err("Chưa lưu được PIN".into());
            }
            Ok(Value::Null)
        }
        "label" => {
            let mut v = labels(c);
            v[id] = json!(s);
            c.db.set_setting("sam.labels", &v.to_string());
            Ok(Value::Null)
        }
        "pin" => c.set_pin_conversation(id, d["on"] == true).await,
        "mute" => {
            c.set_mute(
                id,
                if num == 0 { 3 } else { 1 },
                if num == 0 { -1 } else { num },
            )
            .await
        }
        "react" => c.send_reaction(id, mid, cid, s).await,
        "recall" => c.recall_message(id, mid, cid).await,
        "delete" => c.delete_message(id, mid, cid, uid, true).await,
        "forward" => {
            let targets = array(d)?;
            if !targets.iter().all(|t| available(c, t)) {
                return Err("Nơi nhận không khả dụng".into());
            }
            c.forward_message_by_id(id, mid, cid, &targets).await
        }
        "star" => c.toggle_star(id, num, s),
        "card" => c.send_contact_card(id, uid, None).await,
        "remind" => c.reminder_create(id, s, num, "⏰").await,
        "reminders" => c.reminder_list(id).await,
        "poll" => {
            c.poll_create(id, s, &array(d)?, d["multi"] == true, true, false, false, 0)
                .await
        }
        "polls" => Ok(json!(c.db.polls_for_thread(id, 50))),
        "detail" => c.poll_detail(num).await,
        "vote" => {
            c.poll_vote(
                num,
                &serde_json::from_value::<Vec<i64>>(d["choices"].clone())
                    .map_err(|_| "Thiếu lựa chọn")?,
            )
            .await
        }
        "addOption" => c.poll_add_option(num, &array(d)?, &[]).await,
        "closePoll" => c.poll_lock(num).await,
        "group" => c.group_info(id).await,
        "invite" => c.group_invite_members(id, &array(d)?).await,
        "remove" => c.group_remove_members(id, &array(d)?).await,
        "rename" => c.rename_group(id, s).await,
        "leave" => c.group_leave(id, false).await,
        "packs" => c.list_sticker_packs().await,
        "pack" => c.get_pack_stickers(num).await,
        "stickers" => c.search_stickers(s).await,
        "sticker" => {
            c.send_sticker(
                id,
                num,
                d["cat"].as_i64().unwrap_or_default(),
                d["kind"].as_i64(),
            )
            .await
        }
        "gifs" if s.is_empty() => c.gif_trending(0, 24).await,
        "gifs" => c.gif_search(s, 0, 24).await,
        "gif" => {
            c.send_gif(
                id,
                s,
                strval(d, "preview"),
                d["w"].as_i64().unwrap_or(240),
                d["h"].as_i64().unwrap_or(240),
            )
            .await
        }
        "paste" => {
            let bytes = STANDARD.decode(s).map_err(|_| "Ảnh không hợp lệ")?;
            if bytes.len() > 10 * 1024 * 1024 {
                return Err("Ảnh vượt 10 MB".into());
            }
            let ext = match image::guess_format(&bytes) {
                Ok(image::ImageFormat::Png) => "png",
                Ok(image::ImageFormat::Jpeg) => "jpg",
                Ok(image::ImageFormat::WebP) => "webp",
                _ => return Err("Chỉ nhận PNG, JPEG, WebP".into()),
            };
            let tmp = tempfile::tempdir().map_err(|_| "Không tạo được thư mục tạm")?;
            let p = tmp.path().join(format!("Anh.{ext}"));
            std::fs::write(&p, bytes).map_err(|_| "Không lưu được ảnh")?;
            c.send_file(id, p.to_str().ok_or("Tên tệp lỗi")?).await
        }
        "files" => {
            let paths = q["paths"].as_array().ok_or("Chưa chọn tệp")?;
            for (i, p) in paths.iter().enumerate() {
                c.send_file_with_caption(
                    id,
                    p.as_str().ok_or("Tên tệp lỗi")?,
                    if i == 0 { s } else { "" },
                )
                .await
                .map_err(|e| format!("Đã gửi {i}/{} tệp. {e}", paths.len()))?;
            }
            Ok(json!(paths.len()))
        }
        _ => Err("Tác vụ không hỗ trợ".into()),
    }
}
