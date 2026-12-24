//! 稳定 slug 生成（dev-design §4.2）：首次创建时由 name 生成，之后冻结不随 name 重命名。

/// name → slug：小写化、非字母数字替换为 `-`、合并连续 `-`、去首尾 `-`
pub fn slugify(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "provider".to_string()
    } else {
        trimmed
    }
}

/// 生成不冲突的 slug：冲突时依次追加 `-2`、`-3`…
/// `exists` 由调用方提供（检查 `<slug>.yaml` 是否已存在），便于单测。
pub fn unique_slug(name: &str, exists: &dyn Fn(&str) -> bool) -> String {
    let base = slugify(name);
    if !exists(&base) {
        return base;
    }
    for n in 2.. {
        let candidate = format!("{base}-{n}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn slugify_小写与替换() {
        assert_eq!(slugify("OpenAI Images"), "openai-images");
        assert_eq!(slugify("  My__API!! "), "my-api");
        assert_eq!(slugify("中文名称"), "provider");
    }

    #[test]
    fn unique_slug_冲突时追加序号() {
        let taken: HashSet<String> = ["openai-images", "openai-images-2"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let slug = unique_slug("OpenAI Images", &|s| taken.contains(s));
        assert_eq!(slug, "openai-images-3");
    }

    #[test]
    fn unique_slug_无冲突直接使用() {
        let slug = unique_slug("My API", &|_| false);
        assert_eq!(slug, "my-api");
    }
}
