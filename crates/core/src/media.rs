//! Anexos da conversa. O arquivo fica na pasta do projeto, em Anexos, e a mensagem guarda só o
//! caminho; a imagem ou o PDF é lido do disco na hora de falar com o modelo.

use crate::{err, files, mirror, Result};
use base64::Engine as _;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::io::Cursor;
use std::path::Path;

pub const DIR: &str = "Anexos";
/// Maior lado que vale a pena mandar: acima disso o custo sobe e a leitura quase não melhora.
pub const SIDE: u32 = 1568;
const MAX_BYTES: u64 = 20_000_000;
/// Imagem pequena o bastante para ir como está.
const RAW_BYTES: usize = 3_000_000;

pub struct Media {
    pub mime: &'static str,
    pub base64: String,
}

fn sniff(b: &[u8]) -> Option<&'static str> {
    Some(match b {
        _ if b.starts_with(b"%PDF-") => "application/pdf",
        _ => match image::guess_format(b).ok()? {
            image::ImageFormat::Png => "image/png",
            image::ImageFormat::Jpeg => "image/jpeg",
            image::ImageFormat::WebP => "image/webp",
            image::ImageFormat::Gif => "image/gif",
            _ => return None,
        },
    })
}

fn bytes(root: &Path, rel: &str) -> Result<Vec<u8>> {
    let p = files::resolve(root, rel)?;
    if !p.is_file() {
        return err(format!("O arquivo \"{rel}\" não existe."));
    }
    if p.metadata()?.len() > MAX_BYTES {
        return err(format!("O arquivo \"{rel}\" passa de 20 MB."));
    }
    Ok(std::fs::read(p)?)
}

/// Pelo nome, é uma imagem que o app mostra? `lower` já vem em minúsculas.
pub fn is_image(lower: &str) -> bool {
    [".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|x| lower.ends_with(x))
}

/// É imagem ou PDF que o modelo consegue ver?
pub fn is(root: &Path, rel: &str) -> bool {
    use std::io::Read;
    let mut head = [0u8; 32];
    files::resolve(root, rel)
        .and_then(|p| Ok(std::fs::File::open(p)?.read(&mut head)?))
        .is_ok_and(|n| sniff(&head[..n]).is_some())
}

/// Lê a imagem, já virada para o lado certo e reduzida, ou o PDF inteiro.
pub fn load(root: &Path, rel: &str, side: u32) -> Result<Media> {
    let b = bytes(root, rel)?;
    let Some(mime) = sniff(&b) else { return err(format!("\"{rel}\" não é uma imagem nem um PDF.")) };
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    if mime == "application/pdf" {
        return Ok(Media { mime, base64: b64(&b) });
    }
    let bad = |e: image::ImageError| crate::Error(format!("Não consegui abrir a imagem \"{rel}\": {e}"));
    let mut dec = ImageReader::new(Cursor::new(&b)).with_guessed_format()?.into_decoder().map_err(bad)?;
    let turn = dec.orientation().map_err(bad)?;
    let (w, h) = dec.dimensions();
    if w.max(h) <= side && b.len() <= RAW_BYTES && turn == image::metadata::Orientation::NoTransforms {
        return Ok(Media { mime, base64: b64(&b) });
    }
    let mut img = DynamicImage::from_decoder(dec).map_err(bad)?;
    if w.max(h) > side {
        img = img.resize(side, side, image::imageops::FilterType::Triangle);
    }
    img.apply_orientation(turn);
    let mut out = Cursor::new(vec![]);
    let mime = if img.color().has_alpha() {
        img.write_to(&mut out, image::ImageFormat::Png).map_err(bad)?;
        "image/png"
    } else {
        img.into_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)).map_err(bad)?;
        "image/jpeg"
    };
    Ok(Media { mime, base64: b64(out.get_ref()) })
}

/// Guarda um anexo sem passar por cima de outro. O mesmo arquivo mandado de novo é reaproveitado.
pub fn attach(root: &Path, name: &str, content: &[u8]) -> Result<String> {
    if content.is_empty() {
        return err(format!("O arquivo \"{name}\" está vazio."));
    }
    if content.len() as u64 > MAX_BYTES {
        return err(format!("O arquivo \"{name}\" passa de 20 MB, o máximo para anexar."));
    }
    let name = mirror::safe_name(name.rsplit(['/', '\\']).next().unwrap_or(name)).replace(['[', ']'], "-");
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 8 => (s.to_string(), e.to_string()),
        // O Android às vezes entrega o arquivo sem extensão.
        _ => {
            let e = match sniff(content) {
                Some("application/pdf") => "pdf",
                Some(m) => m.trim_start_matches("image/"),
                None if std::str::from_utf8(content).is_ok() => "txt",
                None => "bin",
            };
            (name, e.to_string())
        }
    };
    let mut n = 1;
    loop {
        let path = if n == 1 { format!("{DIR}/{stem}.{ext}") } else { format!("{DIR}/{stem} {n}.{ext}") };
        let full = files::resolve(root, &path)?;
        if !full.exists() {
            files::write_bytes(root, &path, content)?;
            return Ok(path);
        }
        if std::fs::read(&full).is_ok_and(|old| old == content) {
            return Ok(path);
        }
        n += 1;
    }
}

/// Copia um arquivo dentro do projeto, por exemplo um anexo para a pasta do app.
pub fn copy(root: &Path, from: &str, to: &str) -> Result<u64> {
    let b = bytes(root, from)?;
    if std::str::from_utf8(&b).is_ok_and(crate::keys::holds_key) {
        return err("Este arquivo guarda chaves de API, então o app não copia.");
    }
    files::write_bytes(root, to, &b)
}

/// Manda uma cópia dos anexos para outro workspace e devolve os caminhos de lá.
pub fn send(from: &Path, to: &Path, paths: &[String]) -> Result<Vec<String>> {
    paths.iter().map(|p| attach(to, p, &bytes(from, p)?)).collect()
}

/// Escreve os anexos no fim da mensagem, uma linha para cada.
pub fn mark(text: &str, paths: &[String]) -> String {
    let lines: Vec<_> = paths.iter().map(|p| format!("[Anexo: {p}]")).collect();
    [text.trim(), &lines.join("\n")].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("\n\n")
}

/// Os anexos escritos no fim de uma mensagem.
pub fn paths(text: &str) -> Vec<String> {
    let mut v: Vec<_> = text
        .trim_end()
        .lines()
        .rev()
        .map_while(|l| Some(l.strip_prefix("[Anexo: ")?.strip_suffix(']')?.to_string()))
        .collect();
    v.reverse();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anexa_reduz_e_nao_sobrescreve() {
        let t = tempfile::tempdir().unwrap();
        let mut png = Cursor::new(vec![]);
        DynamicImage::new_rgb8(3000, 1000).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let a = attach(t.path(), "1000012", &png).unwrap();
        assert_eq!(a, "Anexos/1000012.png");
        assert_eq!(attach(t.path(), "1000012", &png).unwrap(), a);
        assert_eq!(attach(t.path(), "../x/1000012.png", b"outro").unwrap(), "Anexos/1000012 2.png");
        let m = load(t.path(), &a, SIDE).unwrap();
        let b = base64::engine::general_purpose::STANDARD.decode(m.base64).unwrap();
        let i = image::load_from_memory(&b).unwrap();
        assert_eq!((m.mime, i.width(), i.height()), ("image/jpeg", 1568, 523));
        assert!(is(t.path(), &a) && !is(t.path(), "Anexos/1000012 2.png"));
        assert!(load(t.path(), "Anexos/1000012 2.png", SIDE).is_err());
        let text = mark("olha", &[a.clone(), "Anexos/b.pdf".into()]);
        assert_eq!(paths(&text), [a, "Anexos/b.pdf".into()]);
        assert!(paths("[Anexo: x]\noi").is_empty() && paths(&mark("", &["y".into()])) == ["y"]);
    }
}
