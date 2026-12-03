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

/// 插件贡献的技能来源：`dirs` 里每个目录都含一份 `SKILL.md`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSource {
    /// 技能 id 前缀，例如 `plugin__demo__`。
    pub prefix: String,
    pub dirs: Vec<std::path::PathBuf>,
}

fn skills_root(workspace: &Path) -> PathBuf {
    workspace.join(".aiide").join("skills")
}

/// 扫描 `.aiide/skills/*/SKILL.md`；按 id 排序，坏文件跳过。
pub fn discover(workspace: &Path) -> Vec<Skill> {
    discover_at(&skills_root(workspace))
}

/// 扫描一个「技能目录集合」：每个子目录一份 `SKILL.md`。
pub fn discover_at(dir: &Path) -> Vec<Skill> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut skills = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        if let Some(skill) = read_skill(&path, &id) {
            skills.push(skill);
        }
    }
    skills.sort_by(|left, right| left.id.cmp(&right.id));
    skills
}

fn read_skill(path: &Path, id: &str) -> Option<Skill> {
    if !valid_id(id) {
        return None;
    }
    let file = path.join("SKILL.md");
    let text = std::fs::read_to_string(&file).ok()?;
    let (meta, _body) = split_frontmatter(&text);
    let name = meta
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| id.to_string());
    let description = meta
        .description
        .filter(|description| !description.trim().is_empty())
        .unwrap_or_else(|| format!("技能 {id}"));
    Some(Skill {
        id: id.to_string(),
        name,
        description,
    })
}

/// 合并工作区技能与插件技能；id 冲突时工作区优先。
pub fn discover_all(workspace: &Path, sources: &[SkillSource]) -> Vec<Skill> {
    let mut skills = discover(workspace);
    let mut seen = skills
        .iter()
        .map(|skill| skill.id.clone())
        .collect::<Vec<_>>();
    for source in sources {
        for dir in &source.dirs {
            let Some(id) = dir
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
            else {
                continue;
            };
            let Some(skill) = read_skill(dir, &id) else {
                continue;
            };
            let id = format!("{}{}", source.prefix, skill.id);
            if seen.contains(&id) {
                continue;
            }
            seen.push(id.clone());
            skills.push(Skill { id, ..skill });
        }
    }
    skills.sort_by(|left, right| left.id.cmp(&right.id));
    skills
}

/// 加载一个工作区技能的正文（frontmatter 已剥离）；找不到/目录穿越返回 `None`。
pub fn load(workspace: &Path, id: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    load_dir(&skills_root(workspace).join(id))
}

/// 加载插件技能：id 必须带来源前缀，前缀之后的部分只用于匹配目录名。
pub fn load_all(workspace: &Path, sources: &[SkillSource], id: &str) -> Option<String> {
    if let Some(body) = load(workspace, id) {
        return Some(body);
    }
    for source in sources {
        let Some(skill_id) = id.strip_prefix(&source.prefix) else {
            continue;
        };
        if !valid_id(skill_id) {
            return None;
        }
        for dir in &source.dirs {
            if dir.file_name().is_some_and(|name| name == skill_id) {
                if let Some(body) = load_dir(dir) {
                    return Some(body);
                }
            }
        }
    }
    None
}

fn load_dir(dir: &Path) -> Option<String> {
    let file = dir.join("SKILL.md");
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
    fn plugin_sources_merge_and_load_with_prefix() {
        let root = workspace("plugin");
        let plugin_dir = root.join("plugin-skills/review");
        std::fs::create_dir_all(&plugin_dir).expect("插件技能目录");
        std::fs::write(
            plugin_dir.join("SKILL.md"),
            "---\nname: Plugin Review\ndescription: 插件审查\n---\n插件正文\n",
        )
        .expect("写插件技能");
        std::fs::create_dir_all(root.join(".aiide/skills/workspace")).expect("工作区技能");
        std::fs::write(
            root.join(".aiide/skills/workspace/SKILL.md"),
            "---\ndescription: 工作区技能\n---\n工作区正文\n",
        )
        .expect("写工作区技能");

        let sources = vec![SkillSource {
            prefix: "plugin__demo__".to_string(),
            dirs: vec![plugin_dir],
        }];
        let skills = discover_all(&root, &sources);
        let ids = skills
            .iter()
            .map(|skill| skill.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["plugin__demo__review", "workspace"]);
        assert_eq!(
            load_all(&root, &sources, "plugin__demo__review").as_deref(),
            Some("插件正文")
        );
        assert_eq!(
            load_all(&root, &sources, "workspace").as_deref(),
            Some("工作区正文")
        );
        assert!(load_all(&root, &sources, "plugin__demo__missing").is_none());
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
