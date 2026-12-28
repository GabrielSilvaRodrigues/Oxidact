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
        let Some((pos, is_rust)) = find_special_construct(rest)? else {
            template.push_str(rest);
            break;
        };
        template.push_str(&rest[..pos]);
        let after_open = &rest[pos..];

        if is_rust {
            let body_start = &after_open[2..];
            let end = find_rust_block_end(body_start)
                .ok_or_else(|| "Bloco Rust <> sem fechamento </>".to_string())?;
            rust_blocks.push(body_start[..end].trim().to_string());
            rest = &body_start[end + 3..];
        } else {
            let tag_end = after_open
                .find('>')
                .ok_or_else(|| "Abertura <db> sem fechamento >".to_string())?;
            let open_tag = &after_open[..tag_end];
            let body_start = &after_open[tag_end + 1..];
            let end = find_db_block_end(body_start)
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

fn find_rust_block_end(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"</>") {
            return Some(index);
        }
        if bytes[index..].starts_with(b"//") {
            index = bytes[index..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |offset| index + offset + 1);
        } else if bytes[index..].starts_with(b"/*") {
            index = skip_rust_block_comment(bytes, index)?;
        } else if let Some((quote_end, hashes)) = raw_string_start(bytes, index) {
            index = skip_raw_string(bytes, quote_end, hashes)?;
        } else if bytes[index] == b'"' {
            index = skip_quoted_string(bytes, index, b'"')?;
        } else {
            index += char_length(bytes[index]);
        }
    }
    None
}

fn skip_rust_block_comment(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut index = start + 2;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"/*") {
            depth += 1;
            index += 2;
        } else if bytes[index..].starts_with(b"*/") {
            depth -= 1;
            index += 2;
            if depth == 0 {
                return Some(index);
            }
        } else {
            index += char_length(bytes[index]);
        }
    }
    None
}

fn raw_string_start(bytes: &[u8], index: usize) -> Option<(usize, usize)> {
    let mut cursor = index;
    if bytes.get(cursor) == Some(&b'b') {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'r') {
        return None;
    }
    cursor += 1;
    let hash_start = cursor;
    while bytes.get(cursor) == Some(&b'#') {
        cursor += 1;
    }
    (bytes.get(cursor) == Some(&b'"')).then_some((cursor, cursor - hash_start))
}

fn skip_raw_string(bytes: &[u8], quote: usize, hashes: usize) -> Option<usize> {
    let mut index = quote + 1;
    while index < bytes.len() {
        if bytes[index] == b'"'
            && bytes
                .get(index + 1..index + 1 + hashes)
                .is_some_and(|suffix| suffix.iter().all(|byte| *byte == b'#'))
        {
            return Some(index + 1 + hashes);
        }
        index += char_length(bytes[index]);
    }
    None
}

fn skip_quoted_string(bytes: &[u8], quote: usize, delimiter: u8) -> Option<usize> {
    let mut index = quote + 1;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        index += char_length(byte);
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == delimiter {
            return Some(index);
        }
    }
    None
}

fn char_length(first_byte: u8) -> usize {
    if first_byte < 0x80 {
        1
    } else {
        (first_byte.leading_ones() as usize).min(4)
    }
}

fn find_db_block_end(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"</db>") {
            return Some(index);
        }
        if bytes[index..].starts_with(b"--") {
            index = bytes[index..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |offset| index + offset + 1);
        } else if bytes[index..].starts_with(b"/*") {
            index = skip_rust_block_comment(bytes, index)?;
        } else if bytes[index] == b'\'' || bytes[index] == b'"' {
            index = skip_quoted_string(bytes, index, bytes[index])?;
        } else {
            index += char_length(bytes[index]);
        }
    }
    None
}

fn find_special_construct(input: &str) -> Result<Option<(usize, bool)>, String> {
    let mut offset = 0;
    while let Some(relative) = input[offset..].find('<') {
        let position = offset + relative;
        let after_open = &input[position + 1..];
        if after_open.starts_with("!--") {
            let end = after_open
                .find("-->")
                .ok_or_else(|| "Comentário HTML sem fechamento -->".to_string())?;
            offset = position + 1 + end + 3;
            continue;
        }
        if after_open.starts_with('>') {
            return Ok(Some((position, true)));
        }
        if after_open.starts_with("db")
            && after_open[2..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_whitespace() || ch == '>')
        {
            return Ok(Some((position, false)));
        }
        let end = find_tag_end(after_open)
            .map(|relative_end| position + 1 + relative_end + 1)
            .unwrap_or(position + 1);
        offset = end;
    }
    Ok(None)
}

fn scan_template_tags(template: &str) -> Result<Vec<TagUsage>, String> {
    let mut usages = Vec::new();
    let mut open_tags = Vec::new();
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
        if rest.starts_with('/') {
            let end = rest
                .find('>')
                .ok_or_else(|| "Tag HTML sem fechamento >".to_string())?;
            let close_name = rest[1..end].trim();
            if close_name.is_empty()
                || close_name
                    .bytes()
                    .any(|byte| byte.is_ascii_whitespace() || byte == b'/')
            {
                return Err(format!("Tag de fechamento inválida: </{close_name}>"));
            }
            match open_tags.pop() {
                Some(open_name) if open_name == close_name => {}
                Some(open_name) => {
                    return Err(format!(
                        "Tag </{close_name}> fecha <{open_name}> fora de ordem"
                    ))
                }
                None => return Err(format!("Tag de fechamento sem abertura: </{close_name}>")),
            }
            rest = &rest[end + 1..];
            continue;
        }
        if rest.starts_with('!') || rest.starts_with('?') {
            let end = rest
                .find('>')
                .ok_or_else(|| "Declaração HTML sem fechamento >".to_string())?;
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
        let self_closing = tag_content.trim_end().ends_with('/');
        if !self_closing && !is_void_tag(name) {
            open_tags.push(name.to_string());
        }
        usages.push(TagUsage {
            name: name.to_string(),
            attributes,
        });
        rest = &rest[end + 1..];
    }
    if let Some(name) = open_tags.pop() {
        return Err(format!("Tag <{name}> sem fechamento"));
    }
    Ok(usages)
}

fn is_void_tag(name: &str) -> bool {
    [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ]
    .contains(&name)
}

fn find_tag_end(input: &str) -> Option<usize> {
    let mut quote = None;
    let mut escaped = false;
    let mut brace_depth = 0usize;
    for (index, ch) in input.char_indices() {
        if let Some(current_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == current_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            '>' if brace_depth == 0 => return Some(index),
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
            let Some(quote_or_brace @ ('"' | '\'' | '{')) = rest.chars().next() else {
                return Err(format!(
                    "Valor do atributo {name} deve estar entre aspas ou chaves"
                ));
            };
            if quote_or_brace == '{' {
                let end = find_balanced_brace(rest)
                    .ok_or_else(|| format!("Atributo {name} sem chave de fechamento"))?;
                attrs.push((name.to_string(), Some(rest[..=end].to_string())));
                rest = &rest[end + 1..];
            } else {
                rest = &rest[quote_or_brace.len_utf8()..];
                let end = rest
                    .find(quote_or_brace)
                    .ok_or_else(|| format!("Atributo {name} sem aspas de fechamento"))?;
                attrs.push((name.to_string(), Some(rest[..end].to_string())));
                rest = &rest[end + quote_or_brace.len_utf8()..];
            }
        } else {
            attrs.push((name.to_string(), None));
        }
        if attrs[..attrs.len() - 1]
            .iter()
            .any(|(previous, _)| previous == name)
        {
            return Err(format!("Atributo duplicado: {name}"));
        }
    }
    Ok(attrs)
}

fn find_balanced_brace(input: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut escaped = false;
    for (index, ch) in input.char_indices() {
        if let Some(current_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == current_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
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
    fn ignores_rust_block_end_marker_inside_rust_strings_and_comments() {
        let input = r####"
<> let text = "</>";
   let raw = r###"also </>"###;
   /* comment </> /* nested </> */ still in comment */
   // line comment </>
   let value = 1;
</>
<main>ok</main>
"####;
        let parsed = parse_oml(input).unwrap();
        assert_eq!(parsed.rust_blocks.len(), 1);
        assert!(parsed.rust_blocks[0].contains("let value = 1;"));
        assert_eq!(parsed.template, "<main>ok</main>");
    }

    #[test]
    fn parses_db_without_attributes() {
        let parsed = parse_oml("<db>body</db>").unwrap();
        assert_eq!(parsed.db_blocks[0].body, "body");
    }

    #[test]
    fn ignores_db_end_marker_inside_quoted_sql_and_comments() {
        let parsed = parse_oml("<db lang=\"sql\">SELECT '</db>'; -- </db>\nSELECT 1</db>").unwrap();
        assert_eq!(
            parsed.db_blocks[0].body,
            "SELECT '</db>'; -- </db>\nSELECT 1"
        );
    }

    #[test]
    fn ignores_directives_inside_html_comments() {
        let parsed =
            parse_oml("<!-- <> ignored </> <db lang=\"kv\">ignored</db> --><main>ok</main>")
                .unwrap();
        assert!(parsed.rust_blocks.is_empty());
        assert!(parsed.db_blocks.is_empty());
        assert_eq!(
            parsed.template,
            "<!-- <> ignored </> <db lang=\"kv\">ignored</db> --><main>ok</main>"
        );
    }

    #[test]
    fn validates_template_nesting_and_duplicate_attributes() {
        assert!(parse_oml("<main><span></main></span>")
            .unwrap_err()
            .contains("fora de ordem"));
        assert!(parse_oml("<main class=\"one\" class=\"two\"></main>")
            .unwrap_err()
            .contains("Atributo duplicado"));
        assert!(parse_oml("<main><br></main>").is_ok());
    }

    #[test]
    fn parses_braced_attribute_values() {
        let parsed =
            parse_oml(r#"<form onsubmit={save("a > b")}><button>Save</button></form>"#).unwrap();
        assert!(parsed.tag_usages[0]
            .attributes
            .iter()
            .any(|attribute| attribute == r#"onsubmit={save("a > b")}"#));
    }
}
