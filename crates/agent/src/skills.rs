//! P3 epic：工作区技能（`SKILL.md`）发现与加载。
//!
//! 约定：`.aiide/skills/<id>/SKILL.md`，可带简单 frontmatter：
//!
//! ```text
//! ---
//! name: review
//! description: 代码审查清单
//! ---
//! 正文……
//! ```
//!
//! 只做最小解析：不引入 YAML 依赖，frontmatter 只认 `name:` / `description:`
//! 两个标量。技能正文按需加载（`use_skill` 工具），系统提示里只放目录。

use std::path::{Path, PathBuf};

/// 技能目录上限；超过就截断正文，避免把技能变成上下文炸弹。
pub const SKILL_BODY_CAP: usize = 32 * 1024;

/// 一个已发现的技能。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
}

fn skills_root(workspace: &Path) -> PathBuf {
    workspace.join(".aiide").join("skills")
}

/// 扫描 `.aiide/skills/*/SKILL.md`；按 id 排序，坏文件跳过。
pub fn discover(workspace: &Path) -> Vec<Skill> {
    let root = skills_root(workspace);
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut skills = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        if !valid_id(&id) {
            continue;
        }
        let file = path.join("SKILL.md");
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let (meta, _body) = split_frontmatter(&text);
        let name = meta
            .name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let description = meta
            .description
            .filter(|description| !description.trim().is_empty())
            .unwrap_or_else(|| format!("技能 {id}"));
        skills.push(Skill {
            id,
            name,
            description,
        });
    }
    skills.sort_by(|left, right| left.id.cmp(&right.id));
    skills
}

/// 加载一个技能的正文（frontmatter 已剥离）；找不到/目录穿越返回 `None`。
pub fn load(workspace: &Path, id: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    let file = skills_root(workspace).join(id).join("SKILL.md");
    let text = std::fs::read_to_string(file).ok()?;
    let (_meta, body) = split_frontmatter(&text);
    let body = body.trim();
    if body.is_empty() {
        return None;
    }
    Some(body.chars().take(SKILL_BODY_CAP).collect())
}

/// 目录只允许字母/数字/`-`/`_`，避免 `../` 之类的路径穿越。
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// 把技能目录渲染成系统提示里的一小段。
pub fn render_catalog(skills: &[Skill]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut out =
        String::from("<skills>\n以下技能按需加载：调用 `use_skill` 并传 `id` 获取正文。\n");
    for skill in skills {
        out.push_str(&format!(
            "- `{}`（{}）：{}\n",
            skill.id, skill.name, skill.description
        ));
    }
    out.push_str("</skills>");
    out
}

#[derive(Default)]
struct Frontmatter {
    name: Option<String>,
    description: Option<String>,
}

/// 拆 frontmatter：只认两条 `key: value`，不做引号/多行 YAML。
fn split_frontmatter(text: &str) -> (Frontmatter, String) {
    let mut meta = Frontmatter::default();
    let trimmed = text.trim_start();
    if !trimmed.starts_with("---") {
        return (meta, text.to_string());
    }
    let rest = &trimmed[3..];
    let rest = rest.strip_prefix('\n').unwrap_or(rest);
    let Some(end) = rest.find("\n---") else {
        return (meta, text.to_string());
    };
    let header = &rest[..end];
    let body = rest[end + 4..].trim_start_matches(['\n', '\r']).to_string();
    for line in header.lines() {
        if let Some((key, value)) = line.split_once(':') {
            let value = value
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            match key.trim() {
                "name" => meta.name = Some(value),
                "description" => meta.description = Some(value),
                _ => {}
            }
        }
    }
    (meta, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ai-ide-skill-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".aiide/skills/review")).expect("目录");
        root
    }

    #[test]
    fn discovers_frontmatter_and_loads_body() {
        let root = workspace("discover");
        std::fs::write(
            root.join(".aiide/skills/review/SKILL.md"),
            "---\nname: Review\ndescription: 审查清单\n---\n先看错误处理\n",
        )
        .expect("写技能");
        let skills = discover(&root);
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].id, "review");
        assert_eq!(skills[0].name, "Review");
        assert_eq!(skills[0].description, "审查清单");
        let body = load(&root, "review").expect("加载正文");
        assert_eq!(body, "先看错误处理");
        assert!(load(&root, "../review").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_or_empty_skills_are_skipped() {
        let root = workspace("empty");
        assert!(discover(&root).is_empty());
        assert!(load(&root, "nope").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
