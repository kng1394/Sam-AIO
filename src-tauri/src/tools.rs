use anyhow::{bail, ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{DynamicImage, ImageFormat};
use serde::Serialize;
use serde_json::Value;
use sha2::Digest;
use std::io::{Cursor, Write};

#[tauri::command]
pub fn sam_print(webview: tauri::Webview) -> Result<(), String> {
    crate::sam_signal::shell(&webview)?;
    webview.print().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sam_tool(
    webview: tauri::Webview,
    request: tauri::ipc::Request<'_>,
) -> Result<String, String> {
    crate::sam_signal::shell(&webview)?;
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err("Thiếu dữ liệu".into());
    };
    if body.len() > 64 * 1024 * 1024 {
        return Err("Tệp quá lớn (tối đa 64 MB)".into());
    }
    let body = body.clone();
    tauri::async_runtime::spawn_blocking(move || process(&body))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

// Keep file bytes binary across the WebView bridge.
fn process(body: &[u8]) -> Result<String> {
    let mut parts = body.splitn(3, |b| *b == b'\n');
    let op = std::str::from_utf8(parts.next().unwrap_or_default())?;
    let arg = std::str::from_utf8(parts.next().unwrap_or_default())?;
    let data = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("Thiếu dữ liệu"))?;
    if let Some(mode) = op.strip_prefix("image-") {
        let (ext, bytes) = picture(mode, arg, data)?;
        let script = format!(
            r#"POSIX path of (choose file name with prompt "Lưu ảnh dưới tên mới" default name "Sam-Tool.{ext}")"#
        );
        let path = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()?;
        if !path.status.success() {
            ensure!(
                String::from_utf8_lossy(&path.stderr).contains("-128"),
                "Không mở được hộp thoại lưu tệp"
            );
            return Ok("Đã hủy lưu".into());
        }
        let path = std::str::from_utf8(&path.stdout)?.trim_end_matches('\n');
        let mut file = std::fs::File::create_new(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                anyhow::anyhow!("Tệp đã tồn tại, hãy chọn tên mới")
            } else {
                e.into()
            }
        })?;
        if let Err(e) = file.write_all(&bytes) {
            let _ = std::fs::remove_file(path);
            return Err(e.into());
        }
        return Ok(format!(
            "Đã lưu {path} ({:.1} KB → {:.1} KB)",
            data.len() as f64 / 1024.,
            bytes.len() as f64 / 1024.
        ));
    }
    Ok(match op {
        "data-url" => {
            let format = image::guess_format(data)?;
            format!(
                "data:{};base64,{}",
                format.to_mime_type(),
                STANDARD.encode(data)
            )
        }
        "uuid" => {
            let n = arg.parse::<usize>()?;
            ensure!((1..=50).contains(&n), "Chọn từ 1 đến 50 mã");
            (0..n)
                .map(|_| uuid::Uuid::new_v4().to_string())
                .collect::<Vec<_>>()
                .join("\n")
        }
        "qr" => {
            ensure!(data.len() <= 2953, "Nội dung QR quá dài");
            let qr = qrcode::QrCode::new(data)?
                .render::<image::Luma<u8>>()
                .min_dimensions(220, 220)
                .build();
            let mut out = Cursor::new(Vec::new());
            qr.write_to(&mut out, ImageFormat::Png)?;
            format!(
                "data:image/png;base64,{}",
                STANDARD.encode(out.into_inner())
            )
        }
        "keys" | "values" | "yaml" => {
            let map: serde_json::Map<String, Value> = serde_json::from_slice(data)?;
            ensure!(!map.is_empty(), "Cần đối tượng JSON có ít nhất một trường");
            map.into_iter()
                .map(|(k, v)| match op {
                    "keys" => k,
                    "values" => v.to_string(),
                    _ => format!("{}: {}", Value::String(k), v),
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        "escape" => serde_json::to_string(std::str::from_utf8(data)?)?,
        "unescape" => serde_json::from_slice::<String>(data)?,
        "rot13" => std::str::from_utf8(data)?
            .chars()
            .map(|ch| match ch {
                'A'..='M' | 'a'..='m' => (ch as u8 + 13) as char,
                'N'..='Z' | 'n'..='z' => (ch as u8 - 13) as char,
                _ => ch,
            })
            .collect(),
        "hex" | "bin" => {
            ensure!(data.len() <= 4 * 1024 * 1024, "Văn bản quá dài");
            use std::fmt::Write;
            let mut out = String::new();
            for b in data {
                if !out.is_empty() {
                    out.push(' ')
                }
                if op == "hex" {
                    write!(out, "{b:02x}")?
                } else {
                    write!(out, "{b:08b}")?
                }
            }
            out
        }
        "lines" => {
            let s = std::str::from_utf8(data)?;
            let lines = s.split('\n').map(|s| s.trim_end_matches('\r'));
            let values = lines.clone().map(str::trim).filter(|s| !s.is_empty());
            match arg {
                "reverse" => lines.rev().collect::<Vec<_>>().join("\n"),
                "trim-lines" => lines.map(str::trim).collect::<Vec<_>>().join("\n"),
                "quote-lines" => values
                    .map(|s| Value::from(s).to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
                "sql-in" => format!(
                    "({})",
                    values
                        .map(|s| format!("'{}'", s.replace('\'', "''")))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "count-lines" => format!(
                    "• Tổng số dòng: {}\n• Số dòng không trống: {}",
                    lines.count(),
                    values.count()
                ),
                "comma-list" => values.collect::<Vec<_>>().join(", "),
                "single-line" => values.collect::<Vec<_>>().join(" "),
                _ => bail!("Sai thao tác dòng"),
            }
        }
        "pdf-info" | "pdf-text" => {
            let doc = lopdf::Document::load_mem(data)?;
            ensure!(!doc.is_encrypted(), "PDF có mật khẩu");
            let pages: Vec<_> = doc.get_pages().into_keys().collect();
            if op == "pdf-info" {
                format!(
                    "PDF {} • {} trang • {:.1} KB",
                    doc.version,
                    pages.len(),
                    data.len() as f64 / 1024.
                )
            } else {
                let text = doc.extract_text(&pages)?;
                ensure!(
                    !text.trim().is_empty(),
                    "Không đọc được chữ trong PDF. Chưa hỗ trợ OCR ảnh quét."
                );
                text
            }
        }
        "json" => {
            let v: Value = serde_json::from_slice(data)?;
            if arg == "0" {
                serde_json::to_string(&v)?
            } else {
                let mut out = Vec::new();
                let fmt = serde_json::ser::PrettyFormatter::with_indent(if arg == "4" {
                    b"    "
                } else {
                    b"  "
                });
                v.serialize(&mut serde_json::Serializer::with_formatter(&mut out, fmt))?;
                String::from_utf8(out)?
            }
        }
        "base64" => STANDARD.encode(data),
        "decode" => String::from_utf8(STANDARD.decode(std::str::from_utf8(data)?.trim())?)?,
        "SHA-1" => format!("{:x}", sha1::Sha1::digest(data)),
        "SHA-256" => format!("{:x}", sha2::Sha256::digest(data)),
        "SHA-384" => format!("{:x}", sha2::Sha384::digest(data)),
        "SHA-512" => format!("{:x}", sha2::Sha512::digest(data)),
        "csv" => table(arg, data)?,
        _ => bail!("Không hỗ trợ thao tác này"),
    })
}

fn table(mode: &str, data: &[u8]) -> Result<String> {
    let mut writer = csv::WriterBuilder::new()
        .delimiter(if mode == "semicolon" { b';' } else { b',' })
        .from_writer(Vec::new());
    if mode == "from-json" {
        let rows: Vec<serde_json::Map<String, Value>> = serde_json::from_slice(data)?;
        let mut seen = std::collections::HashSet::new();
        let keys: Vec<_> = rows
            .iter()
            .flat_map(|r| r.keys())
            .filter(|k| seen.insert(*k))
            .collect();
        ensure!(!keys.is_empty(), "Cần một mảng JSON chứa các đối tượng");
        writer.write_record(&keys)?;
        for r in &rows {
            writer.write_record(keys.iter().map(|k| match r.get(*k) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
            }))?
        }
    } else {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(mode == "to-json")
            .delimiter(match mode {
                "tab" => b'\t',
                "comma" => b';',
                _ => b',',
            })
            .from_reader(data);
        if mode == "markdown" {
            let mut rows = Vec::new();
            for row in reader.records() {
                let row = row?;
                let cells = row
                    .iter()
                    .map(|c| c.replace('|', "\\|").replace(['\r', '\n'], "<br>"))
                    .collect::<Vec<_>>();
                rows.push(format!("| {} |", cells.join(" | ")));
                if rows.len() == 1 {
                    rows.push(format!("| {} |", vec!["---"; row.len()].join(" | ")))
                }
            }
            return Ok(rows.join("\n"));
        }
        if mode == "to-json" {
            let keys = reader.headers()?.clone();
            ensure!(
                !keys.is_empty()
                    && keys.iter().all(|s| !s.trim().is_empty())
                    && keys.iter().collect::<std::collections::HashSet<_>>().len() == keys.len(),
                "Tiêu đề cột trống hoặc trùng nhau"
            );
            let rows = reader
                .records()
                .map(|r| {
                    Ok(keys
                        .iter()
                        .zip(r?.iter())
                        .map(|(k, v)| (k.to_owned(), Value::from(v)))
                        .collect::<serde_json::Map<_, _>>())
                })
                .collect::<Result<Vec<_>>>()?;
            return Ok(serde_json::to_string_pretty(&rows)?);
        }
        for r in reader.records() {
            writer.write_record(&r?)?
        }
    }
    Ok(String::from_utf8(writer.into_inner()?)?)
}

fn picture(mode: &str, arg: &str, data: &[u8]) -> Result<(&'static str, Vec<u8>)> {
    use image::imageops::FilterType::Triangle;
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(192 << 20);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    use image::ImageDecoder;
    let orientation = decoder.orientation()?;
    let (w, h) = decoder.dimensions();
    ensure!(u64::from(w) * u64::from(h) <= 32_000_000, "Ảnh quá lớn");
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let mut ext = "png";
    let mut quality = 94;
    img = match mode {
        "jpeg" | "webp" | "png" => {
            ext = match mode {
                "jpeg" => "jpg",
                "webp" => "webp",
                _ => "png",
            };
            quality = arg.parse::<u8>()?.clamp(10, 100);
            img
        }
        "watermark" => {
            let png = STANDARD.decode(arg)?;
            let decoder = image::codecs::png::PngDecoder::new(Cursor::new(png))?;
            let (width, height) = decoder.dimensions();
            ensure!(width <= 4096 && height <= 150, "Dấu quá lớn");
            let stamp = DynamicImage::from_decoder(decoder)?;
            let (w, h) = (img.width(), img.height());
            let margin = w.min(h) / 40;
            let stamp = stamp.resize(
                (w - margin * 2).max(1),
                (w / 15).min(h - margin * 2).max(1),
                Triangle,
            );
            let mut base = img.into_rgba8();
            image::imageops::overlay(
                &mut base,
                &stamp.to_rgba8(),
                (w - margin - stamp.width()) as i64,
                (h - margin - stamp.height()) as i64,
            );
            DynamicImage::ImageRgba8(base)
        }
        "id" => {
            ext = "jpg";
            let (w, h) = match arg {
                "354x472" => (354, 472),
                "472x709" => (472, 709),
                "236x354" => (236, 354),
                _ => bail!("Sai khổ ảnh"),
            };
            let (x, y) = (img.width(), img.height());
            let (cw, ch) = ((y * w / h).min(x).max(1), (x * h / w).min(y).max(1));
            img.crop_imm((x - cw) / 2, (y - ch) / 2, cw, ch)
                .resize_exact(w, h, Triangle)
        }
        "resize" => {
            let width = if let Some(p) = arg.strip_suffix('%') {
                (img.width() as f64 * p.parse::<f64>()? / 100.).round() as u32
            } else {
                arg.parse()?
            };
            let height = (width as f64 * img.height() as f64 / img.width() as f64)
                .round()
                .max(1.) as u32;
            ensure!(
                width > 0 && width <= 16384 && height <= 16384 && width * height <= 32_000_000,
                "Kích thước không hợp lệ"
            );
            img.resize_exact(width, height, Triangle)
        }
        "favicon" => img.resize_exact(32, 32, Triangle),
        "rotate" => match arg {
            "90" => img.rotate90(),
            "180" => img.rotate180(),
            "270" => img.rotate270(),
            "flipH" => img.fliph(),
            "flipV" => img.flipv(),
            _ => bail!("Góc xoay không hợp lệ"),
        },
        "filter" if arg.starts_with("grayscale") => img.grayscale(),
        "filter" if arg.starts_with("invert") => {
            img.invert();
            img
        }
        "signature" | "filter" => {
            let mut rgba = img.into_rgba8();
            let threshold = if mode == "signature" {
                arg.parse::<u8>()?
            } else {
                0
            };
            for p in rgba.pixels_mut() {
                let [r, g, b, _] = p.0.map(f32::from);
                if mode == "signature" {
                    if r.min(g).min(b) >= threshold as f32 {
                        p[3] = 0
                    }
                } else if arg.starts_with("sepia") {
                    for (c, s) in p.0.iter_mut().zip([
                        0.393 * r + 0.769 * g + 0.189 * b,
                        0.349 * r + 0.686 * g + 0.168 * b,
                        0.272 * r + 0.534 * g + 0.131 * b,
                    ]) {
                        *c = (0.15 * (*c as f32) + 0.85 * s) as u8
                    }
                } else {
                    for c in &mut p.0[..3] {
                        *c = (((*c as f32) * 1.2 - 127.5) * 1.15 + 127.5) as u8
                    }
                }
            }
            DynamicImage::ImageRgba8(rgba)
        }
        _ => bail!("Không hỗ trợ thao tác ảnh"),
    };
    let mut bytes = Vec::new();
    match ext {
        "jpg" => {
            let mut rgb = img.to_rgb8();
            if img.color().has_alpha() {
                for (p, a) in rgb.pixels_mut().zip(img.into_rgba8().pixels()) {
                    let alpha = a[3] as u16;
                    for c in &mut p.0 {
                        *c = (((*c as u16) * alpha + 255 * (255 - alpha)) / 255) as u8
                    }
                }
            }
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
            if mode == "id" {
                enc.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(300))
            }
            enc.encode_image(&rgb)?
        }
        "webp" => {
            let rgba = img.into_rgba8();
            bytes = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height())
                .encode_simple(false, quality as f32)
                .map_err(|_| anyhow::anyhow!("Không mã hóa được WebP"))?
                .to_vec()
        }
        _ => img.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?,
    }
    Ok((ext, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_formats_and_dimensions() -> Result<()> {
        let mut input = Vec::new();
        DynamicImage::new_rgba8(20, 10).write_to(&mut Cursor::new(&mut input), ImageFormat::Png)?;
        let stamp = STANDARD.encode(&input);
        assert!(process(&[b"data-url\n\n".as_slice(), &input].concat())?
            .starts_with("data:image/png;base64,"));
        for (mode, arg, fmt, w, h) in [
            ("watermark", stamp.as_str(), ImageFormat::Png, 20, 10),
            ("jpeg", "82", ImageFormat::Jpeg, 20, 10),
            ("webp", "80", ImageFormat::WebP, 20, 10),
            ("png", "100", ImageFormat::Png, 20, 10),
            ("rotate", "90", ImageFormat::Png, 10, 20),
            ("filter", "sepia", ImageFormat::Png, 20, 10),
            ("signature", "200", ImageFormat::Png, 20, 10),
            ("resize", "50%", ImageFormat::Png, 10, 5),
            ("favicon", "", ImageFormat::Png, 32, 32),
            ("id", "354x472", ImageFormat::Jpeg, 354, 472),
        ] {
            let (_, out) = picture(mode, arg, &input)?;
            assert_eq!(image::guess_format(&out)?, fmt);
            let decoded = image::load_from_memory(&out)?;
            assert_eq!((decoded.width(), decoded.height()), (w, h));
            if mode == "jpeg" {
                assert_eq!(decoded.to_rgb8().get_pixel(0, 0).0, [255; 3])
            }
            if matches!(mode, "jpeg" | "webp" | "png") {
                input = out;
            }
        }
        assert!(picture("resize", "900000", &input).is_err());
        assert!(picture("jpeg", "90", b"invalid").is_err());
        Ok(())
    }
    #[test]
    fn quoted_csv() -> Result<()> {
        let data = b"key,value\r\n1,\"a,b\n\"\"ok\"\"\"\r\n";
        let json = table("to-json", data)?;
        let rows: Value = serde_json::from_str(&json)?;
        assert_eq!(rows[0]["value"], "a,b\n\"ok\"");
        let csv = table("from-json", json.as_bytes())?;
        assert_eq!(table("to-json", csv.as_bytes())?, json);
        let semi = table("semicolon", data)?;
        assert_eq!(
            table("to-json", table("comma", semi.as_bytes())?.as_bytes())?,
            json
        );
        assert!(table("to-json", b"x,x\n1,2").is_err());
        Ok(())
    }
    #[test]
    fn text_commands() -> Result<()> {
        assert_eq!(process(b"json\n0\n{ \"x\": 1 }")?, r#"{"x":1}"#);
        let encoded = process("base64\n\nTiếng Việt\n".as_bytes())?;
        assert_eq!(
            process(format!("decode\n\n{encoded}").as_bytes())?,
            "Tiếng Việt\n"
        );
        assert_eq!(
            process(b"SHA-256\n\nabc")?,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        Ok(())
    }
    #[test]
    fn pdf_page_and_text() -> Result<()> {
        use lopdf::{dictionary, Document, Stream};
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let font =
            doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
        let content = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 12 Tf 30 40 Td (Hello Sam) Tj ET".to_vec(),
        ));
        let page=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}},"MediaBox"=>vec![0.into(),0.into(),300.into(),300.into()],"Contents"=>content});
        doc.objects.insert(
            pages,
            dictionary! {"Type"=>"Pages","Kids"=>vec![page.into()],"Count"=>1}.into(),
        );
        let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
        doc.trailer.set("Root", root);
        doc.compress();
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes)?;
        assert!(process(&[b"pdf-info\n\n".as_slice(), &bytes].concat())?.contains("1 trang"));
        assert!(process(&[b"pdf-text\n\n".as_slice(), &bytes].concat())?.contains("Hello Sam"));
        Ok(())
    }
}

#[test]
fn quick_actions() -> Result<()> {
    assert_eq!(process(b"rot13\n\nZalo")?, "Mnyb");
    assert_eq!(
        process(b"lines\nsql-in\nO'Brien\r\nSam")?,
        "('O''Brien', 'Sam')"
    );
    assert_eq!(
        process(b"csv\nmarkdown\na,b\n1,\"x,y|z\"")?,
        "| a | b |\n| --- | --- |\n| 1 | x,y\\|z |"
    );
    assert_eq!(
        process(b"uuid\n3\n")?
            .lines()
            .filter(|s| uuid::Uuid::parse_str(s).unwrap().get_version_num() == 4)
            .count(),
        3
    );
    assert!(process(b"qr\n\nabc")?.starts_with("data:image/png;base64,iVBOR"));
    assert!(process(b"keys\n\n123").is_err());
    Ok(())
}
