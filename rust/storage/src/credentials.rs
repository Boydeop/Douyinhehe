//! OS credential interoperability. Never persist credential values in SQLite.
use crate::DataError;
use anyhow::Result;
pub const SERVICE: &str = "DouyinhehePro";

#[cfg(windows)]
fn entry(target: &str, name: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new_with_target(target, SERVICE, name)?)
}

#[cfg(windows)]
fn read_compatible(target: &str, name: &str) -> Result<Option<String>> {
    let credential = entry(target, name)?;
    match credential.get_attributes() {
        Ok(attributes)
            if attributes
                .get("username")
                .is_some_and(|username| username == name) =>
        {
            match credential.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(error.into()),
            }
        }
        Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn get_secret(name: &str) -> Result<String> {
    #[cfg(windows)]
    {
        if let Some(value) = read_compatible(SERVICE, name)? {
            return Ok(value);
        }
        Ok(read_compatible(&format!("{name}@{SERVICE}"), name)?.unwrap_or_default())
    }
    #[cfg(not(windows))]
    {
        match keyring::Entry::new(SERVICE, name)?.get_password() {
            Ok(value) => Ok(value),
            Err(keyring::Error::NoEntry) => Ok(String::new()),
            Err(error) => Err(error.into()),
        }
    }
}

pub fn save_secret(name: &str, value: &str) -> Result<()> {
    if name.is_empty() || value.trim().is_empty() {
        return Err(DataError::value("Cần tên và giá trị khóa.").into());
    }
    #[cfg(windows)]
    {
        let primary = entry(SERVICE, name)?;
        match primary.get_attributes() {
            Ok(attributes) => {
                if let Some(existing_user) = attributes
                    .get("username")
                    .filter(|user| user.as_str() != name)
                {
                    let existing = primary.get_password()?;
                    entry(&format!("{existing_user}@{SERVICE}"), existing_user)?
                        .set_password(&existing)?;
                }
            }
            Err(keyring::Error::NoEntry) => {}
            Err(error) => return Err(error.into()),
        }
        primary.set_password(value.trim())?;
    }
    #[cfg(not(windows))]
    keyring::Entry::new(SERVICE, name)?.set_password(value.trim())?;
    Ok(())
}

pub fn delete_secret(name: &str) -> Result<()> {
    #[cfg(windows)]
    for target in [SERVICE.to_owned(), format!("{name}@{SERVICE}")] {
        if read_compatible(&target, name)?.is_some() {
            match entry(&target, name)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    #[cfg(not(windows))]
    match keyring::Entry::new(SERVICE, name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}
