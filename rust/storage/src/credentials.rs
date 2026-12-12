//! OS credential interoperability. Never persist credential values in SQLite.
use crate::DataError;
use anyhow::Result;
use douyin_domain::text::strip;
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

fn validated_secret_value<'a>(name: &str, value: &'a str) -> Result<&'a str> {
    let value = strip(value);
    if name.is_empty() || value.is_empty() {
        return Err(DataError::value("Cần tên và giá trị khóa.").into());
    }
    Ok(value)
}

pub fn save_secret(name: &str, value: &str) -> Result<()> {
    let value = validated_secret_value(name, value)?;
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
        primary.set_password(value)?;
    }
    #[cfg(not(windows))]
    keyring::Entry::new(SERVICE, name)?.set_password(value)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_validation_matches_original_before_backend_access() {
        // This calls only pure validation. No OS credential entry is constructed.
        let reference: serde_json::Value = serde_json::from_str(include_str!(
            "../../research/credentials-strip/original.json"
        ))
        .unwrap();
        assert_eq!(reference["real_credential_access"], false);
        let cases = reference["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 37);
        for case in cases {
            let actual = match validated_secret_value(
                case["name"].as_str().unwrap(),
                case["value"].as_str().unwrap(),
            ) {
                Ok(value) => serde_json::json!({"status":"ok","value":value}),
                Err(error) => {
                    let error = error.downcast_ref::<DataError>().unwrap();
                    serde_json::json!({"status":"error","kind":error.kind,"message":error.message})
                }
            };
            assert_eq!(actual, case["outcome"], "input {:?}", case["value"]);
            if actual["status"] == "error" {
                assert_eq!(case["backend_calls"], 0);
            }
        }
    }
}
