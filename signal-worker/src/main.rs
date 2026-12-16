mod groups;
mod media;
mod transfer;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::{StreamExt, channel::oneshot};
use presage::proto::{
    EditMessage, TypingMessage,
    data_message::{
        Delete, PinMessage, PollCreate, PollTerminate, PollVote, Quote, Reaction, Sticker,
        UnpinMessage, pin_message,
    },
    receipt_message, typing_message,
};
use presage::{
    Manager,
    libsignal_service::{
        configuration::SignalServers,
        content::{Content, ContentBody, DataMessage, GroupContextV2},
        protocol::ServiceId,
        sender::AttachmentSpec,
    },
    manager::Registered,
    model::{identity::OnNewIdentity, messages::Received},
    proto::sync_message::Content as SyncContent,
    store::{ContentExt, ContentsStore, MessagesQueryParams, StateStore, Thread},
};

const MAX_UPLOAD: u64 = 100 * 1024 * 1024;
const MAX_FILES: usize = 10;

/// Error text that is safe to show in the chat UI as-is.
#[derive(Debug)]
struct UserMsg(String);
impl std::fmt::Display for UserMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for UserMsg {}
fn user(msg: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(UserMsg(msg.into()))
}
fn user_text(e: &anyhow::Error, fallback: &str) -> String {
    e.chain()
        .find_map(|c| c.downcast_ref::<UserMsg>())
        .map(|m| m.0.clone())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Text and attachment sends. Runs on the outbound queue so uploads never
/// stall message reception or other commands.
async fn outbound(m: &mut Client, t: &Thread, q: &Value) -> Result<()> {
    let detail = &q["detail"];
    let ts = send_ts(q);
    let caption = q["text"].as_str().filter(|s| !s.trim().is_empty());
    if already_sent(m, t, ts, caption).await {
        return Ok(());
    }
    let mut d = DataMessage {
        timestamp: Some(ts),
        ..Default::default()
    };
    apply_options(&mut d, detail);
    d.quote = quote(m, t, detail).await;
    if q["op"] == "send" {
        d.body = Some(caption.ok_or_else(|| user("Tin nhắn trống"))?.into());
        return deliver_with_retry(m, t, d, ts).await;
    }
    let paths: Vec<PathBuf> = match q["paths"].as_array() {
        Some(arr) => arr.iter().filter_map(Value::as_str).map(PathBuf::from).collect(),
        None => q["path"].as_str().map(PathBuf::from).into_iter().collect(),
    };
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(user(format!("Chọn từ 1 đến {MAX_FILES} tệp")));
    }
    let total = paths.len();
    for (i, path) in paths.iter().enumerate() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "tệp".into());
        emit(
            "signalUpload",
            json!({"seq":q["seq"],"index":i+1,"total":total,"name":name}),
        );
        let unreadable = || user(format!("Không đọc được {name}"));
        let len = tokio::fs::metadata(path).await.map_err(|_| unreadable())?.len();
        if len == 0 || len > MAX_UPLOAD {
            return Err(user(format!("{name}: Signal chỉ gửi tệp từ 1 byte đến 100 MiB")));
        }
        let bytes = tokio::fs::read(path).await.map_err(|_| unreadable())?;
        let mime = mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string();
        let voice = detail["voice"].as_bool().unwrap_or(false) && mime.starts_with("audio/");
        let file = if voice {
            media::Prepared { bytes, mime, name: name.clone(), size: None }
        } else {
            let original = name.clone();
            tokio::task::spawn_blocking(move || media::prepare(bytes, mime, original)).await?
        };
        let spec = AttachmentSpec {
            content_type: file.mime,
            length: file.bytes.len(),
            file_name: Some(file.name),
            preview: None,
            voice_note: voice.then_some(true),
            borderless: None,
            width: file.size.map(|s| s.0),
            height: file.size.map(|s| s.1),
            caption: None,
            blur_hash: None,
        };
        let failed = || user(format!("Tải {name} lên Signal thất bại. Kiểm tra mạng rồi thử lại."));
        let pointer = m
            .upload_attachment(spec, file.bytes)
            .await
            .map_err(|_| failed())?
            .map_err(|_| failed())?;
        d.attachments.push(pointer);
    }
    if let Some(c) = caption {
        d.body = Some(c.into());
    }
    deliver_with_retry(m, t, d, ts).await
}

/// The UI picks the timestamp so a resend reuses it and Signal apps drop the copy.
fn send_ts(q: &Value) -> u64 {
    let now = now();
    q["detail"]["clientTs"]
        .as_u64()
        .filter(|ts| ts.abs_diff(now) <= 24 * 3600 * 1000)
        .unwrap_or(now)
}

/// Presage stores a sent message only after the server accepted it.
async fn already_sent(m: &Client, t: &Thread, ts: u64, body: Option<&str>) -> bool {
    let me: ServiceId = m.registration_data().service_ids.aci().into();
    let stored = m.store().message(t, ts).await.ok().flatten();
    own_copy(stored.as_ref(), me, body)
}
fn own_copy(c: Option<&Content>, me: ServiceId, body: Option<&str>) -> bool {
    c.is_some_and(|c| c.metadata.sender == me && data(c).is_some_and(|d| d.body.as_deref() == body))
}

/// A busy loop delays both clocks equally; only a sleep moves wall time alone.
fn slept(wall: Duration, mono: Duration) -> bool {
    wall > mono + Duration::from_secs(10)
}

async fn deliver_with_retry(m: &mut Client, t: &Thread, d: DataMessage, ts: u64) -> Result<()> {
    let body = d.body.clone();
    let first = tokio::time::timeout(Duration::from_secs(25), deliver(m, t, d.clone(), ts)).await;
    if matches!(first, Ok(Ok(()))) || already_sent(m, t, ts, body.as_deref()).await {
        return Ok(());
    }
    // Stale socket after sleep or a network hop. Same timestamp, so a copy that got through is dropped.
    tokio::time::sleep(Duration::from_millis(500)).await;
    deliver(m, t, d, ts).await
}

/// Build a reply quote from the stored original. Signal drops quotes whose
/// author is missing or not an ACI, which made replies arrive as plain text.
async fn quote(m: &Client, t: &Thread, detail: &Value) -> Option<Quote> {
    use presage::proto::data_message::quote::{QuotedAttachment, Type};
    let id = detail["replyTs"].as_u64()?;
    let target = m.store().message(t, id).await.ok().flatten();
    let me: ServiceId = m.registration_data().service_ids.aci().into();
    let author = match &target {
        Some(c) if matches!(c.body, ContentBody::SynchronizeMessage(_)) => me,
        Some(c) => c.metadata.sender,
        None => detail["replyAuthor"]
            .as_str()
            .and_then(ServiceId::parse_from_service_id_string)
            .unwrap_or(me),
    };
    if !matches!(author, ServiceId::Aci(_)) {
        return None;
    }
    let original = target.as_ref().and_then(data);
    let attachments = original
        .map(|d| {
            d.attachments
                .iter()
                .take(1)
                .map(|a| QuotedAttachment {
                    content_type: a.content_type.clone(),
                    file_name: a.file_name.clone(),
                    thumbnail: None,
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Quote {
        id: Some(id),
        author_aci: Some(author.service_id_string()),
        author_aci_binary: Some(author.service_id_binary()),
        text: original
            .and_then(|d| d.body.clone())
            .or_else(|| detail["replyText"].as_str().map(str::to_string)),
        attachments,
        r#type: Some(Type::Normal as i32),
        ..Default::default()
    })
}

fn apply_options(d: &mut DataMessage, detail: &Value) {
    if let Some(exp) = detail["expire"].as_u64() {
        d.expire_timer = Some(exp as u32);
    }
    if detail["viewOnce"].as_bool().unwrap_or(false) {
        d.is_view_once = Some(true);
    }
}

async fn deliver(m: &mut Client, t: &Thread, mut d: DataMessage, ts: u64) -> Result<()> {
    match t {
        Thread::Contact(s) => {
            m.send_message(*s, d, ts).await?;
        }
        Thread::Group(g) => {
            let group = m.store().group(*g).await?.context("Thiếu thông tin nhóm")?;
            d.group_v2 = Some(GroupContextV2 {
                master_key: Some(g.to_vec()),
                revision: Some(group.revision),
                ..Default::default()
            });
            m.send_message_to_group(g, d, ts).await?;
        }
    }
    Ok(())
}
use presage_store_sqlite::SqliteStore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
type Client = Manager<SqliteStore, Registered>;

fn emit(event: &str, data: Value) {
    println!("SAM8:{}", json!({"event":event,"data":data}));
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn key(t: &Thread) -> String {
    match t {
        Thread::Contact(s) => s.service_id_string(),
        Thread::Group(g) => format!("group-{}", hex::encode(Sha256::digest(g))),
    }
}
fn data(c: &Content) -> Option<&DataMessage> {
    let d = match &c.body {
        ContentBody::DataMessage(d) => d,
        ContentBody::SynchronizeMessage(s) => match s.content.as_ref()? {
            SyncContent::Sent(sent) => sent.message.as_ref()?,
            _ => return None,
        },
        _ => return None,
    };
    Some(d)
}
fn text(c: &Content) -> Option<String> {
    let d = data(c)?;
    if d.is_view_once.unwrap_or(false) {
        return Some("[Xem một lần trên điện thoại]".into());
    }
    if d.expire_timer.unwrap_or(0) > 0
        && c.timestamp()
            .saturating_add(u64::from(d.expire_timer()) * 1000)
            <= now()
    {
        return None;
    }
    let mut body = d.body.clone().unwrap_or_default();
    if let Some(p) = &d.poll_create
        && body.is_empty()
    {
        body = format!("[Bình chọn] {}", p.question());
    }
    if d.sticker.is_some() {
        body.push_str("[Sticker]")
    }
    if body.is_empty() {
        body = d
            .preview
            .first()
            .and_then(|p| p.url.clone())
            .unwrap_or_default();
    }
    for a in &d.attachments {
        if !body.is_empty() {
            body.push('\n')
        }
        body.push_str(&format!(
            "[{}]",
            a.file_name.as_deref().unwrap_or("Tệp đính kèm")
        ));
    }
    (!body.is_empty()).then_some(body)
}

fn edit_of(c: &Content) -> Option<&EditMessage> {
    match &c.body {
        ContentBody::EditMessage(edit) => Some(edit),
        ContentBody::SynchronizeMessage(sync) => match sync.content.as_ref()? {
            SyncContent::Sent(sent) => sent.edit_message.as_ref(),
            _ => None,
        },
        _ => None,
    }
}

// Presage's timestamp() returns the target for edits, not the indexed SQLite row.
fn row_time(c: &Content) -> u64 {
    c.metadata.client_timestamp.timestamp_millis() as u64
}

struct Inbox {
    db: SqlitePool,
    peers: HashMap<String, Thread>,
    names: HashMap<String, String>,
    /// Per-thread summary cache: thread key -> (max_row_ts, last_preview, last_msg_ts).
    summaries: HashMap<String, (i64, String, u64)>,
    /// Last time contacts & groups were synced from SQLite into `peers`/`names`.
    last_directory_sync: Option<tokio::time::Instant>,
    me: ServiceId,
}
impl Inbox {
    // Read only revisions for this page. Keep the original sender, quote, media and expiry.
    async fn page(
        &self,
        store: &SqliteStore,
        t: &Thread,
        end: u64,
        limit: u64,
    ) -> Result<Vec<(Content, bool)>> {
        let page = store
            .messages(t, MessagesQueryParams::from(..end).limit(limit))
            .await?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let Some(last) = page.last() else {
            return Ok(vec![]);
        };
        let (peer, group) = match t {
            Thread::Contact(s) => (Some(s.raw_uuid()), None),
            Thread::Group(g) => (None, Some(g.as_slice())),
        };
        let revisions: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT e.target,MAX(e.ts) FROM sam_edits e JOIN threads t ON t.id=e.thread_id
             JOIN thread_messages orig ON orig.thread_id=e.thread_id AND orig.ts=e.target
             JOIN thread_messages rev ON rev.thread_id=e.thread_id AND rev.ts=e.ts
             WHERE (t.recipient_id=? OR t.group_master_key=?) AND e.target BETWEEN ? AND ?
             AND rev.sender_service_id=orig.sender_service_id GROUP BY e.target",
        )
        .bind(peer)
        .bind(group)
        .bind(row_time(last) as i64)
        .bind(row_time(&page[0]) as i64)
        .fetch_all(&self.db)
        .await?;
        let revisions: HashMap<_, _> = revisions.into_iter().collect();
        let mut rows = Vec::with_capacity(page.len());
        for mut c in page {
            let mut edited = false;
            if let Some(&revision) = revisions.get(&(row_time(&c) as i64))
                && let Some(update) = store.message(t, revision as u64).await?
                && update.metadata.sender == c.metadata.sender
                && let Some(body) = edit_of(&update)
                    .and_then(|e| e.data_message.as_ref())
                    .and_then(|d| d.body.as_ref())
                    .filter(|s| !s.trim().is_empty())
            {
                let original = match &mut c.body {
                    ContentBody::DataMessage(d) => Some(d),
                    ContentBody::SynchronizeMessage(sync) => match sync.content.as_mut() {
                        Some(SyncContent::Sent(sent)) => sent.message.as_mut(),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(d) = original.filter(|d| d.body.is_some() && !d.is_view_once()) {
                    d.body = Some(body.clone());
                    edited = true;
                }
            }
            rows.push((c, edited));
        }
        Ok(rows)
    }

    async fn list(&mut self, store: &SqliteStore) -> Result<Value> {
        let refresh_directory = self
            .last_directory_sync
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
        let mut peers = if refresh_directory {
            HashMap::new()
        } else {
            self.peers.clone()
        };
        let mut names = if refresh_directory {
            sqlx::query_as::<_, (String, String)>("SELECT id,name FROM sam_names")
                .fetch_all(&self.db)
                .await?
                .into_iter()
                .collect()
        } else {
            self.names.clone()
        };
        if refresh_directory {
            for (id, name) in sqlx::query_as::<_, (String, String)>("SELECT id,name FROM sam_contacts")
                .fetch_all(&self.db)
                .await?
            {
                if let Some(service) = ServiceId::parse_from_service_id_string(&id) {
                    names.insert(id.clone(), name);
                    peers.insert(id, Thread::Contact(service));
                }
            }
            for contact in store.contacts().await? {
                let c = contact?;
                let t = Thread::Contact(ServiceId::Aci(c.uuid.into()));
                let id = key(&t);
                let name = if c.name.is_empty() {
                    c.phone_number
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| id.clone())
                } else {
                    c.name
                };
                if name != id || !names.contains_key(&id) {
                    names.insert(id.clone(), name);
                }
                peers.insert(id, t);
            }
            for group in store.groups().await? {
                let (g, data) = group?;
                let t = Thread::Group(g);
                let id = key(&t);
                names.insert(id.clone(), data.title);
                peers.insert(id, t);
            }
            self.last_directory_sync = Some(tokio::time::Instant::now());
        }
        let mut unread = HashMap::new();
        let mut latest_ts: HashMap<String, i64> = HashMap::new();
        // Include conversations from senders outside the phone's address book.
        let rows: Vec<(Option<uuid::Uuid>, Option<Vec<u8>>, i64, i64)> = sqlx::query_as(
            "SELECT t.recipient_id,t.group_master_key,
             (SELECT count(*) FROM thread_messages m WHERE m.thread_id=t.id AND m.ts>coalesce(r.ts,0) AND m.sender_service_id<>? AND NOT EXISTS (SELECT 1 FROM sam_edits e WHERE e.thread_id=m.thread_id AND e.ts=m.ts)),
             coalesce((SELECT max(m.ts) FROM thread_messages m WHERE m.thread_id=t.id), 0)
             FROM threads t LEFT JOIN sam_read r ON t.id=r.thread_id",
        )
        .bind(self.me.service_id_string())
        .fetch_all(&self.db)
        .await?;
        for (contact, group, n, max_ts) in rows {
            let t = match (contact, group) {
                (Some(id), _) => Thread::Contact(ServiceId::Aci(id.into())),
                (_, Some(g)) => {
                    Thread::Group(g.try_into().map_err(|_| anyhow::anyhow!("Invalid group"))?)
                }
                _ => continue,
            };
            let k = key(&t);
            unread.insert(k.clone(), n);
            if max_ts > 0 {
                latest_ts.insert(k.clone(), max_ts);
            }
            peers.insert(k, t);
        }
        self.names = names;
        self.peers = peers;
        let mut state: HashMap<String, (bool, bool, bool, i64)> = HashMap::new();
        let state_rows: Vec<(String, i64, i64, i64, i64)> =
            sqlx::query_as("SELECT id,pinned,archived,muted,unread_override FROM sam_thread_state")
                .fetch_all(&self.db)
                .await
                .unwrap_or_default();
        for (id, p, a, mu, o) in state_rows {
            state.insert(id, (p != 0, a != 0, mu != 0, o));
        }
        let mut list = vec![];
        for (id, t) in &self.peers {
            let group = matches!(t, Thread::Group(_));
            let max_ts = latest_ts.get(id).copied().unwrap_or(0);
            let (last, ts) = if max_ts == 0 {
                self.summaries.remove(id);
                (String::new(), 0)
            } else if let Some((cached_max, cached_last, cached_ts)) = self.summaries.get(id)
                && *cached_max == max_ts
            {
                (cached_last.clone(), *cached_ts)
            } else {
                let mut last = String::new();
                let mut ts = 0;
                for (c, _) in self.page(store, t, i64::MAX as u64, 10).await? {
                    if let Some(s) = text(&c) {
                        last = s.chars().take(140).collect();
                        ts = c.timestamp();
                        break;
                    }
                }
                self.summaries.insert(id.clone(), (max_ts, last.clone(), ts));
                (last, ts)
            };
            let (pinned, archived, muted, over) =
                state.get(id).copied().unwrap_or((false, false, false, 0));
            let count = unread.get(id).copied().unwrap_or(0).max(over);
            list.push(json!({"id":id,"name":self.names.get(id).map(String::as_str).unwrap_or(if group{"Nhóm Signal"}else{id}),"group":group,"last":last,"lastTs":ts,"unread":count,"pinned":pinned,"archived":archived,"muted":muted}));
        }
        Ok(Value::Array(list))
    }
    async fn history(&self, store: &SqliteStore, t: &Thread, before: u64) -> Result<Value> {
        let mut rows = vec![];
        let mut deletes: HashSet<u64> = HashSet::new();
        let mut pins: HashSet<u64> = HashSet::new();
        let mut unpins: HashSet<u64> = HashSet::new();
        let mut reactions: HashMap<u64, Vec<(String, String, bool)>> = HashMap::new();
        let mut poll_votes: HashMap<u64, HashMap<String, (u32, Vec<u32>)>> = HashMap::new();
        let mut poll_closed: HashSet<u64> = HashSet::new();
        let mut poll_meta: HashMap<u64, (String, bool, Vec<String>)> = HashMap::new();
        let receipts: HashMap<u64, i32> = sqlx::query_as::<_, (i64, i32)>(
            "SELECT ts,status FROM sam_receipts WHERE thread_id=?",
        )
        .bind(key(t))
        .fetch_all(&self.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(ts, st)| (ts as u64, st))
        .collect();
        let mut cursor = before;
        while rows.len() < 60 {
            let mut scanned = 0;
            let previous = cursor;
            for (c, edited) in self.page(store, t, cursor, 60).await? {
                scanned += 1;
                cursor = cursor.min(row_time(&c));
                if let Some(d) = data(&c) {
                    if let Some(ts) = d.delete.and_then(|x| x.target_sent_timestamp) {
                        deletes.insert(ts);
                    }
                    if let Some(ts) = d.pin_message.as_ref().and_then(|x| x.target_sent_timestamp) {
                        pins.insert(ts);
                    }
                    if let Some(ts) = d
                        .unpin_message
                        .as_ref()
                        .and_then(|x| x.target_sent_timestamp)
                    {
                        unpins.insert(ts);
                    }
                    if let Some(r) = d.reaction.as_ref() {
                        if let (Some(ts), Some(emoji)) = (r.target_sent_timestamp, r.emoji.clone())
                        {
                            reactions.entry(ts).or_default().push((
                                emoji,
                                c.metadata.sender.service_id_string(),
                                r.remove.unwrap_or(false),
                            ));
                        }
                    }
                    if let Some(v) = d.poll_vote.as_ref()
                        && let Some(target) = v.target_sent_timestamp
                    {
                        let voter = if matches!(c.body, ContentBody::SynchronizeMessage(_)) {
                            self.me.service_id_string()
                        } else {
                            c.metadata.sender.service_id_string()
                        };
                        let count = v.vote_count.unwrap_or(0);
                        let entry = poll_votes.entry(target).or_default();
                        let replace = entry.get(&voter).is_none_or(|(prev, _)| count >= *prev);
                        if replace {
                            entry.insert(voter, (count, v.option_indexes.clone()));
                        }
                    }
                    if let Some(term) = d.poll_terminate.as_ref()
                        && let Some(target) = term.target_sent_timestamp
                    {
                        poll_closed.insert(target);
                    }
                    if let Some(pc) = d.poll_create.as_ref() {
                        poll_meta.insert(
                            c.timestamp(),
                            (
                                pc.question().to_owned(),
                                pc.allow_multiple.unwrap_or(false),
                                pc.options.clone(),
                            ),
                        );
                    }
                }
                let Some(body) = text(&c) else { continue };
                let id = c.metadata.sender.service_id_string();
                let mine = c.metadata.sender == self.me
                    || matches!(c.body, ContentBody::SynchronizeMessage(_));
                let signal = media::fields(&c);
                let reply = data(&c)
                    .and_then(|d| d.quote.clone())
                    .map(|qq| json!({"text":qq.text,"author":qq.author_aci,"ts":qq.id}));
                let body = if signal["items"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v["preview"].is_null()))
                {
                    data(&c).and_then(|d| d.body.clone()).unwrap_or_default()
                } else {
                    body
                };
                let editable = mine
                    && data(&c).is_some_and(|d| {
                        d.body.is_some()
                            && !d.is_view_once()
                            && d.sticker.is_none()
                            && d.poll_create.is_none()
                    });
                let st = if mine {
                    receipts.get(&c.timestamp()).copied().unwrap_or(0)
                } else {
                    0
                };
                rows.push(json!({"editable":editable,"edited":edited,"signal":signal,"reply":reply,"pinned":false,"reactions":Value::Null,"from":if mine{"me"}else{&id},"sender":self.names.get(&id).unwrap_or(&id),"ts":c.timestamp(),"text":body,"msg_type":"text","delivered":st>=1,"seen":st>=2}));
                if rows.len() == 60 {
                    break;
                }
            }
            if scanned < 60 || cursor >= previous {
                break;
            }
        }
        rows.retain(|r| !deletes.contains(&r["ts"].as_u64().unwrap_or(0)));
        let my_id = self.me.service_id_string();
        for r in rows.iter_mut() {
            let ts = r["ts"].as_u64().unwrap_or(0);
            if let Some((question, allow_multiple, opts)) = poll_meta.get(&ts) {
                let votes_map = poll_votes.get(&ts);
                let my_sel = votes_map.and_then(|m| m.get(&my_id)).map(|(_, idx)| idx.as_slice()).unwrap_or(&[]);
                let mut total_voters = 0usize;
                let mut counts = vec![0usize; opts.len()];
                if let Some(m) = votes_map {
                    for (_, idxs) in m.values() {
                        if !idxs.is_empty() {
                            total_voters += 1;
                        }
                        for &ix in idxs {
                            if let Some(slot) = counts.get_mut(ix as usize) {
                                *slot += 1;
                            }
                        }
                    }
                }
                let options: Vec<Value> = opts
                    .iter()
                    .enumerate()
                    .map(|(i, label)| {
                        json!({
                            "index": i,
                            "text": label,
                            "votes": counts[i],
                            "mine": my_sel.contains(&(i as u32)),
                        })
                    })
                    .collect();
                r["poll"] = json!({
                    "question": question,
                    "allowMultiple": allow_multiple,
                    "closed": poll_closed.contains(&ts),
                    "totalVotes": total_voters,
                    "options": options,
                });
            }
            if pins.contains(&ts) && !unpins.contains(&ts) {
                r["pinned"] = json!(true);
            }
            if let Some(events) = reactions.get(&ts) {
                let mut per: HashMap<String, (String, bool)> = HashMap::new();
                for (emoji, from, remove) in events {
                    per.insert(from.clone(), (emoji.clone(), *remove));
                }
                let mut list: Vec<String> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                for (emoji, remove) in per.values() {
                    if !*remove && seen.insert(emoji.clone()) {
                        list.push(emoji.clone());
                    }
                }
                if !list.is_empty() {
                    r["reactions"] = json!(list);
                }
            }
        }
        rows.sort_by_key(|v| v["ts"].as_u64());
        Ok(Value::Array(rows))
    }
    async fn read(&self, t: &Thread) -> Result<()> {
        let (uuid, g) = match t {
            Thread::Contact(s) => (Some(s.raw_uuid()), None),
            Thread::Group(g) => (None, Some(g.as_slice())),
        };
        sqlx::query("INSERT OR REPLACE INTO sam_read(thread_id,ts) SELECT t.id,MAX(m.ts) FROM threads t JOIN thread_messages m ON m.thread_id=t.id WHERE t.recipient_id=? OR t.group_master_key=? GROUP BY t.id").bind(uuid).bind(g).execute(&self.db).await?;
        let _ = sqlx::query("UPDATE sam_thread_state SET unread_override=0 WHERE id=?")
            .bind(key(t))
            .execute(&self.db)
            .await;
        Ok(())
    }
    async fn search(&self, store: &SqliteStore, t: &Thread, query: &str) -> Result<Value> {
        let needle = query.to_lowercase();
        let mut out = vec![];
        let mut cursor = i64::MAX as u64;
        let mut scanned = 0;
        while out.len() < 100 && scanned < 3000 {
            let mut progress = false;
            for (c, _) in self.page(store, t, cursor, 120).await? {
                scanned += 1;
                progress = true;
                cursor = cursor.min(row_time(&c));
                if let Some(body) = text(&c) {
                    if body.to_lowercase().contains(&needle) {
                        out.push(json!({"ts": c.timestamp(), "text": body}));
                        if out.len() >= 100 {
                            break;
                        }
                    }
                }
            }
            if !progress {
                break;
            }
        }
        out.sort_by_key(|v| v["ts"].as_u64());
        Ok(Value::Array(out))
    }
    async fn request(&mut self, m: &mut Client, q: &Value) -> Result<Value> {
        let op = q["op"].as_str().unwrap_or("");
        if matches!(op, "list" | "open" | "history" | "search") {
            index_pending(&self.db).await?;
        }
        if op == "list" {
            return self.list(m.store()).await;
        }
        if op == "signalStickerPacks" {
            let mut packs = Vec::new();
            for pack in m.store().sticker_packs().await? {
                let Ok(p) = pack else { continue };
                let stickers: Vec<Value> = p
                    .manifest
                    .stickers
                    .iter()
                    .take(60)
                    .map(|s| json!({"id": s.id, "emoji": s.emoji}))
                    .collect();
                packs.push(json!({
                    "id": hex::encode(&p.id),
                    "key": hex::encode(&p.key),
                    "title": p.manifest.title,
                    "author": p.manifest.author,
                    "cover": p.manifest.cover.as_ref().map(|c| c.id),
                    "stickers": stickers,
                }));
            }
            return Ok(Value::Array(packs));
        }
        if op == "signalStories" {
            let list = m.stories().await?;
            let mut out = Vec::new();
            for st in list {
                let sender = ServiceId::Aci(st.sender).service_id_string();
                let name = self
                    .names
                    .get(&sender)
                    .cloned()
                    .unwrap_or_else(|| sender.clone());
                let (kind, text_body, bg) = match &st.message.attachment {
                    Some(presage::proto::story_message::Attachment::TextAttachment(ta)) => {
                        let color = ta
                            .background
                            .as_ref()
                            .and_then(|b| match b {
                                presage::proto::text_attachment::Background::Color(c) => {
                                    Some(format!("#{:06x}", c & 0xffffff))
                                }
                                presage::proto::text_attachment::Background::Gradient(g) => {
                                    g.colors.first().map(|c| format!("#{:06x}", c & 0xffffff))
                                }
                            });
                        ("text", ta.text.clone().unwrap_or_default(), color)
                    }
                    Some(presage::proto::story_message::Attachment::FileAttachment(fa)) => (
                        "media",
                        fa.caption.clone().unwrap_or_else(|| "[Ảnh/Video Story]".into()),
                        None,
                    ),
                    None => ("empty", String::new(), None),
                };
                out.push(json!({
                    "sender": sender,
                    "name": name,
                    "ts": st.timestamp,
                    "viewed": st.viewed,
                    "kind": kind,
                    "text": text_body,
                    "bg": bg,
                }));
            }
            return Ok(Value::Array(out));
        }
        if op == "signalStoryView" {
            let sender_str = q["detail"]["sender"].as_str().unwrap_or("");
            let ts = q["detail"]["ts"].as_u64().context("Thiếu timestamp")?;
            if let Some(ServiceId::Aci(aci)) = ServiceId::parse_from_service_id_string(sender_str) {
                let _ = m.mark_story_viewed(aci, ts).await;
            }
            return Ok(json!(true));
        }
        if op == "signalGroupCreate" {
            let title = q["detail"]["title"]
                .as_str()
                .or_else(|| q["text"].as_str())
                .unwrap_or("");
            let member_ids: Vec<String> = q["detail"]["members"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let (mk, name) = groups::create(m, title, &member_ids).await?;
            let t = Thread::Group(mk);
            let gid = key(&t);
            self.peers.insert(gid.clone(), t);
            self.names.insert(gid.clone(), name.clone());
            self.last_directory_sync = None;
            return Ok(json!({"id": gid, "name": name}));
        }
        if op == "signalGroupJoin" {
            let url = q["text"]
                .as_str()
                .or_else(|| q["detail"]["url"].as_str())
                .unwrap_or("");
            let (mk, name) = groups::join_link(m, url).await?;
            let t = Thread::Group(mk);
            let gid = key(&t);
            self.peers.insert(gid.clone(), t);
            self.names.insert(gid.clone(), name.clone());
            self.last_directory_sync = None;
            return Ok(json!({"id": gid, "name": name}));
        }
        if op == "newPeer" {
            let input = q["text"]
                .as_str()
                .unwrap_or("")
                .trim()
                .trim_start_matches('@');
            ensure!(!input.is_empty() && input.len() <= 80);
            let who = if input.starts_with('+') {
                m.discover_contacts_by_phone_number([input])
                    .await?
                    .into_iter()
                    .find_map(|(_, id)| id)
            } else {
                m.lookup_username(input).await?.map(ServiceId::Aci)
            };
            let Some(who) = who else {
                return Ok(Value::Null);
            };
            let id = who.service_id_string();
            sqlx::query("INSERT OR REPLACE INTO sam_contacts(id,name) VALUES(?,?)")
                .bind(&id)
                .bind(input)
                .execute(&self.db)
                .await?;
            self.peers.insert(id.clone(), Thread::Contact(who));
            self.names
                .entry(id.clone())
                .or_insert_with(|| input.to_owned());
            return Ok(json!({"id":id,"name":self.names.get(&id)}));
        }
        let id = q["id"].as_str().unwrap_or("");
        let t = self.peers.get(id).context("Hội thoại không khả dụng")?;
        let detail = &q["detail"];
        match op {
            "open" | "history" | "read" => {
                if op != "history" {
                    self.read(t).await?
                }
                if op != "read" {
                    return self
                        .history(
                            m.store(),
                            t,
                            q["before"].as_u64().unwrap_or(i64::MAX as u64),
                        )
                        .await;
                }
                // An empty receipt tells the sender nothing; skip the network round trip.
                if let (Thread::Contact(s), Some(target)) = (t, detail["ts"].as_u64()) {
                    let receipt = ContentBody::ReceiptMessage(presage::proto::ReceiptMessage {
                        r#type: Some(presage::proto::receipt_message::Type::Read as i32),
                        timestamp: vec![target],
                    });
                    let (mut m, s) = (m.clone(), *s);
                    tokio::task::spawn_local(async move {
                        let _ = tokio::time::timeout(
                            Duration::from_secs(10),
                            m.send_message(s, receipt, now()),
                        )
                        .await;
                    });
                }
            }
            "search" => {
                let query = q["text"].as_str().unwrap_or("").trim().to_string();
                ensure!(!query.is_empty(), "Thiếu từ khoá");
                return self.search(m.store(), t, &query).await;
            }
            "signalInviteLink" => {
                use presage::libsignal_service::groups_v2::{AccessRequired, GroupInviteLink};
                let Thread::Group(master_key) = t else {
                    return Ok(Value::Null);
                };
                let Some(group) = m.store().group(*master_key).await? else {
                    return Ok(Value::Null);
                };
                let ServiceId::Aci(me) = self.me else {
                    return Ok(Value::Null);
                };
                if !group.is_member(&me)
                    || m.store().is_group_left(*master_key).await?
                    || group.invite_link_password.is_empty()
                    || !matches!(
                        group.access_control.map(|a| a.add_from_invite_link),
                        Some(AccessRequired::Any | AccessRequired::Administrator)
                    )
                {
                    return Ok(Value::Null);
                }
                let link = GroupInviteLink {
                    master_key: *master_key,
                    password: group.invite_link_password,
                };
                return Ok(json!(link.to_url()));
            }
            "clearHistory" => {
                let mut store = m.store().clone();
                store.clear_thread(t).await?;
                sqlx::query("UPDATE sam_thread_state SET unread_override=0 WHERE id=?")
                    .bind(id).execute(&self.db).await?;
                self.summaries.remove(id);
                return Ok(json!(true));
            }
            "threadPin" | "threadArchive" | "threadMute" => {
                let col = match op {
                    "threadPin" => "pinned",
                    "threadArchive" => "archived",
                    _ => "muted",
                };
                let val = detail.as_bool().unwrap_or(true) as i32;
                let sql = match col {
                    "pinned" => {
                        "INSERT INTO sam_thread_state(id,pinned) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET pinned=excluded.pinned"
                    }
                    "archived" => {
                        "INSERT INTO sam_thread_state(id,archived) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET archived=excluded.archived"
                    }
                    _ => {
                        "INSERT INTO sam_thread_state(id,muted) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET muted=excluded.muted"
                    }
                };
                sqlx::query(sql)
                    .bind(id)
                    .bind(val)
                    .execute(&self.db)
                    .await?;
            }
            "unread" => {
                sqlx::query(
                    "INSERT INTO sam_thread_state(id,unread_override) VALUES(?,1) ON CONFLICT(id) DO UPDATE SET unread_override=1",
                )
                .bind(id)
                .execute(&self.db)
                .await?;
            }
            "signalGroupMembers" => {
                let Thread::Group(mk) = t else {
                    return Ok(Value::Null);
                };
                return groups::members(m, &self.names, self.me, *mk).await;
            }
            "signalGroupRename" => {
                let Thread::Group(mk) = t else {
                    bail!("Chỉ áp dụng cho nhóm");
                };
                let title = detail["title"]
                    .as_str()
                    .or_else(|| q["text"].as_str())
                    .unwrap_or("");
                let new_title = groups::rename(m, *mk, title).await?;
                self.names.insert(id.to_owned(), new_title.clone());
                self.last_directory_sync = None;
                return Ok(json!(new_title));
            }
            "signalGroupAdd" => {
                let Thread::Group(mk) = t else {
                    bail!("Chỉ áp dụng cho nhóm");
                };
                let member_ids: Vec<String> = detail["members"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                let count = groups::add_members(m, *mk, &member_ids).await?;
                self.last_directory_sync = None;
                return Ok(json!(count));
            }
            "signalGroupRemove" => {
                let Thread::Group(mk) = t else {
                    bail!("Chỉ áp dụng cho nhóm");
                };
                let target = detail["member"].as_str().unwrap_or("");
                groups::remove_member(m, *mk, target).await?;
                self.last_directory_sync = None;
                return Ok(json!(true));
            }
            "signalGroupLeave" => {
                let Thread::Group(mk) = t else {
                    bail!("Chỉ áp dụng cho nhóm");
                };
                groups::leave(m, *mk).await?;
                self.last_directory_sync = None;
                return Ok(json!(true));
            }
            _ => bail!("Lệnh Signal không hợp lệ"),
        }
        Ok(Value::Null)
    }
}

/// Reactions, deletes, pins, edits, polls and stickers. Runs on its own queue
/// so a slow network never stalls message reception.
async fn action(m: &mut Client, me: ServiceId, t: &Thread, q: &Value) -> Result<()> {
    let op = q["op"].as_str().unwrap_or("");
    let detail = &q["detail"];
    let d_ts = detail["ts"].as_u64();
    let my_id = me.service_id_string();
    let d_author = detail["author"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&my_id)
        .to_string();
    match op {
        "react" => {
            let ts = now();
            let target = d_ts.context("Thiếu tin đích")?;
            let emoji = detail["emoji"]
                .as_str()
                .filter(|s| !s.is_empty())
                .context("Thiếu emoji")?
                .to_string();
            let d = DataMessage {
                timestamp: Some(ts),
                reaction: Some(Reaction {
                    emoji: Some(emoji),
                    remove: Some(detail["remove"].as_bool().unwrap_or(false)),
                    target_author_aci: Some(d_author),
                    target_sent_timestamp: Some(target),
                    ..Default::default()
                }),
                ..Default::default()
            };
            deliver(m, t, d, ts).await?;
        }
        "delete" => {
            let ts = now();
            let target = d_ts.context("Thiếu tin đích")?;
            let d = DataMessage {
                timestamp: Some(ts),
                delete: Some(Delete {
                    target_sent_timestamp: Some(target),
                }),
                ..Default::default()
            };
            deliver(m, t, d, ts).await?;
        }
        "forward" => {
            let ts = now();
            let body = q["text"].as_str().unwrap_or("");
            ensure!(!body.trim().is_empty(), "Tin chuyển tiếp trống");
            let d = DataMessage {
                timestamp: Some(ts),
                body: Some(body.into()),
                flags: Some(8),
                ..Default::default()
            };
            deliver(m, t, d, ts).await?;
        }
        "pin" | "unpin" => {
            let ts = now();
            let target = d_ts.context("Thiếu tin đích")?;
            let mut d = DataMessage {
                timestamp: Some(ts),
                ..Default::default()
            };
            if op == "pin" {
                d.pin_message = Some(PinMessage {
                    target_sent_timestamp: Some(target),
                    pin_duration: Some(pin_message::PinDuration::PinDurationForever(true)),
                    ..Default::default()
                });
            } else {
                d.unpin_message = Some(UnpinMessage {
                    target_sent_timestamp: Some(target),
                    ..Default::default()
                });
            }
            deliver(m, t, d, ts).await?;
        }
        "edit" => {
            let target = d_ts.context("Thiếu tin đích")?;
            let ts = now().max(target.saturating_add(1));
            let body = q["text"].as_str().unwrap_or("");
            ensure!(!body.trim().is_empty(), "Nội dung trống");
            let original = m
                .store()
                .message(t, target)
                .await?
                .context("Thiếu tin gốc")?;
            ensure!(
                original.metadata.sender == me,
                "Không phải tin của bạn"
            );
            let source = data(&original).context("Tin không thể sửa")?;
            ensure!(
                source.body.is_some() && !source.is_view_once() && text(&original).is_some(),
                "Tin không thể sửa"
            );
            let mut inner = DataMessage {
                timestamp: Some(ts),
                quote: source.quote.clone(),
                expire_timer: source.expire_timer,
                expire_timer_version: source.expire_timer_version,
                body: Some(body.into()),
                ..Default::default()
            };
            if let Thread::Group(g) = t {
                let group = m.store().group(*g).await?.context("Thiếu thông tin nhóm")?;
                inner.group_v2 = Some(GroupContextV2 {
                    master_key: Some(g.to_vec()),
                    revision: Some(group.revision),
                    ..Default::default()
                });
            }
            let edit = EditMessage {
                target_sent_timestamp: Some(target),
                data_message: Some(inner),
            };
            match t {
                Thread::Contact(s) => {
                    m.send_message(*s, ContentBody::EditMessage(edit), ts)
                        .await?;
                }
                Thread::Group(g) => {
                    m.send_message_to_group(g, ContentBody::EditMessage(edit), ts)
                        .await?;
                }
            }
        }
        "signalPollCreate" => {
            let question = detail["question"].as_str().unwrap_or("").trim();
            let options: Vec<String> = detail["options"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .take(10)
                        .collect()
                })
                .unwrap_or_default();
            ensure!(!question.is_empty() && options.len() >= 2, "Cần câu hỏi và ít nhất 2 lựa chọn");
            let ts = now();
            let mut d = DataMessage {
                timestamp: Some(ts),
                poll_create: Some(PollCreate {
                    question: Some(question.to_owned()),
                    allow_multiple: Some(detail["allowMultiple"].as_bool().unwrap_or(false)),
                    options,
                }),
                ..Default::default()
            };
            apply_options(&mut d, detail);
            deliver_with_retry(m, t, d, ts).await?;
        }
        "signalPollVote" => {
            let target_ts = d_ts.context("Thiếu bình chọn")?;
            let author = ServiceId::parse_from_service_id_string(&d_author)
                .unwrap_or(me);
            let indexes: Vec<u32> = detail["indexes"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
                .unwrap_or_default();
            let ts = now();
            let d = DataMessage {
                timestamp: Some(ts),
                poll_vote: Some(PollVote {
                    target_author_aci_binary: Some(author.service_id_binary()),
                    target_sent_timestamp: Some(target_ts),
                    option_indexes: indexes,
                    vote_count: Some((ts / 1000) as u32),
                }),
                ..Default::default()
            };
            deliver_with_retry(m, t, d, ts).await?;
        }
        "signalPollEnd" => {
            let target_ts = d_ts.context("Thiếu bình chọn")?;
            let ts = now();
            let d = DataMessage {
                timestamp: Some(ts),
                poll_terminate: Some(PollTerminate {
                    target_sent_timestamp: Some(target_ts),
                }),
                ..Default::default()
            };
            deliver_with_retry(m, t, d, ts).await?;
        }
        "signalSendSticker" => {
            let pack_id = hex::decode(detail["packId"].as_str().unwrap_or(""))
                .context("packId không hợp lệ")?;
            let pack_key = hex::decode(detail["packKey"].as_str().unwrap_or(""))
                .context("packKey không hợp lệ")?;
            let sticker_id = detail["stickerId"].as_u64().context("Thiếu stickerId")? as u32;
            let emoji = detail["emoji"].as_str().map(str::to_string);
            let bytes = m.download_sticker(&pack_id, &pack_key, sticker_id).await?;
            let spec = AttachmentSpec {
                content_type: "image/webp".into(),
                length: bytes.len(),
                file_name: None,
                preview: None,
                voice_note: None,
                borderless: Some(true),
                width: Some(512),
                height: Some(512),
                caption: None,
                blur_hash: None,
            };
            let pointer = m.upload_attachment(spec, bytes).await??;
            let ts = now();
            let mut d = DataMessage {
                timestamp: Some(ts),
                sticker: Some(Sticker {
                    pack_id: Some(pack_id),
                    pack_key: Some(pack_key),
                    sticker_id: Some(sticker_id),
                    data: Some(pointer),
                    emoji,
                }),
                ..Default::default()
            };
            apply_options(&mut d, detail);
            deliver_with_retry(m, t, d, ts).await?;
        }
        _ => bail!("Lệnh Signal không hợp lệ"),
    }
    Ok(())
}

const ACTIONS: [&str; 10] = [
    "react",
    "delete",
    "forward",
    "pin",
    "unpin",
    "edit",
    "signalPollCreate",
    "signalPollVote",
    "signalPollEnd",
    "signalSendSticker",
];

/// One sender task: jobs run one at a time, in order, beside the receive loop.
fn queue(client: &Client, me: ServiceId) -> tokio::sync::mpsc::UnboundedSender<(Thread, Value)> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Thread, Value)>();
    let mut m = client.clone();
    tokio::task::spawn_local(async move {
        while let Some((t, q)) = rx.recv().await {
            let op = q["op"].as_str().unwrap_or("");
            let limit = Duration::from_secs(if op == "file" { 900 } else { 60 });
            let job = async {
                if matches!(op, "send" | "file") {
                    outbound(&mut m, &t, &q).await
                } else {
                    action(&mut m, me, &t, &q).await
                }
            };
            match tokio::time::timeout(limit, job).await {
                Ok(Ok(())) => {
                    reply(&q, Value::Null);
                    emit("changed", Value::Null);
                }
                Ok(Err(e)) => {
                    let fallback = if op == "edit" {
                        "Signal chưa lưu được bản sửa. Kiểm tra kết nối và xem tin gốc còn có thể sửa không."
                    } else {
                        "Không gửi được Signal. Kiểm tra kết nối rồi thử lại."
                    };
                    emit("reply", json!({"seq":q["seq"],"error":user_text(&e, fallback)}));
                }
                Err(_) => emit(
                    "reply",
                    json!({"seq":q["seq"],"error":"Gửi Signal quá lâu. Kiểm tra mạng rồi thử lại."}),
                ),
            }
        }
    });
    tx
}

async fn avatar(mut m: Client, t: Thread) -> Result<Value> {
    let bytes = match t {
        Thread::Group(g) => {
            m.retrieve_group_avatar(GroupContextV2 {
                master_key: Some(g.to_vec()),
                ..Default::default()
            })
            .await?
        }
        Thread::Contact(s) => {
            let Some(k) = m.store().profile_key(&s).await? else {
                return Ok(Value::Null);
            };
            m.retrieve_profile_avatar_by_uuid(s.raw_uuid(), k).await?
        }
    };
    let Some(b) = bytes else {
        return Ok(Value::Null);
    };
    ensure!(b.len() <= 2 * 1024 * 1024);
    let mime = if b.starts_with(b"\x89PNG") {
        "png"
    } else if b.starts_with(b"RIFF") {
        "webp"
    } else {
        "jpeg"
    };
    Ok(json!(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(b)
    )))
}
async fn link(store: SqliteStore) -> Result<Client> {
    let (tx, rx) = oneshot::channel();
    let provision =
        Manager::link_secondary_device(store, SignalServers::Production, "Sam-AIO".into(), tx);
    let (result, _) = tokio::join!(provision, async {
        if let Ok(mut url) = rx.await {
            url.query_pairs_mut().append_pair("capabilities", "backup5");
            emit("qr", json!({"state":"waiting","uri":url.as_str()}));
        }
    });
    Ok(result?)
}
fn reply(q: &Value, data: Value) {
    emit("reply", json!({"seq":q["seq"],"data":data}));
}
async fn database(path: &Path, password: &str) -> Result<(SqliteStore, SqlitePool)> {
    use sqlx::sqlite::{SqliteJournalMode, SqliteSynchronous};
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(30))
        .pragma("key", format!("'{password}'"));
    // Match Signal Desktop: trust identity changes instead of silently failing sends/receives.
    let store = SqliteStore::open_with_options(options.clone(), OnNewIdentity::Trust).await?;
    let db = SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await?;
    let cipher: String = sqlx::query_scalar("PRAGMA cipher_version")
        .fetch_one(&db)
        .await?;
    ensure!(!cipher.is_empty());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS sam_read(thread_id INTEGER PRIMARY KEY, ts INTEGER NOT NULL)",
    )
    .execute(&db)
    .await?;
    // Presage saves incoming and sent messages before returning them. Index both
    // atomically so a restart cannot lose pending expiration work.
    sqlx::raw_sql(
        "
        CREATE TABLE IF NOT EXISTS sam_contacts(id TEXT PRIMARY KEY,name TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS sam_names(id TEXT PRIMARY KEY,name TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS sam_thread_state(id TEXT PRIMARY KEY,pinned INTEGER NOT NULL DEFAULT 0,archived INTEGER NOT NULL DEFAULT 0,muted INTEGER NOT NULL DEFAULT 0,unread_override INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS sam_receipts(thread_id TEXT NOT NULL,ts INTEGER NOT NULL,status INTEGER NOT NULL,PRIMARY KEY(thread_id,ts));
        CREATE TABLE IF NOT EXISTS sam_transfer_hash(
            id BLOB, hash BLOB NOT NULL, thread_id INTEGER, ts INTEGER,
            PRIMARY KEY(id,thread_id,ts),
            FOREIGN KEY(thread_id,ts) REFERENCES thread_messages(thread_id,ts) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS sam_expiry(
            thread_id INTEGER, ts INTEGER, deadline INTEGER,
            PRIMARY KEY(thread_id, ts),
            FOREIGN KEY(thread_id, ts) REFERENCES thread_messages(thread_id, ts) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS sam_deadline ON sam_expiry(deadline);
        CREATE TRIGGER IF NOT EXISTS sam_schedule AFTER INSERT ON thread_messages
        BEGIN INSERT OR REPLACE INTO sam_expiry VALUES(NEW.thread_id,NEW.ts,NULL); END;
    ",
    )
    .execute(&db)
    .await?;
    // Backfill only protobuf SyncMessage (field 2) and EditMessage (field 11)
    // candidates once. Use the same bounded work queue as future inserts.
    if sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='sam_edits'",
    )
    .fetch_one(&db)
    .await?
        == 0
    {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::raw_sql("
            CREATE TABLE sam_edits(thread_id INTEGER,ts INTEGER,target INTEGER NOT NULL,
              PRIMARY KEY(thread_id,ts),
              FOREIGN KEY(thread_id,ts) REFERENCES thread_messages(thread_id,ts) ON DELETE CASCADE);
            CREATE INDEX sam_edit_target ON sam_edits(thread_id,target,ts);
            INSERT OR IGNORE INTO sam_expiry(thread_id,ts)
              SELECT thread_id,ts FROM thread_messages WHERE substr(content_body,1,1) IN (x'12',x'5A');
        ").execute(&mut *tx).await?;
        tx.commit().await?;
    }
    purge(&db).await?;
    Ok((store, db))
}

async fn index_pending(db: &SqlitePool) -> Result<()> {
    loop {
        use presage::proto::{Content, content::Content as Body};
        use prost::Message;
        let pending: Vec<(i64, i64, Vec<u8>)> = sqlx::query_as(
            "SELECT thread_id,ts,content_body FROM sam_expiry
             JOIN thread_messages USING(thread_id,ts) WHERE deadline IS NULL LIMIT 64",
        )
        .fetch_all(db)
        .await?;
        if pending.is_empty() {
            return Ok(());
        }
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        for (thread, ts, bytes) in pending {
            let (data, edit) = match Content::decode(bytes.as_slice())?.content {
                Some(Body::DataMessage(d)) => (Some(d), None),
                Some(Body::EditMessage(e)) => (None, Some(e)),
                Some(Body::SyncMessage(s)) => match s.content {
                    Some(SyncContent::Sent(sent)) => (sent.message, sent.edit_message),
                    _ => (None, None),
                },
                _ => (None, None),
            };
            let mut start = ts;
            let mut timer = data.and_then(|d| d.expire_timer).unwrap_or_default();
            if let Some(EditMessage {
                target_sent_timestamp: Some(target),
                data_message: Some(d),
            }) = edit
                && target < ts as u64
                && d.body.as_ref().is_some_and(|s| !s.trim().is_empty())
            {
                start = target as i64;
                timer = d.expire_timer.unwrap_or_default();
                sqlx::query("INSERT OR REPLACE INTO sam_edits(thread_id,ts,target) VALUES(?,?,?)")
                    .bind(thread)
                    .bind(ts)
                    .bind(start)
                    .execute(&mut *tx)
                    .await?;
            }
            if timer > 0 {
                let deadline = start.saturating_add(i64::from(timer) * 1000);
                sqlx::query(
                    "UPDATE sam_expiry SET deadline=? WHERE thread_id=? AND ts=? AND deadline IS NULL",
                )
                .bind(deadline)
                .bind(thread)
                .bind(ts)
                .execute(&mut *tx)
                .await?;
            } else {
                sqlx::query(
                    "DELETE FROM sam_expiry WHERE thread_id=? AND ts=? AND deadline IS NULL",
                )
                .bind(thread)
                .bind(ts)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
    }
}

async fn purge(db: &SqlitePool) -> Result<bool> {
    index_pending(db).await?;
    // A linked device may omit the timer on the revision. Expire it with its original.
    Ok(sqlx::query(
        "WITH expired AS (SELECT thread_id,ts FROM sam_expiry WHERE deadline<=?)
         DELETE FROM thread_messages WHERE (thread_id,ts) IN (
            SELECT thread_id,ts FROM expired
            UNION ALL SELECT e.thread_id,e.ts FROM sam_edits e JOIN expired x
              ON e.thread_id=x.thread_id AND e.target=x.ts
         )",
    )
    .bind(now() as i64)
    .execute(db)
    .await?
    .rows_affected()
        > 0)
}

async fn run() -> Result<()> {
    let dir = PathBuf::from(std::env::args_os().nth(1).context("Missing profile")?);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("signal.db");
    let mut stdin = BufReader::new(tokio::io::stdin());
    let mut secret = [0; 32];
    stdin.read_exact(&mut secret).await?;
    let password = std::str::from_utf8(&secret)?;
    ensure!(
        password
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    );
    let mut lines = stdin.lines();
    let (store, db) = database(&path, password).await?;
    let mut client = if store.is_registered().await {
        Manager::load_registered(store.clone()).await?
    } else {
        emit("signedOut", Value::Null);
        loop {
            let Some(line) = lines.next_line().await? else {
                return Ok(());
            };
            let q: Value = serde_json::from_str(&line)?;
            if q["op"] != "signin" {
                emit(
                    "reply",
                    json!({"seq":q["seq"],"error":"Cần liên kết Signal"}),
                );
                continue;
            }
            reply(&q, Value::Null);
            match tokio::time::timeout(Duration::from_secs(180), link(store.clone())).await {
                Ok(Ok(c)) => break c,
                _ if store.is_registered().await => {
                    break Manager::load_registered(store.clone()).await?;
                }
                Ok(Err(_)) => emit("qr", json!({"state":"error"})),
                Err(_) => emit("qr", json!({"state":"expired"})),
            }
        }
    };
    let mut status = None;
    if let Some(key) = client.registration_data().ephemeral_backup_key() {
        emit("qr", json!({"state":"transferring"}));
        status=Some(match tokio::time::timeout(Duration::from_secs(600),transfer::receive(&client,&db,key)).await {
            Ok(Ok(n))=>format!("Đã nhập {n} tin nhắn Signal."),
            _=>"Không nhận được lịch sử Signal. Hãy giữ điện thoại kết nối và chọn chuyển lịch sử khi liên kết profile mới.".into()
        });
    }
    let me = client.registration_data().service_ids.aci().into();
    let mut inbox = Inbox {
        db,
        peers: HashMap::new(),
        names: HashMap::new(),
        summaries: HashMap::new(),
        last_directory_sync: None,
        me,
    };
    // Preview downloads share a small pool; explicit saves bypass it.
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
    // Text and files keep their order on one queue; reactions and edits never wait behind an upload.
    let messages = queue(&client, me);
    let actions = queue(&client, me);
    let mut stream = Some(Box::pin(client.receive_messages().await?));
    let mut expiry = tokio::time::interval(Duration::from_secs(5));
    expiry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Coalesce bursts during initial backlog sync (75ms, matching Signal Desktop's MessageReceiver batcher).
    let mut flush = tokio::time::interval(Duration::from_millis(75));
    flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Detect macOS sleep/wake or silent half-open TCP drops every 15s (matching Signal Desktop's KeepAlive).
    let mut health = tokio::time::interval(Duration::from_secs(15));
    health.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Wall time keeps running while the Mac sleeps, the monotonic clock does not.
    let mut last_wall = SystemTime::now();
    let mut last_mono = tokio::time::Instant::now();
    let mut last_activity = tokio::time::Instant::now();
    let (probe_tx, mut probe_rx) = tokio::sync::mpsc::unbounded_channel::<bool>();
    let mut probing = false;
    let mut strikes = 0u8;
    let mut retry_at = tokio::time::Instant::now();
    let mut backoff = 1u64;
    let mut reset_cooldown: HashMap<ServiceId, tokio::time::Instant> = HashMap::new();
    let mut dirty = false;
    let mut synced = false;
    macro_rules! disconnect {
        () => {{
            stream = None;
            strikes = 0;
            backoff = 1;
            retry_at = tokio::time::Instant::now();
            emit("signalHistory", json!("Đang kết nối lại Signal…"));
        }};
    }
    emit("ready", Value::Null);
    if let Some(message) = status {
        emit("signalHistory", json!(message));
    }
    loop {
        tokio::select! {
        // One attempt at a time, so commands keep flowing between retries.
        _=tokio::time::sleep_until(retry_at), if stream.is_none() => {
            match tokio::time::timeout(Duration::from_secs(15), client.receive_messages()).await {
                Ok(Ok(s)) => {
                    stream = Some(Box::pin(s));
                    emit("signalHistory", json!(""));
                    last_activity = tokio::time::Instant::now();
                    backoff = 1;
                    synced = false;
                    dirty = true;
                }
                _ => {
                    retry_at = tokio::time::Instant::now() + Duration::from_secs(backoff);
                    backoff = (backoff * 2).min(15);
                }
            }
        },
        Some(ok)=probe_rx.recv()=>{
            probing = false;
            if ok {
                last_activity = tokio::time::Instant::now();
                strikes = 0;
            } else {
                // One slow answer on a weak network is not a dead socket.
                strikes += 1;
                if strikes >= 2 && stream.is_some() {
                    disconnect!();
                }
            }
        },
        _=expiry.tick()=>{
            if purge(&inbox.db).await? {
                inbox.summaries.clear();
                emit("expiredMessages",Value::Null);
            }
        },
        _=flush.tick()=>{if std::mem::take(&mut dirty) {emit("changed",Value::Null);}},
        _=health.tick()=>{
            let (wall, mono) = (SystemTime::now(), tokio::time::Instant::now());
            let asleep = slept(
                wall.duration_since(last_wall).unwrap_or_default(),
                mono.duration_since(last_mono),
            );
            (last_wall, last_mono) = (wall, mono);
            if stream.is_some() && asleep {
                disconnect!();
            } else if stream.is_some() && !probing && last_activity.elapsed() >= Duration::from_secs(15) {
                probing = true;
                let (m, tx) = (client.clone(), probe_tx.clone());
                tokio::task::spawn_local(async move {
                    let ok = tokio::time::timeout(Duration::from_secs(10), m.whoami())
                        .await
                        .is_ok_and(|r| r.is_ok());
                    let _ = tx.send(ok);
                });
            }
        },
        item=async { stream.as_mut().expect("guarded by precondition").next().await }, if stream.is_some() => match item{
        Some(Received::Content(c))=>{
            last_activity = tokio::time::Instant::now();
            strikes = 0;
            match &c.body {
                // Typing and delivery receipts change nothing in the list or history.
                ContentBody::TypingMessage(tm)=>if tm.group_id.is_none() {
                    let active=tm.action==Some(typing_message::Action::Started as i32);
                    emit("typing",json!({"id":c.metadata.sender.service_id_string(),"active":active}));
                },
                ContentBody::ReceiptMessage(rm)=>{
                    let status = match rm.r#type() {
                        receipt_message::Type::Delivery => 1,
                        receipt_message::Type::Read | receipt_message::Type::Viewed => 2,
                    };
                    let tid = c.metadata.sender.service_id_string();
                    let mut updated = false;
                    for &ts in &rm.timestamp {
                        if sqlx::query(
                            "INSERT INTO sam_receipts(thread_id,ts,status) VALUES(?,?,?) ON CONFLICT(thread_id,ts) DO UPDATE SET status=MAX(status,excluded.status)",
                        )
                        .bind(&tid)
                        .bind(ts as i64)
                        .bind(status)
                        .execute(&inbox.db)
                        .await
                        .is_ok()
                        {
                            updated = true;
                        }
                    }
                    if updated {
                        if synced { emit("changed", Value::Null); } else { dirty = true; }
                    }
                },
                _=>if synced { emit("changed", Value::Null); } else { dirty = true; },
            }
        },
        Some(Received::QueueEmpty)=>{
            last_activity = tokio::time::Instant::now();
            strikes = 0;
            synced = true;
            dirty = false;
            emit("changed", Value::Null);
        },
        Some(Received::DecryptionError(sender))=>{
            // Match Signal Desktop: quietly archive the stale session and send a NullMessage
            // reset (rate-limited per ACI) instead of flashing a global error banner.
            if matches!(sender, ServiceId::Aci(_))
                && reset_cooldown
                    .get(&sender)
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(300))
            {
                reset_cooldown.insert(sender, tokio::time::Instant::now());
                let mut m = client.clone();
                tokio::task::spawn_local(async move {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(15),
                        m.send_session_reset(&sender, now()),
                    )
                    .await;
                });
            }
        },
        None=>disconnect!(),
        },
        line=lines.next_line()=>{
        let Some(line)=line? else{return Ok(())};
        let q:Value=serde_json::from_str(&line)?;
        let thread=inbox.peers.get(q["id"].as_str().unwrap_or("")).cloned();
        let op=q["op"].as_str().unwrap_or("").to_owned();
        let ordered=matches!(op.as_str(),"send"|"file");
        if ordered || ACTIONS.contains(&op.as_str()) {
            match thread {
                Some(t) => {
                    let tx = if ordered {&messages} else {&actions};
                    let _ = tx.send((t, q));
                }
                None => emit("reply",json!({"seq":q["seq"],"error":"Hội thoại chưa sẵn sàng. Mở lại hội thoại rồi thử lại."})),
            }
            continue;
        }
        if op=="typing" {
            // Fire and forget: a late typing indicator is worthless, a stalled loop is not.
            if let Some(Thread::Contact(s))=thread {
                let action=if q["input"].as_bool().unwrap_or(true) {typing_message::Action::Started} else {typing_message::Action::Stopped};
                let mut m=client.clone();
                tokio::task::spawn_local(async move{
                    let ts=now();
                    let tm=TypingMessage{timestamp:Some(ts),action:Some(action as i32),group_id:None};
                    let _=tokio::time::timeout(Duration::from_secs(5),m.send_message(s,ContentBody::TypingMessage(tm),ts)).await;
                });
            }
            reply(&q,Value::Null);
            continue;
        }
        if q["op"]=="signalMedia" || q["op"]=="save" {
            let m=client.clone();
            let db=inbox.db.clone();
            let slots=slots.clone();
            let save=q["op"]=="save";
            tokio::task::spawn_local(async move{
                let _permit=if save {None} else {slots.acquire_owned().await.ok()};
                let limit=Duration::from_secs(if save {900} else {120});
                let result=match thread {
                    Some(t)=>tokio::time::timeout(limit,media::download(m,&db,t,&q)).await.ok(),
                    None=>None,
                };
                match result {
                    Some(Ok(meta))=>reply(&q,meta),
                    _=>emit("reply",json!({"seq":q["seq"],"error":"Không tải được tệp Signal. Kiểm tra mạng rồi thử lại."})),
                }
            });
            continue;
        }
        if q["op"]=="signalStickerImg" {
            let m=client.clone();
            tokio::task::spawn_local(async move{
                let res = async {
                    let pack_id = hex::decode(q["detail"]["packId"].as_str().unwrap_or(""))?;
                    let pack_key = hex::decode(q["detail"]["packKey"].as_str().unwrap_or(""))?;
                    let sid = q["detail"]["stickerId"].as_u64().context("stickerId")? as u32;
                    let bytes = tokio::time::timeout(Duration::from_secs(15), m.download_sticker(&pack_id, &pack_key, sid)).await??;
                    let mime = if bytes.starts_with(b"\x89PNG") { "png" } else { "webp" };
                    Ok::<_, anyhow::Error>(json!(format!("data:image/{mime};base64,{}", STANDARD.encode(bytes))))
                }.await;
                match res {
                    Ok(v) => reply(&q, v),
                    Err(_) => reply(&q, Value::Null),
                }
            });
            continue;
        }
        if q["op"]=="avatar"{
        let m=client.clone();
        let Some(t)=inbox.peers.get(q["id"].as_str().unwrap_or("")).cloned() else{reply(&q,Value::Null);continue};
        tokio::task::spawn_local(async move{
        let data=tokio::time::timeout(Duration::from_secs(10),avatar(m,t)).await.ok().and_then(Result::ok).unwrap_or(Value::Null);
        reply(&q,data)
        });
        continue;
        }
        if q["op"]=="logout"{
        use presage::store::Store;
        let remote=tokio::time::timeout(Duration::from_secs(12),client.unlink_self()).await;
        inbox.db.close().await;
        store.close().await?;
        for suffix in ["","-wal","-shm"]{
        let f=dir.join(format!("signal.db{suffix}"));
        if f.exists(){std::fs::remove_file(f)?;}
        }
        reply(&q,Value::Null);
        emit("relink",if matches!(remote,Ok(Ok(()))){json!("Liên kết lại Signal bằng mã QR")}else{json!("Đã đăng xuất cục bộ. Hãy gỡ Sam-AIO trong Thiết bị đã liên kết trên điện thoại.")});
        return Ok(())
        }
        // Group and lookup calls still run inline; cap them so reception resumes.
        match tokio::time::timeout(Duration::from_secs(30),inbox.request(&mut client,&q)).await{
        Ok(Ok(data))=>reply(&q,data),
        _ if op=="newPeer"=>emit("reply",json!({"seq":q["seq"],"error":"Không tra được Signal. Kiểm tra tên đầy đủ có đuôi số hoặc số điện thoại quốc tế."})),
        _=>emit("reply",json!({"seq":q["seq"],"error":"Không thực hiện được thao tác Signal. Kiểm tra kết nối và thử lại."})),
        }
        }
        }
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if tokio::task::LocalSet::new().run_until(run()).await.is_err() {
        emit(
            "failed",
            json!("Không kết nối được Signal. Kiểm tra mạng và trạng thái thiết bị liên kết."),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::{libsignal_service::content::Metadata, store::Store};

    fn contact(n: u128) -> ServiceId {
        ServiceId::Aci(uuid::Uuid::from_u128(n).into())
    }
    fn sample(ts: u64) -> Content {
        let time = (UNIX_EPOCH + Duration::from_millis(ts)).into();
        Content::from_body(
            DataMessage {
                timestamp: Some(ts),
                body: Some(format!("message {ts}")),
                ..Default::default()
            },
            Metadata {
                sender: contact(1),
                destination: contact(2),
                sender_device: 1u8.try_into().unwrap(),
                pni_verified: None,
                client_timestamp: time,
                server_timestamp: time,
                needs_receipt: false,
                unidentified_sender: false,
                was_plaintext: false,
                server_guid: None,
            },
        )
    }
    fn revision(ts: u64, target: u64, body: &str) -> Content {
        let mut event = sample(ts);
        event.body = ContentBody::EditMessage(EditMessage {
            target_sent_timestamp: Some(target),
            data_message: Some(DataMessage {
                body: Some(body.into()),
                timestamp: Some(ts),
                ..Default::default()
            }),
        });
        event
    }

    #[tokio::test]
    async fn group_edit_keeps_quote_and_expires_with_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, db) = database(&dir.path().join("group.db"), "test").await?;
        let inbox = Inbox {
            db,
            peers: HashMap::new(),
            names: HashMap::new(),
            summaries: HashMap::new(),
            last_directory_sync: None,
            me: contact(1),
        };
        let group = Thread::Group([7; 32]);
        let mut original = sample(100);
        if let ContentBody::DataMessage(d) = &mut original.body {
            d.quote = Some(Quote {
                id: Some(99),
                text: Some("quoted".into()),
                ..Default::default()
            });
        }
        store.save_message(&group, original).await?;
        store
            .save_message(&group, revision(200, 100, "updated"))
            .await?;
        let mut expiring = sample(300);
        if let ContentBody::DataMessage(d) = &mut expiring.body {
            d.expire_timer = Some(1);
        }
        store.save_message(&group, expiring).await?;
        store
            .save_message(&group, revision(400, 300, "expired"))
            .await?;
        assert!(purge(&inbox.db).await?);
        assert!(store.message(&group, 400).await?.is_none());
        let rows = inbox.history(&store, &group, 1000).await?;
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(rows[0]["text"], "updated");
        assert_eq!(rows[0]["from"], "me");
        assert_eq!(rows[0]["editable"], true);
        assert_eq!(rows[0]["reply"]["text"], "quoted");
        inbox.db.close().await;
        store.close().await?;
        Ok(())
    }

    #[tokio::test]
    async fn edit_projection_survives_paging_and_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("edits.db");
        let t = Thread::Contact(contact(1));
        for first in [true, false] {
            let (store, db) = database(&path, "test").await?;
            let mut inbox = Inbox {
                db,
                peers: HashMap::new(),
                names: HashMap::new(),
                summaries: HashMap::new(),
                last_directory_sync: None,
                me: contact(2),
            };
            if first {
                store.save_message(&t, sample(10)).await?;
                store.save_message(&t, sample(20)).await?;
                store.save_message(&t, revision(30, 10, "first")).await?;
                store.save_message(&t, revision(40, 10, "second")).await?;
                let mut forged = revision(50, 10, "wrong sender");
                forged.metadata.sender = contact(3);
                store.save_message(&t, forged).await?;
                let mut sync = revision(60, 20, "from phone");
                let ContentBody::EditMessage(edit) = sync.body else {
                    unreachable!()
                };
                sync.body = ContentBody::SynchronizeMessage(presage::proto::SyncMessage {
                    content: Some(SyncContent::Sent(presage::proto::sync_message::Sent {
                        timestamp: Some(60),
                        edit_message: Some(edit),
                        ..Default::default()
                    })),
                    ..Default::default()
                });
                store.save_message(&t, sync).await?;
                index_pending(&inbox.db).await?;
            }
            let history = inbox.history(&store, &t, 100).await?;
            assert_eq!(history.as_array().unwrap().len(), 2);
            assert_eq!(history[0]["text"], "second");
            assert_eq!(history[0]["ts"], 10);
            assert_eq!(history[0]["edited"], true);
            assert_eq!(history[1]["text"], "from phone");
            assert_eq!(inbox.history(&store, &t, 20).await?[0]["text"], "second");
            assert_eq!(inbox.search(&store, &t, "second").await?[0]["ts"], 10);
            assert_eq!(inbox.search(&store, &t, "message 10").await?, json!([]));
            let list = inbox.list(&store).await?;
            assert_eq!(list[0]["last"], "from phone");
            assert_eq!(list[0]["unread"], 2);
            if first {
                // Simulate an archive created before the revision index existed.
                sqlx::query("DROP TABLE sam_edits")
                    .execute(&inbox.db)
                    .await?;
            }
            inbox.db.close().await;
            store.close().await?;
        }
        Ok(())
    }

    #[test]
    fn resend_keeps_client_timestamp() {
        let ts = now() - 60_000;
        assert_eq!(send_ts(&json!({"detail": {"clientTs": ts}})), ts);
        let stale = now() - 2 * 24 * 3600 * 1000;
        assert!(send_ts(&json!({"detail": {"clientTs": stale}})).abs_diff(now()) < 5_000);
        assert!(send_ts(&json!({})).abs_diff(now()) < 5_000);
    }

    #[tokio::test]
    async fn stored_copy_marks_message_sent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, db) = database(&dir.path().join("sent.db"), "test").await?;
        let t = Thread::Contact(contact(2));
        store.save_message(&t, sample(500)).await?;
        let stored = store.message(&t, 500).await?;
        assert!(own_copy(stored.as_ref(), contact(1), Some("message 500")));
        assert!(!own_copy(stored.as_ref(), contact(1), Some("other text")));
        assert!(!own_copy(stored.as_ref(), contact(3), Some("message 500")));
        assert!(!own_copy(store.message(&t, 501).await?.as_ref(), contact(1), Some("message 500")));
        db.close().await;
        store.close().await?;
        Ok(())
    }

    #[test]
    fn only_sleep_counts_as_clock_jump() {
        let s = Duration::from_secs;
        assert!(!slept(s(40), s(40)), "busy loop");
        assert!(!slept(s(15), s(15)));
        assert!(slept(s(600), s(15)), "macOS sleep");
    }

    #[test]
    fn media_and_preview_respect_view_once() {
        use presage::proto::{AttachmentPointer, Preview, data_message::Sticker};
        let mut c = sample(100);
        let ContentBody::DataMessage(d) = &mut c.body else {
            panic!()
        };
        d.body = None;
        let img = AttachmentPointer {
            content_type: Some("image/jpeg".into()),
            ..Default::default()
        };
        d.sticker = Some(Sticker {
            data: Some(img.clone()),
            ..Default::default()
        });
        assert_eq!(text(&c).as_deref(), Some("[Sticker]"));
        let ContentBody::DataMessage(d) = &mut c.body else {
            panic!()
        };
        d.attachments.push(img.clone());
        d.attachments.push(AttachmentPointer {
            content_type: Some("video/mp4".into()),
            ..Default::default()
        });
        d.preview.push(Preview {
            url: Some("https://example.org".into()),
            image: Some(img),
            ..Default::default()
        });
        let fields = media::fields(&c);
        assert_eq!(fields["items"][0]["kind"], "photo");
        assert_eq!(fields["items"][1]["kind"], "video");
        assert_eq!(fields["items"][2]["kind"], "sticker");
        assert_eq!(fields["items"][3]["preview"], 0);
        let ContentBody::DataMessage(d) = &mut c.body else {
            panic!()
        };
        d.is_view_once = Some(true);
        assert!(media::fields(&c).is_null());
    }
    #[tokio::test]
    async fn skipped_events_do_not_hide_old_messages() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "sam-signal-pages-{}-{}.db",
            std::process::id(),
            now()
        ));
        let (store, db) = database(&path, "sample").await?;
        let inbox = Inbox {
            db,
            peers: HashMap::new(),
            names: HashMap::new(),
            summaries: HashMap::new(),
            last_directory_sync: None,
            me: contact(2),
        };
        let thread = Thread::Contact(contact(1));
        store.save_message(&thread, sample(10)).await?;
        for ts in 11..75 {
            let mut empty = sample(ts);
            if let ContentBody::DataMessage(d) = &mut empty.body {
                d.body = None
            }
            store.save_message(&thread, empty).await?;
        }
        store.save_message(&thread, sample(80)).await?;
        let rows = inbox.history(&store, &thread, 90).await?;
        assert_eq!(rows.as_array().unwrap().len(), 2);
        assert_eq!(rows[0]["text"], "message 10");
        inbox.db.close().await;
        store.close().await?;
        std::fs::remove_file(path)?;
        Ok(())
    }
    #[tokio::test]
    async fn encrypted_history_and_read_state_survive_restart() -> Result<()> {
        let dir =
            std::env::temp_dir().join(format!("signal-test-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("test.db");
        let peer = Thread::Contact(contact(1));
        let group = Thread::Group([7; 32]);
        for first in [true, false] {
            let (store, db) = database(&path, "testkey").await?;
            let mut inbox = Inbox {
                db,
                peers: HashMap::new(),
                names: HashMap::new(),
                summaries: HashMap::new(),
                last_directory_sync: None,
                me: contact(2),
            };
            if first {
                let mut expired = sample(999);
                if let ContentBody::DataMessage(d) = &mut expired.body {
                    d.expire_timer = Some(10);
                }
                store.save_message(&peer, expired).await?;
                assert!(purge(&inbox.db).await?);
                assert!(store.message(&peer, 999).await?.is_none());
                store.save_message(&peer, sample(1000)).await?;
                store.save_message(&peer, sample(2000)).await?;
                store.save_message(&group, sample(3000)).await?;
            }
            let list = inbox.list(&store).await?;
            let rows = list.as_array().unwrap();
            assert_eq!(rows.len(), 2);
            let dm = rows.iter().find(|r| r["id"] == key(&peer)).unwrap();
            assert_eq!(dm["last"], "message 2000");
            assert_eq!(dm["unread"], if first { 2 } else { 0 });
            assert_eq!(
                inbox.history(&store, &peer, 2000).await?[0]["text"],
                "message 1000"
            );
            assert_eq!(
                inbox.history(&store, &group, i64::MAX as u64).await?[0]["text"],
                "message 3000"
            );
            assert!(!list.to_string().contains(&hex::encode([7; 32])));
            inbox.read(&peer).await?;
            inbox.db.close().await;
            store.close().await?;
        }
        assert!(!std::fs::read(&path)?.starts_with(b"SQLite format 3"));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
