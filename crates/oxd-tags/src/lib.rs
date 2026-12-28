mod db;
mod details;
mod form;
mod input;
mod table;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKind {
    Void,
    Container,
    Directive,
}

#[derive(Debug, Clone, Copy)]
pub struct TagSpec {
    pub name: &'static str,
    pub kind: TagKind,
    pub close_tag: Option<&'static str>,
    pub allowed_attrs: &'static [&'static str],
}

pub fn lookup(name: &str) -> Option<&'static TagSpec> {
    [
        &db::SPEC,
        &details::SPEC,
        &form::SPEC,
        &input::SPEC,
        &table::SPEC,
    ]
    .into_iter()
    .find(|spec| spec.name == name)
}

pub fn validate(name: &str, attributes: &[String]) -> Result<(), String> {
    if let Some(spec) = lookup(name) {
        for attribute in attributes {
            let attribute_name = attribute
                .split_once('=')
                .map_or(attribute.as_str(), |(name, _)| name);
            if !spec.allowed_attrs.contains(&attribute_name)
                && !["class", "id", "style", "title", "aria-label", "data-testid"]
                    .contains(&attribute_name)
            {
                return Err(format!(
                    "Atributo \"{attribute_name}\" não permitido na tag <{name}>"
                ));
            }
        }
        return Ok(());
    }

    if is_html_tag_name(name) {
        Ok(())
    } else {
        Err(format!("Tag desconhecida: <{name}>"))
    }
}

fn is_html_tag_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && name.as_bytes()[0].is_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_specialized_specs_and_html_fallback() {
        assert_eq!(lookup("input").unwrap().kind, TagKind::Void);
        assert_eq!(lookup("form").unwrap().kind, TagKind::Container);
        assert!(validate("main", &[]).is_ok());
        assert!(validate("UnknownTag", &[]).is_err());
        assert!(validate("input", &["bind:value".to_string()]).is_ok());
    }
}
