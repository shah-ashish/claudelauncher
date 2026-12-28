//! Microsoft Store packages.

use std::path::PathBuf;

use domain::LaunchError;

use crate::processes::hidden_command;

#[derive(Debug, Clone)]
pub struct Package {
    pub family: String,
    pub app_id: String,
    pub executable: PathBuf,
}

pub fn find(name: &str) -> Result<Package, LaunchError> {
    // The name goes into a script, so only allow what a package name can hold.
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(LaunchError(format!("Invalid package name: {name}")));
    }
    let script = format!(
        "$p=Get-AppxPackage -Name '{name}' | Select-Object -First 1; if(-not $p){{exit 3}}; \
         $m=Get-AppxPackageManifest $p; $a=@($m.Package.Applications.Application)[0]; \
         [pscustomobject]@{{family=$p.PackageFamilyName;location=$p.InstallLocation;\
         appId=$a.Id;executable=$a.Executable}}|ConvertTo-Json -Compress"
    );
    let output = hidden_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| LaunchError(format!("Could not check for {name}: {e}")))?;
    if !output.status.success() {
        return Err(LaunchError(format!(
            "{name} was not found. Install it, then try again."
        )));
    }
    parse(&output.stdout).ok_or_else(|| LaunchError(format!("Could not read {name} app details.")))
}

fn parse(json: &[u8]) -> Option<Package> {
    let value: serde_json::Value = serde_json::from_slice(json).ok()?;
    let text = |key: &str| value[key].as_str().filter(|s| !s.is_empty());
    Some(Package {
        family: text("family")?.to_owned(),
        app_id: text("appId")?.to_owned(),
        executable: PathBuf::from(text("location")?).join(text("executable")?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_details_are_read() {
        let json = br#"{"family":"Claude_abc","location":"C:\\Apps\\Claude","appId":"Claude","executable":"app\\Claude.exe"}"#;
        let package = parse(json).unwrap();
        assert_eq!(package.family, "Claude_abc");
        assert!(package.executable.ends_with("app\\Claude.exe"));
        assert!(parse(br#"{"family":"x"}"#).is_none());
    }

    #[test]
    fn names_that_could_change_the_script_are_refused() {
        for bad in ["", "a'; calc; '", "a b", "a*", "$x"] {
            assert!(find(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_package_is_an_error() {
        let error = find("No.Such.Package.Here").unwrap_err();
        assert!(error.0.contains("was not found"), "{error}");
    }
}
