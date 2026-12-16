# Sam-AIO

**All-in-One Native Desktop Messenger, Mail & Offline Utility Suite for macOS — built with Rust, Tauri v2, TypeScript, and SQLCipher.**

Sam-AIO gom các ứng dụng nhắn tin phổ biến (**Zalo**, **Telegram**, **Signal**, **WhatsApp**, **Facebook Messenger**), đọc thư (**QQ Mail**), **Ghi chú nhanh** mã hóa cục bộ và bộ **100+ công cụ offline (Sam-Tool)** vào một cửa sổ macOS nhẹ, bảo mật và thống nhất theo giao diện tối **Obsidian Signal**.

> **Trạng thái nền tảng:** Hiện hỗ trợ chính thức **macOS Apple Silicon (`aarch64`, macOS 12+)**.

---

## Mục lục

1. [Điểm nổi bật](#điểm-nổi-bật)
2. [Tính năng chi tiết theo nền tảng](#tính-năng-chi-tiết-theo-nền-tảng)
3. [Kiến trúc & Công nghệ](#kiến-trúc--công-nghệ)
4. [Bảo mật & Mã hóa dữ liệu](#bảo-mật--mã-hóa-dữ-liệu)
5. [Cài đặt từ file DMG](#cài-đặt-từ-file-dmg)
6. [Biên dịch từ mã nguồn (Development & Release)](#biên-dịch-từ-mã-nguồn-development--release)
7. [Cấu trúc thư mục](#cấu-trúc-thư-mục)
8. [Ghi công & Nguồn mã nguồn mở (Credits & Attribution)](#ghi-công--nguồn-mã-nguồn-mở-credits--attribution)
9. [Giấy phép & Tuyên bố miễn trừ](#giấy-phép--tuyên-bố-miễn-trừ)

---

## Điểm nổi bật

- **4 lõi chat thuần Rust:** Zalo (`zalux`), Telegram (`grammers`), Signal (`presage` / `libsignal`), WhatsApp (`wa-rs`) chạy trực tiếp bằng giao thức gốc thay vì mở nhiều tab trình duyệt ngốn RAM.
- **Đa tài khoản cô lập:** Hỗ trợ thêm nhiều hồ sơ cho từng nền tảng; mỗi hồ sơ có thư mục dữ liệu, khóa mã hóa và phiên riêng biệt.
- **Kéo-thả & Dán ảnh chụp màn hình gốc macOS:** Hỗ trợ kéo thả tệp/ảnh trực tiếp vào khung chat và `Cmd+V` dán ảnh từ `NSPasteboard` trên toàn bộ ứng dụng chat.
- **Tối ưu chuyển hội thoại:** Cache hàng sidebar theo chữ ký nội dung, chọn hội thoại `O(1)`, dựng tin nhắn bằng một lần commit `DocumentFragment`, LRU cache 30 hội thoại và prefetch khi rê chuột.
- **Trình xem ảnh hợp nhất:** Lightbox xem album, dải thumbnail, phóng to/thu nhỏ, xoay 90°, bàn phím `←/→/+/-/0/Esc`, thanh điều khiển dock nổi phía dưới.
- **Giao diện Obsidian Signal:** Bảng màu tối trung tính (`#0B0D10` / `#111419` / `#181C23` / `#5E8BFF`), đường kẻ `1px` sắc nét, đồng bộ từ thanh rail, hộp thư chung, khung chat, QQ Mail, Ghi chú đến Sam-Tool.
- **Mã hóa toàn bộ dữ liệu lúc nghỉ:** SQLCipher cho cơ sở dữ liệu chính, WhatsApp và Signal; AES-256-GCM cho phiên & bộ đệm phương tiện Telegram; quyền tệp khóa và DB khóa chặt `0700`/`0600`.
- **100+ công cụ offline (Sam-Tool) & Ghi chú nhanh:** Xử lý ảnh, PDF, CSV, mã hóa, lập trình, tiện ích Việt Nam (VietQR, đọc số tiền, TCVN3/VNI, CCCD, tính lương, tiền điện EVN, âm lịch…) chạy hoàn toàn trên máy.

---

## Tính năng chi tiết theo nền tảng

*(Các tính năng gọi thoại/gọi video được lược bỏ có chủ đích để giữ mã nguồn gọn nhẹ.)*

| Nền tảng | Lõi / Giao thức | Tính năng chính |
| :--- | :--- | :--- |
| **Zalo** | Thuần Rust (`zalux-r`) | Đăng nhập QR tự xoay vòng, chat 1-1 & nhóm, trích dẫn trả lời, thu hồi/xóa tin, reaction, sticker/GIF, gửi nhiều tệp, ghi âm/phát voice E2EE, phân loại nhãn, bình chọn, nhắc hẹn, gửi danh thiếp, tạo VietQR, kho nội dung đồng bộ, tìm kiếm, quản lý nhóm, ẩn hội thoại có mã PIN. |
| **Telegram** | Thuần Rust (`grammers` MTProto) | Đăng nhập QR + 2FA, thư mục (Folders), chủ đề (Forum Topics), bình chọn & Quiz, dịch tin nhắn MTProto, chuyển tiếp ẩn tên người gửi / ẩn chú thích (kiểu Nicegram), tin nhắn hẹn giờ, Saved Messages, Saved GIFs, nháp đám mây (Cloud Drafts), bộ đếm tự hủy (Auto-Delete TTL), quản lý phiên đang hoạt động, Stories, tìm kiếm toàn cục, phát video/âm thanh mã hóa cục bộ. |
| **Signal** | Thuần Rust (`presage` + `libsignal` sidecar `sam-signal`) | Liên kết thiết bị qua QR + đồng bộ lịch sử, biên nhận đã gửi/đã xem, GroupsV2 (tạo, đổi tên, thêm/xóa thành viên, link mời, rời nhóm), bình chọn (tạo/bỏ phiếu/kết thúc), sticker packs, ghi âm tin nhắn thoại, Stories, tin nhắn tự hủy & ảnh xem một lần (View-Once), tự động khôi phục phiên khi lỗi giải mã, nén ảnh Retina lớn trước khi gửi. |
| **WhatsApp** | Thuần Rust (`homun-app/wa-rs` Multi-Device) | Liên kết QR Multi-Device, lịch sử đồng bộ + nhập bản xuất `.txt`/`.zip`, reaction 2 chiều, sửa tin nhắn, thu hồi cho mọi người, chuyển tiếp, tìm kiếm, ghi âm & phát voice PTT, bình chọn, tin nhắn tự hủy (24h/7d/90d), ghim/lưu trữ/đánh dấu chưa đọc, chặn/bỏ chặn, quản lý nhóm (đổi tên, link mời, thêm/xóa, cấp/hạ quản trị, rời nhóm). |
| **FB Messenger** | WebView cô lập (`messenger.com`) | Chạy trực tiếp `messenger.com` trong WebView tách biệt theo từng hồ sơ: hỗ trợ đầy đủ E2EE (Armadillo/Labyrinth), gửi/nhận tin, ảnh/video, poll, kéo thả tệp, đồng bộ số tin chưa đọc lên thanh rail, tránh rủi ro checkpoint tài khoản do lệch fingerprint. |
| **QQ Mail** | Sidecar `qqmail-cli` (Read-Only + Keychain) | Màn hình đọc thư 2 cột ngay trong Sam-AIO, lọc theo thư mục/chưa đọc/tiêu đề, lưu mã ủy quyền qua macOS Keychain, không mở trình duyệt ngoài. |
| **Ghi chú nhanh** | Rust + SQLCipher (`localchat.db`) | Dán nhanh ghi chú theo nguồn ứng dụng, ghim, tìm kiếm tức thì, lưu trong cơ sở dữ liệu mã hóa cục bộ. |
| **Sam-Tool** | Rust (`lopdf`, `image`, `csv`, `zip`, `webp`) + TypeScript | **111 công cụ offline** thuộc 10 nhóm: *Việt Nam, Ảnh & Thiết kế, PDF & Tài liệu, Dữ liệu & CSV, Lập trình, Bảo mật & Tiện ích, Văn bản, Tính toán, Đổi đơn vị, Phong thủy & Âm lịch*. |

---

## Kiến trúc & Công nghệ

```text
┌──────────────────────────────────────────────────────────────────────┐
│                      Frontend (TypeScript + Vite)                    │
│  src/main.ts · src/zalo.ts · src/zalo_tools.ts · src/telegram_media  │
│  src/qqmail.ts · src/sam_tools.ts · Obsidian Signal CSS              │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ Tauri v2 IPC + Custom Protocol
┌───────────────────────────────▼──────────────────────────────────────┐
│                    Core Rust Backend (src-tauri)                     │
│  • main.rs / chat9.rs / db.rs / vault.rs (SQLCipher) / local_key.rs  │
│  • zalo.rs      ──► zalux (zalo-app / zalo-core, Rust)               │
│  • telegram.rs  ──► grammers-client (MTProto) + AES-256-GCM cache    │
│  • whatsapp.rs  ──► homun-app/wa-rs + SQLCipher session & archive    │
│  • signal9.rs   ──► Sidecar: sam-signal (presage + libsignal)        │
│  • qqmail.rs    ──► Sidecar: qqmail-cli (IMAP read-only JSON CLI)    │
│  • clip.rs      ──► macOS NSPasteboard (objc2-app-kit)               │
│  • tools.rs     ──► Offline PDF / Image / CSV / ZIP engine           │
└──────────────────────────────────────────────────────────────────────┘
```

- **Khung ứng dụng:** Tauri v2 (`tauri = 2`), Rust Edition 2021 (`src-tauri`) & Rust Edition 2024 (`signal-worker`).
- **Frontend:** TypeScript 5.7 + Vite 6, không dùng framework nặng (chỉ 2 runtime dependency là `lottie-web` cho sticker TGS và `qrcode` cho hiển thị QR).
- **Lý do tách `signal-worker` (`sam-signal`) thành sidecar:** `presage` và lõi `rusqlite` SQLCipher yêu cầu hai phiên bản `libsqlite3-sys` không tương thích trong cùng một đồ thị Cargo; tách thành tiến trình con Rust giao tiếp qua `stdin`/`stdout` JSON + sự kiện `sam-chat-wake` giữ độ trễ gần như bằng 0 và cô lập bộ nhớ.

---

## Bảo mật & Mã hóa dữ liệu

Toàn bộ dữ liệu người dùng nằm **ngoài gói ứng dụng**, trong thư mục cục bộ của từng máy:
- `~/Library/Application Support/com.sam.aio/`
- `~/Library/WebKit/com.sam.aio/`

Khi đóng gói file `.dmg` chia sẻ, **không có bất kỳ ghi chú, tin nhắn, tài khoản hay khóa cá nhân nào đi kèm**.

| Thành phần | Cơ chế bảo vệ |
| :--- | :--- |
| **Cơ sở dữ liệu chính (`localchat.db`)** | Mã hóa bằng **SQLCipher** (`PRAGMA cipher_version` được xác thực khi mở); tự động di chuyển DB cũ sang dạng mã hóa kèm kiểm tra toàn vẹn. Quyền thư mục `0700`, tệp DB & khóa `0600`. |
| **WhatsApp (`session.db`, `archive.db`)** | Cả phiên thiết bị lẫn kho lịch sử đều mã hóa bằng **SQLCipher**; khóa 32-byte truyền qua `stdin`, không xuất hiện trong tham số dòng lệnh. |
| **Signal (`signal.db`)** | **SQLCipher** (`presage-store-sqlite`), bật WAL + `busy_timeout(30s)`, quyền tệp `0600`. |
| **Telegram** | Tệp phiên đăng nhập và bộ đệm phương tiện seekable mã hóa bằng **AES-256-GCM** (`aes-gcm`). |
| **Zalo** | Master key lưu qua `zalo_app::vault` + macOS Keychain theo từng hồ sơ; tệp thoại tạm gắn quyền `0600` và tự xóa khi đóng. |
| **Tệp tạm (clipboard, ghi âm)** | Tạo trong thư mục riêng quyền `0700`, tệp quyền `0600`. |

---

## Cài đặt từ file DMG

1. Tải file `Sam-AIO_<version>_aarch64.dmg` (Apple Silicon, macOS 12+).
2. Mở file `.dmg` và kéo **Sam-AIO.app** vào thư mục **Applications**.
3. **Lưu ý macOS Gatekeeper (lần mở đầu tiên):**
   - Nếu bản phát hành dùng chữ ký ad-hoc (chưa qua Apple Developer Notarization), macOS có thể hiển thị cảnh báo khi mở ứng dụng tải từ internet.
   - **Cách mở bằng giao diện (không cần Terminal):** Bấm mở Sam-AIO → bấm **Done** → vào **System Settings → Privacy & Security** → cuộn xuống bấm **Open Anyway** (chỉ cần thực hiện 1 lần duy nhất).
   - **Hoặc qua Terminal:**
     ```bash
     xattr -cr /Applications/Sam-AIO.app
     ```

---

## Biên dịch từ mã nguồn (Development & Release)

### 1. Yêu cầu hệ thống (macOS Apple Silicon)

- **macOS 12+** & **Xcode Command Line Tools** (`xcode-select --install`)
- **Rust** (stable toolchain hỗ trợ Edition 2024, qua `rustup`)
- **Node.js 20+** & **npm**
- **CMake** (bắt buộc cho `boring-sys` trong `signal-worker`):
  ```bash
  brew install cmake
  ```
- *(Tùy chọn cho Telegram)* Tạo `api_id` và `api_hash` tại [my.telegram.org/apps](https://my.telegram.org/apps), lưu vào tệp `~/Library/Application Support/Sam-AIO-Developer/api.conf` gồm 2 dòng (quyền `chmod 600`):
  ```text
  12345678
  0123456789abcdef0123456789abcdef
  ```
  Khi chạy `cargo build` / `tauri build`, `src-tauri/build.rs` sẽ tự đọc tệp cục bộ này (không lưu vào git) để nhúng vào bản phát hành.
- *(Tùy chọn cho QQ Mail)* Cài `qqmail-cli` vào `~/.local/bin/qqmail-cli`; `build.rs` sẽ tự đóng gói kèm thành sidecar nếu tệp tồn tại.

### 2. Chạy chế độ phát triển (Dev)

```bash
npm install
npm run tauri dev
```

### 3. Chạy kiểm thử (Tests & Typecheck)

```bash
# Kiểm tra TypeScript & Vite build
npx tsc --noEmit -p . && npm run build

# Kiểm thử backend chính (47 unit tests)
cd src-tauri && cargo test

# Kiểm thử Signal worker (8 unit tests)
cd ../signal-worker && cargo test
```

### 4. Đóng gói bản Release (.app & .dmg)

```bash
npm run tauri build
```

Bản xuất nằm tại:
- `src-tauri/target/release/bundle/macos/Sam-AIO.app`
- `src-tauri/target/release/bundle/dmg/Sam-AIO_<version>_aarch64.dmg`

*(Nếu bạn có chứng chỉ Apple Developer ID, thiết lập 4 biến môi trường `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` trước khi chạy `npm run tauri build` để tự động ký và notarize với Apple.)*

---

## Cấu trúc thư mục

```text
.
├── index.html                    # Giao diện khung ứng dụng chính
├── package.json                  # Cấu hình Vite / TypeScript / Tauri CLI
├── public/                       # Tài nguyên tĩnh (biểu tượng)
├── src/                          # Frontend TypeScript + CSS (Obsidian Signal)
│   ├── main.ts                   # Điều phối rail, hồ sơ, hộp thư chung, ghi chú
│   ├── zalo.ts                   # Giao diện chat hợp nhất (Zalo / TG / Signal / WA)
│   ├── zalo_tools.ts             # Tiện ích Zalo & trình xem album ảnh
│   ├── telegram_media.ts         # Quản lý media, video, sticker Lottie & lightbox
│   ├── qqmail.ts                 # Màn hình đọc thư QQ Mail 2 cột
│   ├── sam_tools.ts              # 111 công cụ offline Sam-Tool
│   └── styles.css / zalo.css / zalo_tools.css
├── signal-worker/                # Sidecar Rust độc lập cho Signal (sam-signal)
│   └── src/
│       ├── main.rs               # Lõi Presage, SQLCipher, WebSocket, nhận/gửi
│       ├── groups.rs             # GroupsV2 (tạo, sửa, thành viên, link mời)
│       ├── media.rs              # Giải mã/nén đính kèm & sticker
│       └── transfer.rs           # Đồng bộ lịch sử liên kết thiết bị
└── src-tauri/                    # Backend Rust chính (Tauri v2)
    ├── build.rs                  # Biên dịch sam-signal, gom qqmail-cli & config TG
    ├── tauri.conf.json           # Cấu hình bundle & sidecar
    ├── zalux/                    # Thư viện giao thức Zalo (derived from zalux-r)
    └── src/
        ├── main.rs               # Khởi tạo Tauri, WebView, lệnh IPC
        ├── db.rs / vault.rs / local_key.rs  # SQLCipher & quản lý khóa
        ├── chat9.rs / signal9.rs / sam_bridge.rs # Cầu nối IPC & worker
        ├── zalo.rs & zalo/       # Tích hợp Zalo, công cụ & voice E2EE
        ├── telegram.rs / telegram_ext.rs / telegram_media.rs / telegram_cache.rs
        ├── whatsapp.rs / whatsapp_ext.rs / wa_media.rs / wa_export.rs
        ├── qqmail.rs             # Cầu nối read-only tới qqmail-cli
        ├── clip.rs               # Đọc clipboard tệp/ảnh macOS (NSPasteboard)
        └── tools.rs              # Xử lý tệp/ảnh/PDF/CSV offline cho Sam-Tool
```

---

## Ghi công & Nguồn mã nguồn mở (Credits & Attribution)

Sam-AIO được xây dựng trên nền tảng công sức của nhiều tác giả và cộng đồng mã nguồn mở tuyệt vời. Xin gửi lời cảm ơn và tôn trọng đầy đủ tới các dự án gốc dưới đây:

| Dự án / Thư viện | Tác giả / Nguồn | Vai trò trong Sam-AIO | Giấy phép gốc |
| :--- | :--- | :--- | :--- |
| **[zalux-r](https://github.com/todo-laterx/zalux-r)** | Zalux contributors (`todo-laterx`) | Lõi giao thức và ứng dụng Zalo bằng Rust (`src-tauri/zalux/`, kế thừa từ `d4e486d` kèm bản vá tới `b731a62` — xem [NOTICE.md](src-tauri/zalux/NOTICE.md)). | `GPL-3.0-only` |
| **[grammers](https://github.com/Lonami/grammers)** | Lonami & contributors (`v0.12.0`) | Thư viện MTProto thuần Rust cho Telegram (`grammers-client`, `grammers-session`). | `MIT` / `Apache-2.0` |
| **[presage](https://github.com/whisperfish/presage)** | Whisperfish & Presage contributors (`81815abf`) | Client Signal bằng Rust (`presage`, `presage-store-sqlite`) và fork `rusqlite` hỗ trợ SQLCipher. | `AGPL-3.0` |
| **[libsignal](https://github.com/signalapp/libsignal)** & **[SparsePostQuantumRatchet](https://github.com/signalapp/SparsePostQuantumRatchet)** | Signal Messenger (`v0.108.2`, `v1.7.0`) | Mật mã đầu cuối, backup & giải mã khóa tài khoản Signal, kèm **[signalapp/boring](https://github.com/signalapp/boring)** (`signal-v5.4.0`). | `AGPL-3.0` |
| **[homun-app/wa-rs](https://github.com/homun-app/wa-rs)** *(dựa trên **[oxidezap/whatsapp-rust](https://github.com/oxidezap/whatsapp-rust)**)* | Homun & OxideZap contributors (`e305789`) | Lõi giao thức WhatsApp Multi-Device thuần Rust (`whatsapp-rust`, `whatsapp-rust-sqlite-storage`). | Theo repo gốc |
| **[qqmail-cli](https://github.com/situker/qqmail-cli)** | `situker` | Công cụ dòng lệnh đọc thư QQ Mail (JSON schema v1 + Keychain). | Theo repo gốc |
| **[Tauri v2](https://github.com/tauri-apps/tauri)** | Tauri Programme within The Commons Conservancy | Khung ứng dụng desktop nhẹ thay thế Electron. | `MIT` / `Apache-2.0` |
| **[rusqlite](https://github.com/rusqlite/rusqlite)** & **[SQLCipher](https://github.com/sqlcipher/sqlcipher)** | rusqlite contributors & Zetetic LLC | Lưu trữ và mã hóa toàn bộ cơ sở dữ liệu SQLite cục bộ. | `MIT` / `BSD-3-Clause` |
| **[RustCrypto (`aes-gcm`, `sha1`, `sha2`)](https://github.com/RustCrypto)** & **[ring](https://github.com/briansmith/ring)** | RustCrypto & Brian Smith | Mã hóa AES-256-GCM cho phiên/cache Telegram và mật mã TLS. | `MIT` / `Apache-2.0` / ISC |
| **[image-rs](https://github.com/image-rs/image)**, **[lopdf](https://github.com/J-F-Liu/lopdf)**, **[zip-rs](https://github.com/zip-rs/zip2)**, **[objc2](https://github.com/madsmtm/objc2)** | Cộng đồng Rust | Nén/xử lý ảnh, PDF, ZIP và tích hợp `NSPasteboard` trên macOS. | `MIT` / `Apache-2.0` |
| **[lottie-web](https://github.com/airbnb/lottie-web)**, **[node-qrcode](https://github.com/soldair/node-qrcode)**, **[Vite](https://github.com/vitejs/vite)** | Airbnb, soldair, Evan You & contributors | Trình phát sticker vector TGS, vẽ mã QR và build frontend. | `MIT` |

> Nếu bất kỳ tác giả nào muốn bổ sung, chỉnh sửa ghi công hoặc trao đổi về bản quyền, vui lòng mở Issue hoặc Pull Request.

---

## Giấy phép & Tuyên bố miễn trừ

- **Giấy phép:** Vì dự án tích hợp trực tiếp các thành phần copyleft mạnh như `zalux-r` (`GPL-3.0-only`) và `presage` / `libsignal` (`AGPL-3.0`), mã nguồn công khai của Sam-AIO tuân thủ đầy đủ các điều khoản nguồn mở tương ứng (xem tệp `LICENSE` và `src-tauri/zalux/NOTICE.md`).
- **Miễn trừ trách nhiệm:** Sam-AIO là dự án độc lập phục vụ nhu cầu cá nhân và nghiên cứu, **không liên kết, không được tài trợ hay chứng thực** bởi Zalo (VNG), Telegram, Signal Foundation, WhatsApp (Meta), Facebook (Meta) hoặc Tencent (QQ Mail). Mọi nhãn hiệu thuộc quyền sở hữu của chủ sở hữu tương ứng. Người dùng tự chịu trách nhiệm khi sử dụng tài khoản cá nhân với phần mềm bên thứ ba.
