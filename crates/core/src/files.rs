//! Acesso a arquivos, sempre preso à pasta do projeto.

use crate::{err, Result};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// Pasta interna com as versões anteriores dos arquivos sobrescritos.
pub(crate) const INTERNAL: &str = ".lumna";

/// Pastas que não são conteúdo do projeto.
const HIDDEN: [&str; 4] = [INTERNAL, ".git", "node_modules", "target"];

/// Resolve um caminho relativo e recusa qualquer coisa fora da raiz, inclusive por link simbólico.
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf> {
    let rel = rel.trim().replace('\\', "/");
    let rel = rel.strip_prefix("./").unwrap_or(&rel);
    if rel.is_empty() || rel.contains(':') || rel.contains('\0') {
        return err(format!("Caminho inválido: \"{rel}\". Use um caminho relativo à pasta do projeto."));
    }
    let mut clean = PathBuf::new();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            _ => return err(format!("\"{rel}\" fica fora da pasta do projeto. Acesso recusado.")),
        }
    }
    if clean.as_os_str().is_empty() {
        return err("Caminho inválido: falta o nome do arquivo.");
    }
    if clean.components().next().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(INTERNAL)) {
        return err("A pasta .lumna é interna do app.");
    }
    let root = root.canonicalize()?;
    let full = root.join(&clean);
    let mut probe = full.as_path();
    loop {
        // symlink_metadata também enxerga links quebrados, que exists() ignoraria.
        if std::fs::symlink_metadata(probe).is_ok() {
            let real = probe.canonicalize()?;
            if !real.starts_with(&root) {
                return err(format!("\"{rel}\" aponta para fora da pasta do projeto. Acesso recusado."));
            }
            break;
        }
        match probe.parent() {
            Some(p) => probe = p,
            None => return err("Caminho inválido."),
        }
    }
    Ok(full)
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct FileInfo {
    pub path: String,
    pub size: u64,
}

pub fn list(root: &Path) -> Result<Vec<FileInfo>> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !HIDDEN.contains(&name.as_str()) {
                    stack.push(e.path());
                }
            } else if ft.is_file() {
                let p = e.path();
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.push(FileInfo { path: rel, size: e.metadata().map(|m| m.len()).unwrap_or(0) });
            }
            if out.len() >= 5000 {
                break;
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Todas as pastas, inclusive as vazias.
pub fn dirs(root: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if e.file_type().is_ok_and(|t| t.is_dir()) && !HIDDEN.contains(&name.as_str()) && out.len() < 5000 {
                let p = e.path();
                out.push(p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/"));
                stack.push(p);
            }
        }
    }
    out.sort();
    out
}

pub fn make_dir(root: &Path, rel: &str) -> Result<()> {
    let p = resolve(root, rel)?;
    if p.exists() {
        return err(format!("Já existe \"{rel}\"."));
    }
    Ok(std::fs::create_dir_all(p)?)
}

/// Move ou renomeia arquivo ou pasta, sem nunca cobrir algo que já existe.
pub fn rename(root: &Path, from: &str, to: &str) -> Result<()> {
    let (a, b) = (resolve(root, from)?, resolve(root, to)?);
    if !a.exists() {
        return err(format!("\"{from}\" não existe."));
    }
    // Trocar só maiúsculas aponta para o mesmo arquivo em alguns sistemas.
    let same = b.exists() && a.canonicalize()? == b.canonicalize()?;
    if b.exists() && !same {
        return err(format!("Já existe \"{to}\"."));
    }
    if b != a && b.starts_with(&a) {
        return err("Não dá para mover uma pasta para dentro dela mesma.");
    }
    if let Some(d) = b.parent() {
        std::fs::create_dir_all(d)?;
    }
    Ok(std::fs::rename(a, b)?)
}

/// Tira da pasta e guarda em `.lumna/lixeira`.
pub fn trash(root: &Path, rel: &str) -> Result<()> {
    let p = resolve(root, rel)?;
    if !p.exists() {
        return err(format!("\"{rel}\" não existe."));
    }
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%3f").to_string();
    let name = p.file_name().unwrap_or_default().to_owned();
    let bin = root.join(INTERNAL).join("lixeira").join(stamp);
    std::fs::create_dir_all(&bin)?;
    Ok(std::fs::rename(p, bin.join(name))?)
}

pub fn read_text(root: &Path, rel: &str) -> Result<String> {
    let p = resolve(root, rel)?;
    if !p.is_file() {
        return err(format!("O arquivo \"{rel}\" não existe."));
    }
    if p.metadata()?.len() > 20_000_000 {
        return err(format!("O arquivo \"{rel}\" é grande demais para ler (mais de 20 MB)."));
    }
    let bytes = std::fs::read(&p)?;
    String::from_utf8(bytes).or_else(|_| err(format!("\"{rel}\" não é um arquivo de texto.")))
}

/// Grava, relê e confere. Só devolve Ok se o disco tem exatamente o conteúdo pedido.
pub fn write_bytes(root: &Path, rel: &str, content: &[u8]) -> Result<u64> {
    let p = resolve(root, rel)?;
    if p.is_dir() {
        return err(format!("\"{rel}\" é uma pasta."));
    }
    if p.is_file() {
        backup(root, rel, &p)?;
    }
    replace(root, rel, content)
}

/// Como `write_bytes`, sem guardar a versão anterior.
pub(crate) fn replace(root: &Path, rel: &str, content: &[u8]) -> Result<u64> {
    let p = resolve(root, rel)?;
    atomic(&p, content)?;
    if std::fs::read(&p)? != content {
        return err(format!("O arquivo \"{rel}\" foi gravado, mas a conferência falhou."));
    }
    Ok(content.len() as u64)
}

pub(crate) fn atomic(p: &Path, content: &[u8]) -> Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = p.with_file_name(format!(".lumna-tmp-{}", uuid::Uuid::now_v7()));
    let done = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(content)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, p)
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

fn backup(root: &Path, rel: &str, p: &Path) -> Result<()> {
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%3f");
    let dst = root.join(INTERNAL).join("historico").join(format!("{}.{stamp}", rel.replace('\\', "/")));
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d)?;
    }
    // fs::copy também copia permissões, o que a pasta pública do Android recusa.
    std::fs::write(dst, std::fs::read(p)?)?;
    Ok(())
}

pub fn export_zip(root: &Path, clean: bool) -> Result<Vec<u8>> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let opt = zip::write::SimpleFileOptions::default();
    let zerr = |e: zip::result::ZipError| crate::Error(format!("Erro ao criar o zip: {e}"));
    for f in list(root)?.iter().filter(|f| !clean || !(crate::mirror::is_mirror(&f.path) || f.path.starts_with(&format!("{}/", crate::media::DIR)))) {
        w.start_file(&f.path, opt).map_err(zerr)?;
        let mut buf = vec![];
        std::fs::File::open(root.join(&f.path))?.read_to_end(&mut buf)?;
        w.write_all(&buf)?;
    }
    let state = format!("{INTERNAL}/projeto.json");
    if let Some(b) = std::fs::read(root.join(&state)).ok().filter(|_| !clean) {
        w.start_file(&state, opt).map_err(zerr)?;
        w.write_all(&b)?;
    }
    Ok(w.finish().map_err(zerr)?.into_inner())
}

/// Extrai um zip exportado pelo app em uma pasta nova.
pub fn import_zip(root: &Path, zip: &[u8]) -> Result<()> {
    let zerr = |e: zip::result::ZipError| crate::Error(format!("Este arquivo não é um zip válido: {e}"));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(zerr)?;
    let mut left: u64 = 500_000_000;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(zerr)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().to_string();
        let mut buf = vec![];
        f.by_ref().take(left + 1).read_to_end(&mut buf)?;
        left = left.checked_sub(buf.len() as u64).ok_or_else(|| crate::Error("O zip passa de 500 MB.".into()))?;
        if name == format!("{INTERNAL}/projeto.json") {
            atomic(&root.join(&name), &buf)?;
        } else {
            replace(root, &name, &buf)?;
        }
    }
    Ok(())
}

/// Copia uma pasta inteira e confere cada arquivo.
pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (t, dst) = (e.file_type()?, to.join(e.file_name()));
        if t.is_dir() {
            copy_tree(&e.path(), &dst)?;
        } else if t.is_file() {
            let b = std::fs::read(e.path())?;
            std::fs::write(&dst, &b)?;
            if std::fs::read(&dst)? != b {
                return err(format!("A cópia de {} falhou.", dst.display()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prende_na_pasta() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("proj");
        std::fs::create_dir(&root).unwrap();
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:\\x", "..\\x", "", ".lumna/x", ".LUMNA/x", "."] {
            assert!(resolve(&root, bad).is_err(), "{bad}");
        }
        assert!(resolve(&root, "a/b.md").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn recusa_link_para_fora() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("proj");
        std::fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(t.path(), root.join("fuga")).unwrap();
        std::os::unix::fs::symlink(t.path().join("nao-existe"), root.join("quebrado")).unwrap();
        assert!(write_bytes(&root, "fuga/x.txt", b"x").is_err());
        assert!(write_bytes(&root, "quebrado", b"x").is_err());
        assert!(!t.path().join("x.txt").exists());
    }

    #[test]
    fn grava_guarda_versao_e_exporta() {
        let t = tempfile::tempdir().unwrap();
        write_bytes(t.path(), "cap/1.md", b"um").unwrap();
        write_bytes(t.path(), "cap/1.md", b"dois").unwrap();
        assert_eq!(read_text(t.path(), "cap/1.md").unwrap(), "dois");
        let hist: Vec<_> = std::fs::read_dir(t.path().join(".lumna/historico/cap")).unwrap().collect();
        assert_eq!(hist.len(), 1);
        assert_eq!(list(t.path()).unwrap().len(), 1);
        let z = export_zip(t.path(), false).unwrap();
        assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap().len(), 1);
    }
}
