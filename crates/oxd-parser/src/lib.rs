#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmlFile {
    pub rust_blocks: Vec<String>,
    pub db_blocks: Vec<DbBlock>,
    pub template: String,
    pub class_usages: Vec<String>,
    pub tag_usages: Vec<TagUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbBlock {
    pub lang: String,
    pub id: Option<String>,
    pub let_name: Option<String>,
    pub src: Option<String>,
    pub mutable: bool,
    pub attributes: Vec<String>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagUsage {
    pub name: String,
    pub attributes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OssSheet {
    pub raw_rust: String,
    pub class_map: Vec<(String, String)>,
}

pub fn parse_oml(input: &str) -> Result<OmlFile, String> {
    let mut rust_blocks = Vec::new();
    let mut db_blocks = Vec::new();
    let mut template = String::new();
    let mut rest = input;

    while !rest.is_empty() {
        let rust_pos = rest.find("<>");
        let db_pos = find_db_open(rest);
        let next = match (rust_pos, db_pos) {
            (Some(rust), Some(db)) if rust < db => Some((rust, true)),
            (Some(_), Some(db)) => Some((db, false)),
            (Some(rust), None) => Some((rust, true)),
            (None, Some(db)) => Some((db, false)),
            (None, None) => None,
        };

        let Some((pos, is_rust)) = next else {
            template.push_str(rest);
            break;
        };
        template.push_str(&rest[..pos]);
        let after_open = &rest[pos..];

        if is_rust {
            let body_start = &after_open[2..];
            let end = body_start
                .find("</>")
                .ok_or_else(|| "Bloco Rust <> sem fechamento </>".to_string())?;
            rust_blocks.push(body_start[..end].trim().to_string());
            rest = &body_start[end + 3..];
        } else {
            let tag_end = after_open
                .find('>')
                .ok_or_else(|| "Abertura <db> sem fechamento >".to_string())?;
            let open_tag = &after_open[..tag_end];
            let body_start = &after_open[tag_end + 1..];
            let end = body_start
                .find("</db>")
                .ok_or_else(|| "Bloco <db> sem fechamento </db>".to_string())?;
            let attrs = parse_attributes(open_tag.trim_start_matches("<db").trim())?;
            db_blocks.push(DbBlock {
                lang: attribute_value(&attrs, "lang").unwrap_or_default(),
                id: attribute_value(&attrs, "id"),
                let_name: attribute_value(&attrs, "let"),
                src: attribute_value(&attrs, "src"),
                mutable: attrs.iter().any(|(name, _)| name == "mutable"),
                attributes: attrs
                    .iter()
                    .map(|(name, value)| match value {
                        Some(value) => format!("{name}={value}"),
                        None => name.clone(),
                    })
                    .collect(),
                body: body_start[..end].trim().to_string(),
            });
            rest = &body_start[end + 5..];
        }
    }

    let tag_usages = scan_template_tags(&template)?;
    let mut class_usages = Vec::new();
    for tag in &tag_usages {
        if let Some(classes) = tag
            .attributes
            .iter()
            .find_map(|attr| attr.strip_prefix("class="))
        {
            for class in classes.split_whitespace() {
                if !class_usages.iter().any(|existing| existing == class) {
                    class_usages.push(class.to_string());
                }
            }
        }
    }

    Ok(OmlFile {
        rust_blocks,
        db_blocks,
        template: template.trim().to_string(),
        class_usages,
        tag_usages,
    })
}

fn find_db_open(input: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(relative) = input[offset..].find("<db") {
        let position = offset + relative;
        let after_name = position + 3;
        if input[after_name..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_whitespace() || ch == '>')
        {
            return Some(position);
        }
        offset = after_name;
    }
    None
}

fn scan_template_tags(template: &str) -> Result<Vec<TagUsage>, String> {
    let mut usages = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        if rest.starts_with("!--") {
            let end = rest
                .find("-->")
                .ok_or_else(|| "Comentário HTML sem fechamento -->".to_string())?;
            rest = &rest[end + 3..];
            continue;
        }
        if rest.starts_with('!') || rest.starts_with('?') || rest.starts_with('/') {
            let end = rest
                .find('>')
                .ok_or_else(|| "Tag HTML sem fechamento >".to_string())?;
            rest = &rest[end + 1..];
            continue;
        }

        let end = find_tag_end(rest).ok_or_else(|| "Tag HTML sem fechamento >".to_string())?;
        let tag_content = &rest[..end];
        let name_end = tag_content
            .find(char::is_whitespace)
            .unwrap_or(tag_content.len());
        let name = tag_content[..name_end].trim_end_matches('/');
        if name.is_empty() {
            return Err("Nome de tag HTML vazio".to_string());
        }
        let attr_start = tag_content[..name_end].len();
        let attributes = parse_attributes(&tag_content[attr_start..])?
            .into_iter()
            .map(|(name, value)| match value {
                Some(value) => format!("{name}={value}"),
                None => name,
            })
            .collect();
        usages.push(TagUsage {
            name: name.to_string(),
            attributes,
        });
        rest = &rest[end + 1..];
    }
    Ok(usages)
}

fn find_tag_end(input: &str) -> Option<usize> {
    let mut quote = None;
    for (index, ch) in input.char_indices() {
        match (quote, ch) {
            (Some(current), next) if current == next => quote = None,
            (None, '"' | '\'') => quote = Some(ch),
            (None, '>') => return Some(index),
            _ => {}
        }
    }
    None
}

fn parse_attributes(input: &str) -> Result<Vec<(String, Option<String>)>, String> {
    let mut attrs = Vec::new();
    let mut rest = input.trim();
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '/');
        if rest.is_empty() {
            break;
        }
        let name_end = rest
            .find(|ch: char| ch.is_whitespace() || ch == '=' || ch == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        if name.is_empty() {
            return Err(format!("Atributo inválido perto de: {rest}"));
        }
        rest = &rest[name_end..];
        rest = rest.trim_start();
        if let Some(after_equals) = rest.strip_prefix('=') {
            rest = after_equals.trim_start();
            let Some(quote @ ('"' | '\'')) = rest.chars().next() else {
                return Err(format!("Valor do atributo {name} deve estar entre aspas"));
            };
            rest = &rest[quote.len_utf8()..];
            let end = rest
                .find(quote)
                .ok_or_else(|| format!("Atributo {name} sem aspas de fechamento"))?;
            attrs.push((name.to_string(), Some(rest[..end].to_string())));
            rest = &rest[end + quote.len_utf8()..];
        } else {
            attrs.push((name.to_string(), None));
        }
    }
    Ok(attrs)
}

fn attribute_value(attrs: &[(String, Option<String>)], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|(attr_name, _)| attr_name == name)
        .and_then(|(_, value)| value.clone())
}

pub fn parse_oss(input: &str) -> OssSheet {
    let mut class_map = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if let Some(after) = trimmed.strip_prefix("pub const ") {
            if let Some(colon) = after.find(':') {
                let const_name = after[..colon].trim();
                if after[colon + 1..].trim_start().starts_with("Style") {
                    class_map.push((
                        const_name.to_lowercase().replace('_', "-"),
                        const_name.to_string(),
                    ));
                }
            }
        }
    }
    OssSheet {
        raw_rust: input.to_string(),
        class_map,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rust_db_blocks_and_template_classes() {
        let input = r#"
<> let title = "Hello"; </>
<db lang="kv" id="save" src="https://api.example.test" mutable>SET name = :name</db>
<main class="card p-4"><input bind:value="name" /></main>
"#;
        let parsed = parse_oml(input).unwrap();
        assert_eq!(parsed.rust_blocks, ["let title = \"Hello\";"]);
        assert_eq!(parsed.db_blocks[0].id.as_deref(), Some("save"));
        assert_eq!(
            parsed.db_blocks[0].src.as_deref(),
            Some("https://api.example.test")
        );
        assert!(parsed.db_blocks[0].mutable);
        assert_eq!(parsed.class_usages, ["card", "p-4"]);
        assert_eq!(parsed.tag_usages[1].name, "input");
    }

    #[test]
    fn reports_unclosed_rust_blocks() {
        assert!(parse_oml("<> let value = 1;").unwrap_err().contains("</>"));
    }

    #[test]
    fn parses_db_without_attributes() {
        let parsed = parse_oml("<db>body</db>").unwrap();
        assert_eq!(parsed.db_blocks[0].body, "body");
    }
}
