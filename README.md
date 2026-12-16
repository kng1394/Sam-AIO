<div align="center">

<img src="assets/banner.svg" alt="Sam-AIO — All-in-One Native Desktop Messenger, Mail & Offline Utilities" width="100%" />

<br />
<br />

[![macOS Apple Silicon](https://img.shields.io/badge/macOS_12%2B-Apple_Silicon-0B0D10?style=for-the-badge&logo=apple&logoColor=FFFFFF&labelColor=181C23)](https://github.com/samsamkitty/Sam-AIO)
[![Rust](https://img.shields.io/badge/Rust-Tauri_v2-5E8BFF?style=for-the-badge&logo=rust&logoColor=FFFFFF&labelColor=181C23)](https://tauri.app)
[![SQLCipher](https://img.shields.io/badge/Encrypted-SQLCipher_%2B_AES--256--GCM-1B2C4E?style=for-the-badge&logo=sqlite&logoColor=7AA6FF&labelColor=181C23)](#bảo-mật--mã-hóa-dữ-liệu)
[![Sam-Tool](https://img.shields.io/badge/Sam--Tool-111_Offline_Tools-181C23?style=for-the-badge&labelColor=111419)](#111-công-cụ-offline-sam-tool)
[![License: GPL v3](https://img.shields.io/badge/License-GPL--3.0-5E8BFF?style=for-the-badge&labelColor=181C23)](LICENSE)

<br />

<p>
  <strong>Gom Zalo · Telegram · Signal · WhatsApp · Messenger · QQ Mail · Ghi chú · 111 công cụ offline vào một ứng dụng macOS thuần Rust nhẹ, mượt và mã hóa toàn bộ lúc nghỉ.</strong>
</p>

<p>
  <a href="#tính-năng-theo-nền-tảng">Tính năng</a> &nbsp;·&nbsp;
  <a href="#kiến-trúc-hệ-thống">Kiến trúc</a> &nbsp;·&nbsp;
  <a href="#bảo-mật--mã-hóa-dữ-liệu">Bảo mật</a> &nbsp;·&nbsp;
  <a href="#cài-đặt-nhanh-dmg">Cài đặt</a> &nbsp;·&nbsp;
  <a href="#biên-dịch-từ-mã-nguồn">Build từ source</a> &nbsp;·&nbsp;
  <a href="#ghi-công--nguồn-mã-nguồn-mở">Ghi công tác giả</a>
</p>

</div>

---

> [!NOTE]
> **Nền tảng hỗ trợ:** macOS Apple Silicon (`aarch64`, macOS 12+). Toàn bộ tính năng gọi thoại/video được lược bỏ có chủ đích để giữ ứng dụng gọn nhẹ, tập trung tối đa cho nhắn tin, trao đổi tệp và làm việc hằng ngày.

## Vì sao chọn Sam-AIO?

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>⚡ 4 lõi chat thuần Rust — không Electron</strong><br />
      Zalo (<code>zalux</code>), Telegram (<code>grammers</code>), Signal (<code>presage</code>) và WhatsApp (<code>wa-rs</code>) chạy giao thức gốc thay vì mở hàng loạt tab trình duyệt ngốn RAM.
    </td>
    <td width="50%" valign="top">
      <strong>🔐 Mã hóa 100% dữ liệu lúc nghỉ</strong><br />
      <code>SQLCipher</code> cho DB chính, WhatsApp và Signal; <code>AES-256-GCM</code> cho phiên &amp; media cache Telegram; quyền tệp khóa và DB khóa chặt <code>0700/0600</code>.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>🎨 Giao diện Obsidian Signal đồng nhất</strong><br />
      Tông đen trung tính chuẩn macOS Pro (<code>#0B0D10</code> / <code>#111419</code> / <code>#5E8BFF</code>), chuyển hội thoại <code>O(1)</code> kèm hover prefetch &amp; cache 30 cuộc trò chuyện.
    </td>
    <td width="50%" valign="top">
      <strong>📎 Kéo-thả, dán ảnh &amp; xem album chuẩn gốc</strong><br />
      Hỗ trợ kéo thả tệp trực tiếp, dán ảnh chụp màn hình <code>Cmd+V</code> qua <code>NSPasteboard</code> và trình xem ảnh có thanh dock zoom/xoay nổi phía dưới.
    </td>
  </tr>
</table>

---

## Tính năng theo nền tảng

| Nền tảng | Lõi kỹ thuật | Điểm nhấn chức năng |
| :--- | :--- | :--- |
| **Zalo** | `zalux-r` (Rust) | Đăng nhập QR tự xoay vòng · Chat 1-1 & nhóm · Reply trích dẫn · Thu hồi / xóa · Reaction · Sticker / GIF · Gửi nhiều tệp · Voice E2EE · Phân loại nhãn · Bình chọn · Nhắc hẹn · Danh thiếp · Tạo VietQR · Kho nội dung đồng bộ · Ẩn hội thoại bằng PIN |
| **Telegram** | `grammers` (Rust MTProto) | Đăng nhập QR + 2FA · Thư mục (Folders) · Chủ đề (Topics) · Bình chọn & Quiz · Dịch tin nhắn MTProto · Chuyển tiếp ẩn nguồn / ẩn chú thích (kiểu Nicegram) · Hẹn giờ gửi · Saved Messages & Saved GIFs · Cloud Drafts · Auto-Delete TTL · Quản lý phiên hoạt động · Stories · Tìm kiếm toàn cục · Phát video/âm thanh mã hóa |
| **Signal** | `presage` + `libsignal` (`sam-signal`) | Liên kết thiết bị QR + đồng bộ lịch sử · Biên nhận gửi/đã xem · GroupsV2 (tạo, đổi tên, thành viên, link mời, rời nhóm) · Bình chọn · Sticker packs · Ghi âm tin nhắn thoại · Stories · Tin nhắn tự hủy & View-Once · Tự reset phiên khi lỗi giải mã · Nén ảnh Retina lớn |
| **WhatsApp** | `homun-app/wa-rs` (Rust Multi-Device) | Liên kết QR Multi-Device · Đồng bộ lịch sử + nhập bản xuất `.txt`/`.zip` · Reaction 2 chiều · Sửa & thu hồi tin nhắn · Chuyển tiếp · Tìm kiếm · Ghi âm & phát voice PTT · Bình chọn · Tin nhắn tự hủy (24h/7d/90d) · Ghim / lưu trữ / chưa đọc · Chặn / bỏ chặn · Quản lý nhóm đầy đủ |
| **FB Messenger** | WebView cô lập (`messenger.com`) | Chạy trực tiếp `messenger.com` tách riêng từng hồ sơ · Hỗ trợ đầy đủ E2EE (Armadillo/Labyrinth), gửi/nhận, ảnh/video, poll, kéo thả tệp · Đồng bộ badge chưa đọc lên rail · An toàn tài khoản, tránh checkpoint do lệch fingerprint |
| **QQ Mail** | `qqmail-cli` (Read-Only + Keychain) | Đọc thư 2 cột ngay trong Sam-AIO · Lọc theo thư mục, chưa đọc, tiêu đề · Lưu mã ủy quyền qua macOS Keychain |
| **Ghi chú nhanh** | Rust + `SQLCipher` | Lưu nhanh ghi chú theo nguồn ứng dụng · Ghim · Tìm kiếm tức thì · Mã hóa cục bộ trong `localchat.db` |

### 111 công cụ offline (Sam-Tool)

Chạy hoàn toàn trên máy bằng Rust (`lopdf`, `image`, `csv`, `zip`, `webp`) kết hợp TypeScript — không gửi dữ liệu lên máy chủ ngoài.

<details>
<summary><strong>Xem 10 nhóm công cụ tích hợp trong Sam-Tool</strong></summary>

<br />

| Nhóm công cụ | Một số tiện ích tiêu biểu |
| :--- | :--- |
| **Việt Nam** | Đọc số tiền thành chữ, bỏ dấu tiếng Việt, chuyển mã TCVN3/VNI ↔ Unicode, tạo mã VietQR, cắt ảnh thẻ 3×4/4×6, tính lương Gross ↔ Net, tiền điện EVN 6 bậc, chia tiền nhóm, giải mã CCCD, tạo phiếu thu/báo giá A4 |
| **Ảnh & Thiết kế** | Nén ảnh & đổi định dạng (JPG/PNG/WebP), thay đổi kích thước theo Pixel/%, xử lý ảnh cục bộ |
| **PDF & Tài liệu** | Đọc, tách, ghép, trích xuất văn bản & xử lý tệp PDF offline |
| **Dữ liệu & CSV** | Định dạng, chuyển đổi, kiểm tra CSV/JSON |
| **Lập trình** | Format/minify, Regex tester, Base64/URL/JWT, bộ sinh chuỗi & mã hóa |
| **Bảo mật & Tiện ích** | Tạo mật khẩu mạnh, băm SHA/HMAC, tạo mã QR |
| **Văn bản** | Đếm từ/ký tự, so sánh văn bản, chuẩn hóa định dạng |
| **Tính toán & Đổi đơn vị** | Quy đổi đơn vị đo lường, tính toán nhanh |
| **Phong thủy & Âm lịch** | Can Chi, Ngũ Hành, Cung Mệnh, hướng hợp tuổi, Kim Lâu – Hoang Ốc – Tam Tai, thần số học, dịch biển số |

</details>

---

## Kiến trúc hệ thống

```mermaid
flowchart LR
  subgraph UI["Frontend · TypeScript + Vite (Obsidian Signal)"]
    Shell["main.ts · Rail · Inbox · Notes"]
    Chat["zalo.ts · zalo_tools.ts · telegram_media.ts"]
    Extra["qqmail.ts · sam_tools.ts"]
  end

  subgraph Core["Core Backend · Rust + Tauri v2 (src-tauri)"]
    IPC["main.rs · chat9.rs · sam_bridge.rs"]
    Vault["vault.rs · db.rs · local_key.rs (SQLCipher)"]
    Zalo["zalo.rs → zalux (Rust)"]
    TG["telegram.rs → grammers (MTProto + AES-256-GCM)"]
    WA["whatsapp.rs → wa-rs (SQLCipher)"]
    Sys["clip.rs (NSPasteboard) · tools.rs"]
  end

  subgraph Sidecars["Isolated Sidecar Workers"]
    Sig["sam-signal (presage + libsignal + SQLCipher)"]
    QQ["qqmail-cli (IMAP Read-Only + Keychain)"]
  end

  UI <-->|Tauri IPC + Custom Protocol| IPC
  IPC --> Vault
  IPC --> Zalo
  IPC --> TG
  IPC --> WA
  IPC --> Sys
  IPC <-->|stdio JSON + sam-chat-wake| Sig
  IPC <-->|JSON schema v1| QQ
```

- **Frontend tối giản:** Chỉ dùng 2 runtime dependency (`lottie-web` cho sticker vector TGS và `qrcode`), không kéo framework nặng.
- **Lý do tách `sam-signal` thành sidecar:** `presage` và lõi `rusqlite` SQLCipher yêu cầu hai phiên bản `libsqlite3-sys` khác nhau; tách thành tiến trình con Rust giao tiếp `stdio` JSON + sự kiện `sam-chat-wake` giúp độ trễ gần như bằng 0 và cô lập bộ nhớ.

---

## Bảo mật & Mã hóa dữ liệu

> [!IMPORTANT]
> **Không rò rỉ dữ liệu khi chia sẻ DMG:** Toàn bộ ghi chú nhanh, tài khoản đã đăng nhập, tin nhắn, phiên chat và khóa mã hóa đều lưu tách biệt ngoài ứng dụng tại `~/Library/Application Support/com.sam.aio/` và `~/Library/WebKit/com.sam.aio/`. File `.dmg` xuất ra **không chứa bất kỳ dữ liệu cá nhân nào**.

| Thành phần | Thuật toán & Cơ chế bảo vệ |
| :--- | :--- |
| **DB chính (`localchat.db`)** | **SQLCipher** (xác thực `PRAGMA cipher_version` mỗi lần mở, tự nâng cấp DB cũ kèm `integrity_check`). Quyền thư mục `0700`, DB & khóa `0600`. |
| **WhatsApp (`session.db`, `archive.db`)** | **SQLCipher** cho cả phiên thiết bị và lịch sử; khóa 32-byte truyền qua `stdin` (không qua tham số CLI). |
| **Signal (`signal.db`)** | **SQLCipher** (`presage-store-sqlite`), chế độ WAL + `busy_timeout(30s)`, quyền tệp `0600`. |
| **Telegram** | Phiên đăng nhập và bộ đệm media seekable mã hóa bằng **AES-256-GCM** (`aes-gcm`). |
| **Zalo** | Master key qua `zalo_app::vault` + macOS Keychain tách riêng từng hồ sơ; tệp thoại tạm `0600` tự hủy khi đóng. |
| **Tệp tạm (clipboard / ghi âm)** | Thư mục riêng `0700`, tệp `0600`. |

---

## Cài đặt nhanh (DMG)

1. Tải bản `Sam-AIO_<version>_aarch64.dmg` (macOS 12+, Apple Silicon).
2. Mở file `.dmg` và kéo **Sam-AIO.app** vào **Applications**.

> [!TIP]
> **Mở lần đầu khi gặp cảnh báo macOS Gatekeeper (bản ký ad-hoc):**
> - **Cách bằng giao diện (không cần Terminal):** Mở Sam-AIO → bấm **Done** → vào **System Settings → Privacy & Security** → cuộn xuống bấm **Open Anyway** *(chỉ cần làm 1 lần đầu)*.
> - **Hoặc chạy 1 lệnh Terminal:**
>   ```bash
>   xattr -cr /Applications/Sam-AIO.app
>   ```

---

## Biên dịch từ mã nguồn

### 1. Chuẩn bị môi trường (macOS Apple Silicon)

- **macOS 12+** & **Xcode Command Line Tools** (`xcode-select --install`)
- **Rust** stable hỗ trợ Edition 2024 (`rustup`)
- **Node.js 20+** & **npm**
- **CMake** *(bắt buộc cho `boring-sys` trong `signal-worker`)*:
  ```bash
  brew install cmake
  ```
- *(Tùy chọn cho Telegram)* Lấy `api_id` và `api_hash` tại [my.telegram.org/apps](https://my.telegram.org/apps), lưu vào `~/Library/Application Support/Sam-AIO-Developer/api.conf` (2 dòng, `chmod 600`):
  ```text
  12345678
  0123456789abcdef0123456789abcdef
  ```
  `src-tauri/build.rs` sẽ tự đọc tệp cục bộ này lúc biên dịch (không lưu vào git).
- *(Tùy chọn cho QQ Mail)* Cài `qqmail-cli` tại `~/.local/bin/qqmail-cli` để `build.rs` tự đóng gói kèm thành sidecar.

### 2. Chạy Dev, Kiểm thử & Xuất DMG

```bash
# Cài phụ thuộc frontend & chạy dev
npm install
npm run tauri dev

# Kiểm tra TypeScript & Vite build
npx tsc --noEmit -p . && npm run build

# Chạy bộ kiểm thử Rust (47 tests backend + 8 tests signal-worker)
(cd src-tauri && cargo test)
(cd signal-worker && cargo test)

# Xuất bản phát hành (.app & .dmg tối ưu LTO + strip)
npm run tauri build
```

*(Nếu có chứng chỉ Apple Developer ID, đặt 4 biến môi trường `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` trước khi chạy `npm run tauri build` để tự động ký và notarize.)*

<details>
<summary><strong>Xem cấu trúc thư mục mã nguồn</strong></summary>

```text
.
├── assets/banner.svg             # Banner vector Obsidian Signal
├── index.html                    # Khung ứng dụng chính
├── package.json                  # Cấu hình Vite / TypeScript / Tauri CLI
├── public/                       # Tài nguyên tĩnh
├── src/                          # Frontend TypeScript + CSS (Obsidian Signal)
│   ├── main.ts                   # Điều phối rail, hồ sơ, hộp thư chung, ghi chú
│   ├── zalo.ts                   # Giao diện chat hợp nhất (Zalo / TG / Signal / WA)
│   ├── zalo_tools.ts             # Tiện ích Zalo & trình xem album ảnh
│   ├── telegram_media.ts         # Media, video, sticker Lottie & lightbox dock
│   ├── qqmail.ts                 # Màn hình đọc thư QQ Mail 2 cột
│   ├── sam_tools.ts              # 111 công cụ offline Sam-Tool
│   └── styles.css / zalo.css / zalo_tools.css
├── signal-worker/                # Sidecar Rust cho Signal (sam-signal)
│   └── src/
│       ├── main.rs               # Presage, SQLCipher, WebSocket, nhận/gửi
│       ├── groups.rs             # GroupsV2
│       ├── media.rs              # Giải mã/nén đính kèm & sticker
│       └── transfer.rs           # Đồng bộ lịch sử liên kết thiết bị
└── src-tauri/                    # Backend Rust chính (Tauri v2)
    ├── build.rs                  # Build sam-signal, nhúng qqmail-cli & config TG
    ├── tauri.conf.json           # Cấu hình bundle & sidecar
    ├── zalux/                    # Thư viện Zalo bằng Rust (derived from zalux-r)
    └── src/
        ├── main.rs / chat9.rs / signal9.rs / sam_bridge.rs
        ├── db.rs / vault.rs / local_key.rs
        ├── zalo.rs & zalo/
        ├── telegram.rs / telegram_ext.rs / telegram_media.rs / telegram_cache.rs
        ├── whatsapp.rs / whatsapp_ext.rs / wa_media.rs / wa_export.rs
        ├── qqmail.rs / clip.rs / tools.rs
```

</details>

---

## Ghi công & Nguồn mã nguồn mở

Sam-AIO được xây dựng dựa trên công sức của nhiều tác giả và cộng đồng mã nguồn mở. Xin gửi lời cảm ơn và tôn trọng đầy đủ tới tất cả các dự án gốc:

| Dự án / Thư viện | Tác giả / Nguồn | Vai trò trong Sam-AIO | Giấy phép gốc |
| :--- | :--- | :--- | :--- |
| **[zalux-r](https://github.com/todo-laterx/zalux-r)** | Zalux contributors (`todo-laterx`) | Lõi giao thức & ứng dụng Zalo bằng Rust (`src-tauri/zalux/`, kế thừa từ `d4e486d` kèm bản vá tới `b731a62` — xem [NOTICE.md](src-tauri/zalux/NOTICE.md)). | `GPL-3.0-only` |
| **[grammers](https://github.com/Lonami/grammers)** | Lonami & contributors (`v0.12.0`) | Thư viện MTProto thuần Rust cho Telegram (`grammers-client`, `grammers-session`). | `MIT` / `Apache-2.0` |
| **[presage](https://github.com/whisperfish/presage)** | Whisperfish & Presage contributors (`81815abf`) | Client Signal thuần Rust (`presage`, `presage-store-sqlite`) & fork `rusqlite` SQLCipher. | `AGPL-3.0` |
| **[libsignal](https://github.com/signalapp/libsignal)** & **[SparsePostQuantumRatchet](https://github.com/signalapp/SparsePostQuantumRatchet)** | Signal Messenger (`v0.108.2`, `v1.7.0`) | Mật mã đầu cuối, backup & giải mã khóa tài khoản Signal, kèm **[signalapp/boring](https://github.com/signalapp/boring)** (`signal-v5.4.0`). | `AGPL-3.0` |
| **[homun-app/wa-rs](https://github.com/homun-app/wa-rs)** *(từ **[oxidezap/whatsapp-rust](https://github.com/oxidezap/whatsapp-rust)**)* | Homun & OxideZap contributors (`e305789`) | Lõi giao thức WhatsApp Multi-Device thuần Rust (`whatsapp-rust`, `whatsapp-rust-sqlite-storage`). | Theo repo gốc |
| **[qqmail-cli](https://github.com/situker/qqmail-cli)** | `situker` | Công cụ đọc thư QQ Mail (JSON schema v1 + Keychain). | Theo repo gốc |
| **[Tauri v2](https://github.com/tauri-apps/tauri)** | Tauri Programme | Khung ứng dụng desktop nhẹ thay thế Electron. | `MIT` / `Apache-2.0` |
| **[rusqlite](https://github.com/rusqlite/rusqlite)** & **[SQLCipher](https://github.com/sqlcipher/sqlcipher)** | rusqlite contributors & Zetetic LLC | Lưu trữ và mã hóa toàn bộ cơ sở dữ liệu SQLite cục bộ. | `MIT` / `BSD-3-Clause` |
| **[RustCrypto](https://github.com/RustCrypto)** & **[ring](https://github.com/briansmith/ring)** | RustCrypto & Brian Smith | Mã hóa `AES-256-GCM` cho phiên/cache Telegram và mật mã TLS. | `MIT` / `Apache-2.0` / ISC |
| **[image-rs](https://github.com/image-rs/image)**, **[lopdf](https://github.com/J-F-Liu/lopdf)**, **[zip-rs](https://github.com/zip-rs/zip2)**, **[objc2](https://github.com/madsmtm/objc2)** | Cộng đồng Rust | Xử lý ảnh, PDF, ZIP và tích hợp `NSPasteboard` trên macOS. | `MIT` / `Apache-2.0` |
| **[lottie-web](https://github.com/airbnb/lottie-web)**, **[node-qrcode](https://github.com/soldair/node-qrcode)**, **[Vite](https://github.com/vitejs/vite)** | Airbnb, soldair, Evan You & contributors | Trình phát sticker TGS, vẽ mã QR và build frontend. | `MIT` |

> Nếu bất kỳ tác giả nào muốn bổ sung, điều chỉnh thông tin ghi công hoặc trao đổi bản quyền, vui lòng mở Issue hoặc Pull Request.

---

## Giấy phép & Miễn trừ trách nhiệm

- **Giấy phép:** Dự án phát hành theo **[GNU General Public License v3.0 (GPL-3.0)](LICENSE)** tương thích với các thành phần nguồn mở copyleft sử dụng trong dự án (`zalux-r` `GPL-3.0-only`, `presage` / `libsignal` `AGPL-3.0` — xem thêm [src-tauri/zalux/NOTICE.md](src-tauri/zalux/NOTICE.md)).
- **Miễn trừ trách nhiệm:** Sam-AIO là dự án độc lập, **không liên kết, không được tài trợ hay chứng thực** bởi Zalo (VNG), Telegram, Signal Foundation, WhatsApp (Meta), Facebook (Meta) hay Tencent (QQ Mail). Mọi nhãn hiệu thuộc quyền sở hữu của chủ sở hữu tương ứng.
