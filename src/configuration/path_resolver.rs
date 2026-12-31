//! Port of `src/Configuration/PathResolver.php`.

use std::borrow::Cow;

use symfony_filesystem::Path;

use crate::error::ConfigurationError;

/// The names of the folders of a site, with their places. `%name%` stands for
/// another folder.
#[derive(Clone, Debug)]
pub struct PathResolver {
    root: String,
    paths: Vec<(Cow<'static, str>, String)>,
}

impl PathResolver {
    /// The folders of the site in `root`, with the theme `theme` and the public
    /// folder `public`.
    pub fn new(root: &str, theme: &str, public: &str) -> Result<Self, ConfigurationError> {
        let root = canonicalize(root)?;
        if Path::is_relative(root.as_bytes()) {
            return Err(ConfigurationError::invalid("Root path must be absolute."));
        }
        let mut paths: Vec<_> = default_paths(public)
            .into_iter()
            .map(|(name, path)| (Cow::Borrowed(name), path))
            .collect();
        paths.push((Cow::Borrowed("root"), root.clone()));
        paths.push((Cow::Borrowed("theme"), format!("%themes%/{theme}")));
        Ok(Self { root, paths })
    }

    /// `define()`: adds a folder, or changes its place.
    pub fn define(&mut self, name: &str, path: &str) -> Result<(), ConfigurationError> {
        if path.contains(&format!("%{name}%")) {
            return Err(ConfigurationError::invalid(
                "Paths cannot reference themselves.",
            ));
        }
        match self.paths.iter_mut().find(|(held, _)| held == name) {
            Some((_, held)) => path.clone_into(held),
            None => self
                .paths
                .push((Cow::Owned(name.to_owned()), path.to_owned())),
        }
        Ok(())
    }

    /// `raw()`: the place of a folder, as it is defined.
    pub fn raw(&self, name: &str) -> Option<&str> {
        self.paths
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, path)| path.as_str())
    }

    /// `resolve()`: the absolute path of a folder or of a path with `%name%`.
    pub fn resolve(&self, path: &str) -> Result<String, ConfigurationError> {
        self.resolve_in(path, true, &mut Vec::new())
    }

    /// `resolve()` without `$absolute`: a path without `%name%` stays relative.
    pub fn resolve_relative(&self, path: &str) -> Result<String, ConfigurationError> {
        self.resolve_in(path, false, &mut Vec::new())
    }

    /// `resolve()` with `$additional`: a path below a folder.
    pub fn resolve_below(
        &self,
        path: &str,
        additional: &[&str],
    ) -> Result<String, ConfigurationError> {
        let mut resolved = self.resolve(path)?;
        for part in additional {
            resolved.push('/');
            resolved.push_str(part);
        }
        canonicalize(&resolved)
    }

    /// `resolveAll()`: the absolute paths of all folders.
    pub fn resolve_all(&self) -> Result<Vec<(String, String)>, ConfigurationError> {
        self.paths
            .iter()
            .map(|(name, path)| Ok((name.to_string(), self.resolve(path)?)))
            .collect()
    }

    fn resolve_in<'a>(
        &'a self,
        path: &'a str,
        absolute: bool,
        resolving: &mut Vec<&'a str>,
    ) -> Result<String, ConfigurationError> {
        let path = self.raw(path).unwrap_or(path);
        // The pattern `%(.+)%`: from the first sign to the last one.
        let alias = path
            .split_once('%')
            .and_then(|(before, rest)| Some((before, rest.rsplit_once('%')?)))
            .filter(|(_, (alias, _))| !alias.is_empty());
        let mut resolved = match alias {
            None => path.to_owned(),
            Some((before, (alias, after))) => {
                if self.raw(alias).is_none() {
                    return Err(ConfigurationError::invalid(format!(
                        "Failed to resolve path. Alias %{alias}% is not defined."
                    )));
                }
                if resolving.contains(&alias) {
                    return Err(ConfigurationError::invalid(
                        "Failed to resolve path. Infinite recursion detected.",
                    ));
                }
                resolving.push(alias);
                let folder = self.resolve_in(alias, before.is_empty(), resolving)?;
                resolving.pop();
                format!("{before}{folder}{after}")
            }
        };
        if absolute && Path::is_relative(resolved.as_bytes()) {
            resolved = text(Path::make_absolute(
                resolved.as_bytes(),
                self.root.as_bytes(),
            ))?;
        }
        canonicalize(&resolved)
    }
}

fn default_paths(public: &str) -> [(&'static str, String); 12] {
    [
        ("site", ".".to_owned()),
        ("var", "%site%/var".to_owned()),
        ("cache", "%var%/cache".to_owned()),
        ("config", "%site%/config".to_owned()),
        ("database", "%var%/data".to_owned()),
        ("extensions", "%site%/extensions".to_owned()),
        ("extensions_config", "%config%/extensions".to_owned()),
        ("web", format!("%site%/{public}")),
        ("files", "%web%/files".to_owned()),
        ("themes", "%web%/theme".to_owned()),
        ("thumbs", "%web%/thumbs".to_owned()),
        ("bolt_assets", "%web%/bolt-public".to_owned()),
    ]
}

fn canonicalize(path: &str) -> Result<String, ConfigurationError> {
    text(Path::canonicalize(path.as_bytes()))
}

fn text(path: Result<Vec<u8>, symfony_filesystem::Error>) -> Result<String, ConfigurationError> {
    let path = path.map_err(|error| ConfigurationError::invalid(error.to_string()))?;
    String::from_utf8(path).map_err(|error| ConfigurationError::invalid(error.to_string()))
}
