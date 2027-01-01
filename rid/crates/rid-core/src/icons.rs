use std::path::PathBuf;
pub(crate) fn source_path(source: &str) -> Option<(PathBuf, i32)> {
    let (path, index) = source
        .rsplit_once(',')
        .and_then(|(path, index)| Some((path, index.trim().parse::<i32>().ok()?)))
        .unwrap_or((source, 0));
    let path = path.trim().trim_matches('"');
    // Some installers write `%windir%\...` into a plain string value.
    (!path.is_empty()).then(|| (PathBuf::from(crate::startup::expand_env(path)), index))
}
