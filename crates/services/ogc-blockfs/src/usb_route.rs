//! A format error is not evidence that the format is absent.
pub(crate) fn if_absent<T, E>(
    first: Result<Option<T>, E>,
    fallback: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    match first? {
        Some(mounted) => Ok(mounted),
        None => fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fat_fallback_only_runs_on_proven_absence() {
        assert_eq!(if_absent(Ok(Some(1)), || panic!()), Ok::<_, &str>(1));
        for error in ["corrupt", "invalid geometry", "removed"] {
            assert_eq!(if_absent(Err(error), || panic!()), Err::<u8, _>(error));
        }
        assert_eq!(if_absent(Ok(None), || Ok::<_, &str>(2)), Ok(2));
        assert_eq!(
            if_absent(Ok(None), || Err("fat error")),
            Err::<u8, _>("fat error")
        );
    }
}
