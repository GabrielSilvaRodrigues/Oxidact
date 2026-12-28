use oxd_parser::{parse_oss, OmlFile, OssSheet};

pub fn generate_rust(oml: &OmlFile, theme: Option<&OssSheet>) -> Result<String, String> {
    for tag in &oml.tag_usages {
        oxd_tags::validate(&tag.name, &tag.attributes)?;
    }
    for db in &oml.db_blocks {
        oxd_tags::validate("db", &db_attributes(db))?;
    }

    let defaults = parse_oss(oxd_std::DEFAULT_STYLES);
    let default_names = class_names(&defaults);
    let theme_names = theme.map(class_names).unwrap_or_default();

    for class in &oml.class_usages {
        if !default_names.contains_key(class) && !theme_names.contains_key(class) {
            return Err(format!("Classe desconhecida no .oml: \"{class}\""));
        }
    }

    let mut out = String::from("// Gerado automaticamente pelo Oxidact.\n");
    out.push_str("use oxd_core::{Color, Px, Style};\n\n");
    out.push_str("pub mod estilos_padrao {\n    use super::*;\n");
    append_indented(&mut out, oxd_std::DEFAULT_STYLES);
    out.push_str("}\n\n");

    if let Some(theme) = theme {
        out.push_str("pub mod tema {\n    use super::*;\n    use super::estilos_padrao::*;\n");
        append_indented(&mut out, &theme.raw_rust);
        out.push_str("}\n\n");
    }

    out.push_str(&format!(
        "pub const TEMPLATE: &str = {:?};\n\n",
        oml.template
    ));
    out.push_str("pub fn render() {\n");
    for block in &oml.rust_blocks {
        out.push_str("    // --- bloco <> ---\n");
        append_indented(&mut out, block);
    }
    for db in &oml.db_blocks {
        out.push_str(&format!(
            "    // <db lang={:?} id={:?} let={:?} src={:?} mutable={}>: {}\n",
            db.lang,
            db.id,
            db.let_name,
            db.src,
            db.mutable,
            db.body.replace('\n', " ")
        ));
    }
    out.push_str("\n    // Estilos resolvidos como valores Rust, sem CSS.\n");
    for (index, class) in oml.class_usages.iter().enumerate() {
        let (module, constant) = theme_names
            .get(class)
            .map(|constant| ("tema", constant))
            .or_else(|| {
                default_names
                    .get(class)
                    .map(|constant| ("estilos_padrao", constant))
            })
            .expect("classes foram validadas antes da geração");
        out.push_str(&format!(
            "    let _style_{index}: Style = {module}::{constant};\n"
        ));
    }
    out.push_str("}\n");
    Ok(out)
}

fn class_names(sheet: &OssSheet) -> std::collections::HashMap<String, String> {
    sheet.class_map.iter().cloned().collect()
}

fn db_attributes(db: &oxd_parser::DbBlock) -> Vec<String> {
    db.attributes.clone()
}

fn append_indented(output: &mut String, source: &str) {
    for line in source.lines() {
        output.push_str("    ");
        output.push_str(line);
        output.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxd_parser::parse_oml;

    #[test]
    fn default_and_theme_styles_resolve_and_theme_overrides_default() {
        let oml = parse_oml(r#"<main class="p-4 card"></main>"#).unwrap();
        let theme = parse_oss("pub const CARD: Style = Style::new().bold();");
        let generated = generate_rust(&oml, Some(&theme)).unwrap();

        assert!(generated.contains("tema::CARD"));
        assert!(generated.contains("estilos_padrao::P_4"));
    }

    #[test]
    fn rejects_unknown_classes_and_special_tag_attributes() {
        let unknown_class = parse_oml(r#"<main class="not-a-style"></main>"#).unwrap();
        assert!(generate_rust(&unknown_class, None)
            .unwrap_err()
            .contains("Classe desconhecida"));

        let invalid_attr = parse_oml(r#"<input onclick="x" />"#).unwrap();
        assert!(generate_rust(&invalid_attr, None)
            .unwrap_err()
            .contains("onclick"));
    }

    #[test]
    fn db_src_is_preserved_and_href_is_rejected() {
        let remote_db =
            parse_oml(r#"<db lang="sql" src="https://api.example.test/users">SELECT 1</db>"#)
                .unwrap();
        let generated = generate_rust(&remote_db, None).unwrap();
        assert!(generated.contains(r#"src=Some("https://api.example.test/users")"#));

        let href_db =
            parse_oml(r#"<db lang="sql" href="https://api.example.test/users">SELECT 1</db>"#)
                .unwrap();
        assert!(generate_rust(&href_db, None).unwrap_err().contains("href"));
    }
}
