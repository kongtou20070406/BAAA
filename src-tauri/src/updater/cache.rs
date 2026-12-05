use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

/// The manifest is replaced last. An interrupted download cannot publish a partial installer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Package {
    pub version: Version,
    pub signature: String,
    pub notes: Option<String>,
}

#[derive(Debug)]
pub(super) struct Cache {
    pub dir: PathBuf,
    pub current: Version,
    pub product: String,
    pub key: String,
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("更新缓存路径无效")?;
    fs::create_dir_all(dir)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

impl Cache {
    fn installer(&self, version: &Version) -> PathBuf {
        self.dir
            .join(format!("{}_{version}_x64-setup.exe", self.product))
    }

    pub fn automatic(&self) -> Result<bool> {
        match fs::read(self.dir.join("automatic.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(true),
            Err(err) => Err(err.into()),
        }
    }

    pub fn set_automatic(&self, enabled: bool) -> Result<()> {
        atomic_write(
            &self.dir.join("automatic.json"),
            &serde_json::to_vec(&enabled)?,
        )
    }

    pub fn manifest(&self) -> Result<Option<Package>> {
        match fs::read(self.dir.join("pending.json")) {
            Ok(bytes) => {
                let package: Package = serde_json::from_slice(&bytes)?;
                Ok(Some(package).filter(|p| p.version > self.current))
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn verify(&self, package: &Package, bytes: &[u8]) -> Result<()> {
        ensure!(package.version > self.current, "更新版本必须高于当前版本");
        let decode = |encoded: &str| -> Result<String> {
            Ok(String::from_utf8(STANDARD.decode(encoded.trim())?)?)
        };
        let key = PublicKey::decode(&decode(&self.key)?)?;
        let signature = Signature::decode(&decode(&package.signature)?)?;
        key.verify(bytes, &signature, false)
            .context("更新包签名无效")?;
        // Bind the cached version and installer type to Tauri's signed metadata, including offline.
        let name = format!("file:{}_{}_x64-setup.exe", self.product, package.version);
        let version = format!("version:{}", package.version);
        let fields = signature.trusted_comment().split('\t');
        ensure!(
            fields.clone().any(|f| f == name) && fields.clone().any(|f| f == version),
            "签名中的安装包或版本与更新清单不符"
        );
        Ok(())
    }

    pub fn stage(&self, package: &Package, bytes: &[u8]) -> Result<()> {
        self.verify(package, bytes)?;
        atomic_write(&self.installer(&package.version), bytes)?;
        atomic_write(
            &self.dir.join("pending.json"),
            &serde_json::to_vec(package)?,
        )?;
        self.clean(Some(&package.version));
        Ok(())
    }

    pub fn open_verified(&self, package: &Package) -> Result<(PathBuf, File)> {
        let path = self.installer(&package.version);
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ: keep this handle until the installer starts.
        }
        let mut file = options.open(&path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        self.verify(package, &bytes)?;
        Ok((path, file))
    }

    pub fn forget(&self) -> Result<()> {
        match fs::remove_file(self.dir.join("pending.json")) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
        self.clean(None);
        Ok(())
    }

    pub fn clean(&self, keep: Option<&Version>) {
        let Ok(files) = fs::read_dir(&self.dir) else {
            return;
        };
        let prefix = format!("{}_", self.product);
        for file in files.flatten() {
            let name = file.file_name();
            let version = name
                .to_str()
                .and_then(|n| n.strip_prefix(&prefix))
                .and_then(|n| n.strip_suffix("_x64-setup.exe"))
                .and_then(|n| Version::parse(n).ok());
            if let Some(version) = version
                && Some(&version) != keep
            {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A disposable test key signed these fixture bytes. No release key is involved.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IGRpc3Bvc2FibGUgdGVzdCBrZXkKUldSQ1FWZ3RkR1Z6ZE9UaElKSzhDTWo1cDJWM3JiaENLMTU1MmtXckl4Wmd4alc2TnpvWElNTzQK";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IGNhY2hlIHRlc3QKUlVSQ1FWZ3RkR1Z6ZEV5NmZSZXFBbFoweSs2Q2hnRTA2QTJvdm4yTWpKdWZaUW5iTDhJc1ZJajBwdWJCRWE0YzdhS1JtNklIc2g4dDR4WWFGYitTZklWUGlhK1VKNmc5R3dFPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxCWZpbGU6QkFYXzEuMi4zX3g2NC1zZXR1cC5leGUJdmVyc2lvbjoxLjIuMwpYVWRqSHZmV2drUGtQaTc5bnZMTHR4am9GTW9SRlNiS1kvRlVBT0dvaHBDRkRqK1RVZ2NvanBYUjVrcmZrSDl0cDY4UlhiRk0wRkV1V0xaeDRIRGVCUT09Cg==";
    const BYTES: &[u8] = b"BAX cache test";

    fn cache(dir: &Path) -> Cache {
        Cache {
            dir: dir.join("updates"),
            current: Version::new(1, 2, 2),
            product: "BAX".into(),
            key: KEY.into(),
        }
    }
    fn package() -> Package {
        Package {
            version: Version::new(1, 2, 3),
            signature: SIGNATURE.into(),
            notes: None,
        }
    }

    #[test]
    fn offline_cache_survives_restart_and_rejects_tampering() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = package();
        cache(dir.path()).stage(&p, BYTES)?;
        let reopened = cache(dir.path());
        assert_eq!(reopened.manifest()?, Some(p.clone()));
        let (path, file) = reopened.open_verified(&p)?;
        drop(file);
        fs::write(&path, b"corrupt")?;
        assert!(reopened.open_verified(&p).is_err());
        reopened.stage(&p, BYTES)?;
        assert!(reopened.open_verified(&p).is_ok());
        Ok(())
    }

    #[test]
    fn staged_installers_require_signed_version_and_current_product() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut c = cache(dir.path());
        let p = package();
        c.stage(&p, BYTES)?;
        let mut mislabeled = p.clone();
        mislabeled.version.patch += 1;
        assert!(c.stage(&mislabeled, BYTES).is_err());
        assert!(c.stage(&p, b"partial").is_err());
        assert_eq!(c.manifest()?, Some(p.clone()));
        c.product = "Other".into();
        assert!(c.open_verified(&p).is_err());
        c.current = p.version.clone();
        assert!(c.manifest()?.is_none());
        assert!(c.open_verified(&p).is_err());
        Ok(())
    }

    #[test]
    fn opting_out_survives_cache_cleanup_and_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let c = cache(dir.path());
        assert!(c.automatic()?);
        c.set_automatic(false)?;
        c.stage(&package(), BYTES)?;
        let unrelated = c.dir.join("notes.txt");
        fs::write(&unrelated, "keep")?;
        c.forget()?;
        assert!(c.manifest()?.is_none());
        assert!(unrelated.is_file());
        assert!(!c.installer(&package().version).exists());
        assert!(!cache(dir.path()).automatic()?);
        Ok(())
    }
}
