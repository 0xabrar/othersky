use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const NAME: &str = "sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01";
const DIGEST: &str = "f170013b4716e41b62b9bfd809687c207cef798ef9bc6534d524e17af9b6561a";
pub const FILES: [&str; 4] = [
    "encoder-epoch-12-avg-2-chunk-16-left-64.onnx",
    "decoder-epoch-12-avg-2-chunk-16-left-64.onnx",
    "joiner-epoch-12-avg-2-chunk-16-left-64.onnx",
    "bpe.model",
];

fn complete(dir: &Path) -> bool {
    FILES.iter().all(|file| dir.join(file).is_file())
}

pub async fn resolve(root: &Path) -> Result<PathBuf> {
    if complete(root) {
        return Ok(root.to_owned());
    }
    let dir = root.join(NAME);
    if complete(&dir) {
        return Ok(dir);
    }
    let url = format!(
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/{NAME}.tar.bz2"
    );
    let mut response = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= 32 * 1024 * 1024,
            "Oversized model"
        );
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || install(&bytes, dir)).await?
}

fn install(bytes: &[u8], dir: PathBuf) -> Result<PathBuf> {
    ensure!(
        format!("{:x}", Sha256::digest(bytes)) == DIGEST,
        "Invalid model"
    );
    let parent = dir
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid folder"))?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let mut archive = tar::Archive::new(bzip2_rs::DecoderReader::new(bytes));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if let Some(file) = FILES
            .iter()
            .find(|file| entry.path().is_ok_and(|p| p.ends_with(file)))
        {
            std::io::copy(&mut entry, &mut fs::File::create(stage.path().join(file))?)?;
        }
    }
    ensure!(complete(stage.path()), "Incomplete model");
    if let Err(error) = fs::rename(stage.path(), &dir)
        && !complete(&dir)
    {
        return Err(error.into());
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_a_bad_checksum_before_writing() -> Result<()> {
        let root = tempfile::tempdir()?;
        assert!(install(b"bad archive", root.path().join(NAME)).is_err());
        assert_eq!(root.path().read_dir()?.count(), 0);
        Ok(())
    }
    #[tokio::test]
    async fn accepts_existing_extracted_files_offline() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join(NAME);
        fs::create_dir(&dir)?;
        for file in FILES {
            fs::write(dir.join(file), [])?
        }
        assert_eq!(resolve(root.path()).await?, dir);
        assert_eq!(resolve(&dir).await?, dir);
        Ok(())
    }
}
