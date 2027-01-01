use oxd_parser::{parse_oss, OmlFile, OssSheet};

pub fn generate_rust(oml: &OmlFile, theme: Option<&OssSheet>) -> Result<String, String> {
    let (default_names, theme_names) = validate_oml(oml, theme)?;
    let local_operations = local_db_operations(oml)?;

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
    out.push_str(
        "pub fn render() -> std::io::Result<std::collections::HashMap<String, String>> {\n",
    );
    out.push_str("    render_with_params(&std::collections::HashMap::new())\n}\n\n");
    out.push_str("pub fn render_with_params(__oxd_params: &std::collections::HashMap<String, String>) -> std::io::Result<std::collections::HashMap<String, String>> {\n");
    out.push_str("    render_with_options(__oxd_params, None)\n}\n\n");
    out.push_str("pub fn render_with_remote(__oxd_params: &std::collections::HashMap<String, String>, __oxd_remote: &mut dyn oxd_core::RemoteDatabase) -> std::io::Result<std::collections::HashMap<String, String>> {\n");
    out.push_str("    render_with_options(__oxd_params, Some(__oxd_remote))\n}\n\n");
    out.push_str("fn render_with_options(__oxd_params: &std::collections::HashMap<String, String>, mut __oxd_remote: Option<&mut dyn oxd_core::RemoteDatabase>) -> std::io::Result<std::collections::HashMap<String, String>> {\n");
    out.push_str("    let mut __oxd_state = __oxd_params.clone();\n");
    for block in &oml.rust_blocks {
        out.push_str("    // --- bloco <> ---\n");
        append_indented(&mut out, block);
    }
    let has_local_operations = local_operations
        .iter()
        .any(|(_, statements)| !statements.is_empty());
    if has_local_operations {
        out.push_str("    let __oxd_store = oxd_core::DocumentStore::open_default()?;\n");
    }
    let mut operation_index = 0;
    let mut remote_index = 0;
    for db in &oml.db_blocks {
        if db.src.is_some() {
            append_remote_rust(&mut out, db, remote_index);
            remote_index += 1;
        } else if let Some((_, statements)) = local_operations
            .iter()
            .find(|(operation, _)| std::ptr::eq(*operation, db))
        {
            if !statements.is_empty() {
                out.push_str("    __oxd_store.transaction(|__oxd_tx| {\n");
            }
            for statement in statements {
                statement.append_rust(&mut out, operation_index);
                operation_index += 1;
            }
            if !statements.is_empty() {
                out.push_str("        Ok(())\n    })?;\n");
            }
        }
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
    out.push_str("    Ok(__oxd_state)\n}\n");
    Ok(out)
}

pub fn generate_html(oml: &OmlFile, theme: Option<&OssSheet>) -> Result<String, String> {
    let (default_names, theme_names) = validate_oml(oml, theme)?;
    let local_operations = local_db_operations(oml)?;
    let template = bind_interpolations(&oml.template);
    let mut css = String::new();
    for class in &oml.class_usages {
        let constant = theme_names
            .get(class)
            .map(|name| theme.and_then(|sheet| const_expression(sheet, name)))
            .flatten()
            .or_else(|| {
                default_names
                    .get(class)
                    .and_then(|name| const_expression(&parse_oss(oxd_std::DEFAULT_STYLES), name))
            });
        if let Some(expression) = constant {
            let properties = style_expression_to_css(&expression, theme);
            if !properties.is_empty() {
                css.push_str(&format!(".{} {{{}}}\n", class, properties));
            }
        }
    }

    let state = initial_state(oml);
    let operations = oml
        .db_blocks
        .iter()
        .map(|db| {
            format!(
                "{{\"id\":{},\"lang\":{},\"src\":{},\"mutable\":{},\"let\":{},\"body\":{},\"statements\":[{}]}}",
                json_string(db.id.as_deref().unwrap_or("")),
                json_string(&db.lang),
                db.src
                    .as_deref()
                    .map(json_string)
                    .unwrap_or_else(|| "null".to_string()),
                db.mutable,
                db.let_name
                    .as_deref()
                    .map(json_string)
                    .unwrap_or_else(|| "null".to_string()),
                json_string(&db.body),
                local_operations
                    .iter()
                    .find(|(operation, _)| std::ptr::eq(*operation, db))
                    .map(|(_, statements)| {
                        statements
                            .iter()
                            .map(DbStatement::to_json)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    Ok(format!(
        r#"<!doctype html>
<html lang="pt-BR">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Oxidact</title>
  <style>
    :root {{ color-scheme: light dark; font-family: system-ui, sans-serif; }}
    body {{ margin: 0; padding: 2rem; }}
    input, button {{ font: inherit; padding: .6rem; }}
    {css}  </style>
</head>
<body>
{template}
<p id="oxidact-status" role="status" aria-live="polite"></p>
<script id="oxidact-data" type="application/json">{{"state":{state},"operations":[{operations}]}}</script>
<script>
{RUNTIME_SCRIPT}
</script>
</body>
</html>
"#
    ))
}

fn validate_oml(
    oml: &OmlFile,
    theme: Option<&OssSheet>,
) -> Result<
    (
        std::collections::HashMap<String, String>,
        std::collections::HashMap<String, String>,
    ),
    String,
> {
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
    Ok((default_names, theme_names))
}

fn class_names(sheet: &OssSheet) -> std::collections::HashMap<String, String> {
    sheet.class_map.iter().cloned().collect()
}

fn bind_interpolations(template: &str) -> String {
    let mut result = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        result.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            result.push_str(&rest[open..]);
            return result;
        };
        let name = after_open[..close].trim();
        if !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            && name.as_bytes()[0].is_ascii_alphabetic()
        {
            result.push_str(&format!(
                "<span data-oxd-bind=\"{}\"></span>",
                escape_html(name)
            ));
        } else {
            result.push_str(&rest[open..open + close + 2]);
        }
        rest = &after_open[close + 1..];
    }
    result.push_str(rest);
    result
}

fn initial_state(oml: &OmlFile) -> String {
    let mut entries = Vec::new();
    for block in &oml.rust_blocks {
        for line in block.lines() {
            let line = line.trim().trim_end_matches(';');
            let Some(declaration) = line
                .strip_prefix("let mut ")
                .or_else(|| line.strip_prefix("let "))
            else {
                continue;
            };
            let Some((name, value)) = declaration.split_once('=') else {
                continue;
            };
            let name = name.split(':').next().unwrap_or("").trim();
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            {
                continue;
            }
            if let Some(value) = rust_literal_to_json(value.trim()) {
                entries.push(format!("{}:{value}", json_string(name)));
            }
        }
    }
    format!("{{{}}}", entries.join(","))
}

fn rust_literal_to_json(value: &str) -> Option<String> {
    if value.starts_with('"') && value.ends_with('"') && value.len() >= 2 {
        let inner = &value[1..value.len() - 1];
        let mut unescaped = String::new();
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next()? {
                    '"' => unescaped.push('"'),
                    '\\' => unescaped.push('\\'),
                    'n' => unescaped.push('\n'),
                    'r' => unescaped.push('\r'),
                    't' => unescaped.push('\t'),
                    other => {
                        unescaped.push('\\');
                        unescaped.push(other);
                    }
                }
            } else {
                unescaped.push(ch);
            }
        }
        Some(json_string(&unescaped))
    } else if matches!(value, "true" | "false" | "null") || value.parse::<f64>().is_ok() {
        Some(value.to_string())
    } else {
        None
    }
}

fn json_string(value: &str) -> String {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '<' => output.push_str("\\u003c"),
            '>' => output.push_str("\\u003e"),
            '&' => output.push_str("\\u0026"),
            ch if ch.is_control() => output.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => output.push(ch),
        }
    }
    output.push('"');
    output
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn const_expression(sheet: &OssSheet, name: &str) -> Option<String> {
    let source = sheet.raw_rust.lines().collect::<Vec<_>>();
    let start = source.iter().position(|line| {
        line.trim_start()
            .strip_prefix("pub const ")
            .is_some_and(|rest| rest.starts_with(&format!("{name}:")))
    })?;
    let mut expression = String::new();
    for line in source.iter().skip(start) {
        if !expression.is_empty() {
            expression.push(' ');
        }
        expression.push_str(line.trim());
        if line.contains(';') {
            return expression
                .split_once('=')
                .map(|(_, expression)| expression.trim().trim_end_matches(';').trim().to_string());
        }
    }
    None
}

fn style_expression_to_css(expression: &str, theme: Option<&OssSheet>) -> String {
    style_expression_to_css_inner(expression, theme, &mut std::collections::HashSet::new())
}

fn style_expression_to_css_inner(
    expression: &str,
    theme: Option<&OssSheet>,
    resolving: &mut std::collections::HashSet<String>,
) -> String {
    let mut css = String::new();
    let trimmed = expression.trim();
    if !trimmed.starts_with("Style::new()") {
        let reference = trimmed.split('.').next().unwrap_or("").trim();
        if !reference.is_empty() && resolving.insert(reference.to_string()) {
            if let Some(base) = theme.and_then(|sheet| const_expression(sheet, reference)) {
                css.push_str(&style_expression_to_css_inner(&base, theme, resolving));
            }
            resolving.remove(reference);
        }
    }

    for (method, property, unit) in [
        ("padding", "padding", "px"),
        ("margin_top", "margin-top", "px"),
        ("radius", "border-radius", "px"),
        ("gap", "gap", "px"),
    ] {
        if let Some(argument) = method_argument(expression, method) {
            if let Some(value) = argument
                .strip_prefix("Px(")
                .and_then(|value| value.strip_suffix(')'))
            {
                css.push_str(&format!("{property}:{value}{unit};"));
            }
        }
    }
    for (method, property) in [("background", "background-color"), ("color", "color")] {
        let argument = method_argument(expression, method).or_else(|| {
            (method == "background")
                .then(|| method_argument(expression, "with_background"))
                .flatten()
        });
        if let Some(argument) = argument {
            if let Some(color) = argument.strip_prefix("Color::") {
                let color = match color.trim_end_matches(')') {
                    "Blue" => "#2563eb",
                    "Emerald" => "#10b981",
                    "White" => "#ffffff",
                    "Black" => "#000000",
                    "Gray" => "#6b7280",
                    _ => continue,
                };
                css.push_str(&format!("{property}:{color};"));
            }
        }
    }
    if expression.contains(".bold()") {
        css.push_str("font-weight:700;");
    }
    if expression.contains(".full_width()") {
        css.push_str("width:100%;");
    }
    if expression.contains(".flex()") {
        css.push_str("display:flex;");
    }
    if expression.contains(".column()") {
        css.push_str("flex-direction:column;");
    }
    css
}

fn method_argument<'a>(expression: &'a str, method: &str) -> Option<&'a str> {
    let marker = format!(".{method}(");
    let start = expression.find(&marker)? + marker.len();
    let rest = &expression[start..];
    let mut depth = 0;
    for (index, ch) in rest.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(rest[..index].trim()),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn db_attributes(db: &oxd_parser::DbBlock) -> Vec<String> {
    db.attributes.clone()
}

fn append_remote_rust(out: &mut String, db: &oxd_parser::DbBlock, index: usize) {
    let source = db.src.as_deref().unwrap_or_default();
    let operation_id = db
        .id
        .as_deref()
        .map(|value| format!("Some({value:?})"))
        .unwrap_or_else(|| "None".to_string());
    out.push_str(&format!(
        "    let __oxd_remote_{index} = __oxd_remote.as_deref_mut().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Unsupported, \"remote <db src> requires render_with_remote\"))?;\n"
    ));
    out.push_str(&format!(
        "    let mut __oxd_remote_params_{index} = std::collections::HashMap::new();\n"
    ));
    for parameter in referenced_parameters(&db.body) {
        out.push_str(&format!(
            "    let _ = __oxd_remote_params_{index}.insert({parameter:?}.to_string(), __oxd_state.get({parameter:?}).cloned().unwrap_or_default());\n"
        ));
    }
    let remote_call = format!(
        "__oxd_remote_{index}.execute({source:?}, {:?}, {operation_id}, {:?}, &__oxd_remote_params_{index})?",
        db.lang, db.body
    );
    if let Some(variable) = db.let_name.as_deref() {
        out.push_str(&format!(
            "    if let Some(__oxd_remote_result_{index}) = {remote_call} {{ __oxd_state.insert({variable:?}.to_string(), __oxd_remote_result_{index}); }}\n"
        ));
    } else {
        out.push_str(&format!("    let _ = {remote_call};\n"));
    }
}

fn referenced_parameters(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut parameters = Vec::new();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == b':'
            && (bytes[index + 1].is_ascii_alphabetic() || bytes[index + 1] == b'_')
        {
            let start = index + 1;
            index = start + 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            let parameter = &source[start..index];
            if !parameters.iter().any(|name| name == parameter) {
                parameters.push(parameter.to_string());
            }
        } else {
            index += 1;
        }
    }
    parameters
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DbStatement {
    Find {
        collection: String,
        id: DbValue,
        variable: String,
    },
    Put {
        collection: String,
        id: DbValue,
        document: DbValue,
    },
    Insert {
        collection: String,
        id: DbValue,
        document: DbValue,
    },
    Update {
        collection: String,
        id: DbValue,
        document: DbValue,
    },
    Delete {
        collection: String,
        id: DbValue,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DbValue {
    Parameter(String),
    Literal(String),
}

impl DbValue {
    fn to_json(&self) -> String {
        match self {
            Self::Parameter(name) => format!("{{\"parameter\":{}}}", json_string(name)),
            Self::Literal(value) => format!("{{\"literal\":{}}}", json_string(value)),
        }
    }

    fn rust_expression(&self) -> String {
        match self {
            Self::Parameter(name) => {
                format!("__oxd_state.get({name:?}).cloned().unwrap_or_default()")
            }
            Self::Literal(value) => format!("{value:?}.to_string()"),
        }
    }
}

impl DbStatement {
    fn to_json(&self) -> String {
        match self {
            Self::Find {
                collection,
                id,
                variable,
            } => format!(
                "{{\"op\":\"find\",\"collection\":{},\"id\":{},\"variable\":{}}}",
                json_string(collection),
                id.to_json(),
                json_string(variable)
            ),
            Self::Put {
                collection,
                id,
                document,
            } => format!(
                "{{\"op\":\"put\",\"collection\":{},\"id\":{},\"document\":{}}}",
                json_string(collection),
                id.to_json(),
                document.to_json()
            ),
            Self::Insert {
                collection,
                id,
                document,
            } => format!(
                "{{\"op\":\"insert\",\"collection\":{},\"id\":{},\"document\":{}}}",
                json_string(collection),
                id.to_json(),
                document.to_json()
            ),
            Self::Update {
                collection,
                id,
                document,
            } => format!(
                "{{\"op\":\"update\",\"collection\":{},\"id\":{},\"document\":{}}}",
                json_string(collection),
                id.to_json(),
                document.to_json()
            ),
            Self::Delete { collection, id } => format!(
                "{{\"op\":\"delete\",\"collection\":{},\"id\":{}}}",
                json_string(collection),
                id.to_json()
            ),
        }
    }

    fn append_rust(&self, out: &mut String, index: usize) {
        match self {
            Self::Find {
                collection,
                id,
                variable,
            } => {
                out.push_str(&format!(
                    "    let __oxd_id_{index} = {};\n",
                    id.rust_expression()
                ));
                out.push_str(&format!(
                    "    __oxd_state.insert({variable:?}.to_string(), __oxd_tx.get({collection:?}, &__oxd_id_{index})?.unwrap_or_default());\n"
                ));
            }
            Self::Put {
                collection,
                id,
                document,
            } => {
                out.push_str(&format!(
                    "    let __oxd_id_{index} = {};\n",
                    id.rust_expression()
                ));
                out.push_str(&format!(
                    "    let __oxd_document_{index} = {};\n",
                    document.rust_expression()
                ));
                out.push_str(&format!(
                    "    __oxd_tx.put({collection:?}, &__oxd_id_{index}, &__oxd_document_{index})?;\n"
                ));
            }
            Self::Insert {
                collection,
                id,
                document,
            } => {
                out.push_str(&format!(
                    "    let __oxd_id_{index} = {};\n",
                    id.rust_expression()
                ));
                out.push_str(&format!(
                    "    let __oxd_document_{index} = {};\n",
                    document.rust_expression()
                ));
                out.push_str(&format!(
                    "    if !__oxd_tx.insert({collection:?}, &__oxd_id_{index}, &__oxd_document_{index})? {{ return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, \"document already exists\")); }}\n"
                ));
            }
            Self::Update {
                collection,
                id,
                document,
            } => {
                out.push_str(&format!(
                    "    let __oxd_id_{index} = {};\n",
                    id.rust_expression()
                ));
                out.push_str(&format!(
                    "    let __oxd_document_{index} = {};\n",
                    document.rust_expression()
                ));
                out.push_str(&format!(
                    "    if !__oxd_tx.update({collection:?}, &__oxd_id_{index}, &__oxd_document_{index})? {{ return Err(std::io::Error::new(std::io::ErrorKind::NotFound, \"document to update was not found\")); }}\n"
                ));
            }
            Self::Delete { collection, id } => {
                out.push_str(&format!(
                    "    let __oxd_id_{index} = {};\n",
                    id.rust_expression()
                ));
                out.push_str(&format!(
                    "    __oxd_tx.delete({collection:?}, &__oxd_id_{index})?;\n"
                ));
            }
        }
    }
}

const DEFAULT_COLLECTION: &str = "default";

fn local_db_operations<'a>(
    oml: &'a OmlFile,
) -> Result<Vec<(&'a oxd_parser::DbBlock, Vec<DbStatement>)>, String> {
    let mut operations = Vec::new();
    for db in &oml.db_blocks {
        if db.src.is_some() {
            continue;
        }
        if db.body.trim().is_empty() {
            continue;
        }
        let statements = match db.lang.as_str() {
            "kv" => parse_kv_statements(db)?,
            "sql" => vec![parse_sql_statement(db)?],
            "nosql" => vec![parse_nosql_statement(db)?],
            other => {
                return Err(format!(
                    "lang de <db> não suportado: {other:?}; use kv, sql ou nosql"
                ))
            }
        };
        operations.push((db, statements));
    }
    Ok(operations)
}

fn parse_kv_statements(db: &oxd_parser::DbBlock) -> Result<Vec<DbStatement>, String> {
    let mut statements = Vec::new();
    for source in db
        .body
        .split(';')
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if let Some(source) = source.strip_prefix("SET ") {
            require_mutable(db, "SET")?;
            let (key, value) = source
                .split_once('=')
                .ok_or_else(|| format!("Operação SET inválida: {source:?}"))?;
            let key = key.trim();
            if key.is_empty() {
                return Err("A chave de SET não pode estar vazia".to_string());
            }
            if !is_rust_identifier(key) {
                return Err(format!("Chave inválida em SET: {key:?}"));
            }
            let value = parse_kv_value(value.trim())?;
            statements.push(DbStatement::Put {
                collection: DEFAULT_COLLECTION.to_string(),
                id: DbValue::Literal(key.to_string()),
                document: value,
            });
        } else if let Some(key) = source.strip_prefix("GET ") {
            let variable = binding_name(db)?;
            let key = key.trim();
            if !is_rust_identifier(key) {
                return Err(format!("Chave inválida em GET: {key:?}"));
            }
            statements.push(DbStatement::Find {
                collection: DEFAULT_COLLECTION.to_string(),
                id: DbValue::Literal(key.to_string()),
                variable,
            });
        } else {
            return Err(format!(
                "Operação KV inválida: {source:?}; use SET chave = :parametro ou GET chave"
            ));
        }
    }
    validate_read_count(db, &statements)?;
    Ok(statements)
}

fn parse_kv_value(value: &str) -> Result<DbValue, String> {
    let parameter = value
        .strip_prefix(':')
        .ok_or_else(|| format!("O valor deve ser um parâmetro :nome: {value:?}"))?;
    if !is_rust_identifier(parameter) {
        return Err(format!("Parâmetro inválido: {value:?}"));
    }
    Ok(DbValue::Parameter(parameter.to_string()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SqlToken {
    Word(String),
    Parameter(String),
    Literal(String),
    Symbol(char),
}

fn parse_sql_statement(db: &oxd_parser::DbBlock) -> Result<DbStatement, String> {
    let tokens = tokenize_sql(&db.body)?;
    let mut cursor = 0;
    let statement = if take_word(&tokens, &mut cursor, "SELECT") {
        expect_word(&tokens, &mut cursor, "document")?;
        expect_word(&tokens, &mut cursor, "FROM")?;
        let collection = take_identifier(&tokens, &mut cursor)?;
        expect_word(&tokens, &mut cursor, "WHERE")?;
        expect_word(&tokens, &mut cursor, "id")?;
        expect_symbol(&tokens, &mut cursor, '=')?;
        let id = take_db_value(&tokens, &mut cursor)?;
        DbStatement::Find {
            collection,
            id,
            variable: binding_name(db)?,
        }
    } else if take_word(&tokens, &mut cursor, "INSERT") {
        require_mutable(db, "INSERT")?;
        expect_word(&tokens, &mut cursor, "INTO")?;
        let collection = take_identifier(&tokens, &mut cursor)?;
        expect_symbol(&tokens, &mut cursor, '(')?;
        expect_word(&tokens, &mut cursor, "id")?;
        expect_symbol(&tokens, &mut cursor, ',')?;
        expect_word(&tokens, &mut cursor, "document")?;
        expect_symbol(&tokens, &mut cursor, ')')?;
        expect_word(&tokens, &mut cursor, "VALUES")?;
        expect_symbol(&tokens, &mut cursor, '(')?;
        let id = take_db_value(&tokens, &mut cursor)?;
        expect_symbol(&tokens, &mut cursor, ',')?;
        let document = take_db_value(&tokens, &mut cursor)?;
        expect_symbol(&tokens, &mut cursor, ')')?;
        DbStatement::Insert {
            collection,
            id,
            document,
        }
    } else if take_word(&tokens, &mut cursor, "UPDATE") {
        require_mutable(db, "UPDATE")?;
        let collection = take_identifier(&tokens, &mut cursor)?;
        expect_word(&tokens, &mut cursor, "SET")?;
        expect_word(&tokens, &mut cursor, "document")?;
        expect_symbol(&tokens, &mut cursor, '=')?;
        let document = take_db_value(&tokens, &mut cursor)?;
        expect_word(&tokens, &mut cursor, "WHERE")?;
        expect_word(&tokens, &mut cursor, "id")?;
        expect_symbol(&tokens, &mut cursor, '=')?;
        let id = take_db_value(&tokens, &mut cursor)?;
        DbStatement::Update {
            collection,
            id,
            document,
        }
    } else if take_word(&tokens, &mut cursor, "DELETE") {
        require_mutable(db, "DELETE")?;
        expect_word(&tokens, &mut cursor, "FROM")?;
        let collection = take_identifier(&tokens, &mut cursor)?;
        expect_word(&tokens, &mut cursor, "WHERE")?;
        expect_word(&tokens, &mut cursor, "id")?;
        expect_symbol(&tokens, &mut cursor, '=')?;
        let id = take_db_value(&tokens, &mut cursor)?;
        DbStatement::Delete { collection, id }
    } else {
        return Err(format!("Comando SQL não suportado: {:?}", db.body.trim()));
    };
    if tokens.get(cursor) == Some(&SqlToken::Symbol(';')) {
        cursor += 1;
    }
    if cursor != tokens.len() {
        return Err(format!(
            "Tokens SQL inesperados após a operação: {:?}",
            &tokens[cursor..]
        ));
    }
    validate_read_count(db, std::slice::from_ref(&statement))?;
    Ok(statement)
}

fn tokenize_sql(source: &str) -> Result<Vec<SqlToken>, String> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }
        match bytes[index] {
            b'(' | b')' | b',' | b'=' | b';' => {
                tokens.push(SqlToken::Symbol(bytes[index] as char));
                index += 1;
            }
            b'\'' => {
                index += 1;
                let mut literal = String::new();
                let mut closed = false;
                while index < bytes.len() {
                    if bytes[index] == b'\'' {
                        if bytes.get(index + 1) == Some(&b'\'') {
                            literal.push('\'');
                            index += 2;
                        } else {
                            index += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        let ch = source[index..]
                            .chars()
                            .next()
                            .ok_or_else(|| "String SQL inválida".to_string())?;
                        literal.push(ch);
                        index += ch.len_utf8();
                    }
                }
                if !closed {
                    return Err("Literal SQL sem aspas de fechamento".to_string());
                }
                tokens.push(SqlToken::Literal(literal));
            }
            b':' => {
                index += 1;
                let start = index;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                let parameter = &source[start..index];
                if !is_rust_identifier(parameter) {
                    return Err(format!("Parâmetro SQL inválido: :{parameter}"));
                }
                tokens.push(SqlToken::Parameter(parameter.to_string()));
            }
            byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                let start = index;
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                tokens.push(SqlToken::Word(source[start..index].to_string()));
            }
            _ => {
                return Err(format!(
                    "Caractere SQL não suportado perto de {:?}",
                    &source[index..]
                ))
            }
        }
    }
    Ok(tokens)
}

fn take_word(tokens: &[SqlToken], cursor: &mut usize, expected: &str) -> bool {
    if matches!(tokens.get(*cursor), Some(SqlToken::Word(word)) if word.eq_ignore_ascii_case(expected))
    {
        *cursor += 1;
        true
    } else {
        false
    }
}

fn expect_word(tokens: &[SqlToken], cursor: &mut usize, expected: &str) -> Result<(), String> {
    if take_word(tokens, cursor, expected) {
        Ok(())
    } else {
        Err(format!("Esperado {expected:?} na consulta SQL"))
    }
}

fn take_identifier(tokens: &[SqlToken], cursor: &mut usize) -> Result<String, String> {
    let Some(SqlToken::Word(name)) = tokens.get(*cursor) else {
        return Err("Esperado nome de coleção na consulta SQL".to_string());
    };
    *cursor += 1;
    Ok(name.clone())
}

fn expect_symbol(tokens: &[SqlToken], cursor: &mut usize, expected: char) -> Result<(), String> {
    if tokens.get(*cursor) == Some(&SqlToken::Symbol(expected)) {
        *cursor += 1;
        Ok(())
    } else {
        Err(format!("Esperado {expected:?} na consulta SQL"))
    }
}

fn take_db_value(tokens: &[SqlToken], cursor: &mut usize) -> Result<DbValue, String> {
    let token = tokens
        .get(*cursor)
        .ok_or_else(|| "Esperado valor ou parâmetro SQL".to_string())?;
    *cursor += 1;
    match token {
        SqlToken::Parameter(name) => Ok(DbValue::Parameter(name.clone())),
        SqlToken::Literal(value) => Ok(DbValue::Literal(value.clone())),
        _ => Err("Esperado literal entre aspas ou parâmetro :nome".to_string()),
    }
}

fn parse_nosql_statement(db: &oxd_parser::DbBlock) -> Result<DbStatement, String> {
    let fields = parse_json_fields(&db.body)?;
    let operation = json_field_string(&fields, "op")?;
    let collection = json_field_string(&fields, "collection")?;
    if collection.trim().is_empty() {
        return Err("collection NoSQL não pode estar vazia".to_string());
    }
    let allowed_fields: &[&str] = match operation.as_str() {
        "find" | "delete" => &["op", "collection", "id"],
        "insert" | "update" => &["op", "collection", "id", "document"],
        _ => return Err(format!("Operação NoSQL não suportada: {operation:?}")),
    };
    if let Some(unknown) = fields
        .keys()
        .find(|field| !allowed_fields.contains(&field.as_str()))
    {
        return Err(format!("Campo NoSQL desconhecido: {unknown}"));
    }
    let id = db_value_from_json(fields.get("id").ok_or("Campo JSON obrigatório: id")?)?;
    let statement = match operation.as_str() {
        "find" => DbStatement::Find {
            collection,
            id,
            variable: binding_name(db)?,
        },
        "insert" => {
            require_mutable(db, &operation.to_uppercase())?;
            let document = db_value_from_json(
                fields
                    .get("document")
                    .ok_or("Campo JSON obrigatório: document")?,
            )?;
            DbStatement::Insert {
                collection,
                id,
                document,
            }
        }
        "update" => {
            require_mutable(db, &operation.to_uppercase())?;
            let document = db_value_from_json(
                fields
                    .get("document")
                    .ok_or("Campo JSON obrigatório: document")?,
            )?;
            DbStatement::Update {
                collection,
                id,
                document,
            }
        }
        "delete" => {
            require_mutable(db, "DELETE")?;
            DbStatement::Delete { collection, id }
        }
        other => return Err(format!("Operação NoSQL não suportada: {other:?}")),
    };
    validate_read_count(db, std::slice::from_ref(&statement))?;
    Ok(statement)
}

fn parse_json_fields(source: &str) -> Result<std::collections::HashMap<String, String>, String> {
    let bytes = source.as_bytes();
    let mut cursor = 0;
    skip_json_whitespace(bytes, &mut cursor);
    expect_json_byte(bytes, &mut cursor, b'{')?;
    let mut fields = std::collections::HashMap::new();
    loop {
        skip_json_whitespace(bytes, &mut cursor);
        if bytes.get(cursor) == Some(&b'}') {
            cursor += 1;
            break;
        }
        let key = parse_json_string(source, &mut cursor)?;
        skip_json_whitespace(bytes, &mut cursor);
        expect_json_byte(bytes, &mut cursor, b':')?;
        skip_json_whitespace(bytes, &mut cursor);
        let start = cursor;
        cursor = find_json_value_end(source, cursor)?;
        if fields
            .insert(key.clone(), source[start..cursor].trim().to_string())
            .is_some()
        {
            return Err(format!("Campo JSON duplicado: {key}"));
        }
        skip_json_whitespace(bytes, &mut cursor);
        match bytes.get(cursor) {
            Some(b',') => {
                cursor += 1;
                skip_json_whitespace(bytes, &mut cursor);
                if bytes.get(cursor) == Some(&b'}') {
                    return Err("Vírgula final inválida em comando JSON".to_string());
                }
            }
            Some(b'}') => {
                cursor += 1;
                break;
            }
            _ => return Err("Esperado , ou } no comando NoSQL JSON".to_string()),
        }
    }
    skip_json_whitespace(bytes, &mut cursor);
    if cursor != bytes.len() {
        return Err("Conteúdo extra após o comando NoSQL JSON".to_string());
    }
    Ok(fields)
}

fn parse_json_string(source: &str, cursor: &mut usize) -> Result<String, String> {
    let bytes = source.as_bytes();
    expect_json_byte(bytes, cursor, b'"')?;
    let mut value = String::new();
    while *cursor < bytes.len() {
        match bytes[*cursor] {
            b'"' => {
                *cursor += 1;
                return Ok(value);
            }
            b'\\' => {
                *cursor += 1;
                let escaped = *bytes
                    .get(*cursor)
                    .ok_or_else(|| "Escape JSON incompleto".to_string())?;
                *cursor += 1;
                match escaped {
                    b'"' => value.push('"'),
                    b'\\' => value.push('\\'),
                    b'/' => value.push('/'),
                    b'b' => value.push('\u{0008}'),
                    b'f' => value.push('\u{000c}'),
                    b'n' => value.push('\n'),
                    b'r' => value.push('\r'),
                    b't' => value.push('\t'),
                    b'u' => value.push(parse_json_unicode_escape(bytes, cursor)?),
                    _ => return Err("Escape JSON inválido".to_string()),
                }
            }
            byte if byte < 0x20 => return Err("Controle inválido em string JSON".to_string()),
            _ => {
                let ch = source[*cursor..]
                    .chars()
                    .next()
                    .ok_or_else(|| "String JSON inválida".to_string())?;
                value.push(ch);
                *cursor += ch.len_utf8();
            }
        }
    }
    Err("String JSON sem aspas de fechamento".to_string())
}

fn parse_json_unicode_escape(bytes: &[u8], cursor: &mut usize) -> Result<char, String> {
    let end = (*cursor)
        .checked_add(4)
        .ok_or_else(|| "Escape unicode JSON inválido".to_string())?;
    let digits = bytes
        .get(*cursor..end)
        .ok_or_else(|| "Escape unicode JSON incompleto".to_string())?;
    let hex = std::str::from_utf8(digits).map_err(|_| "Escape unicode JSON inválido")?;
    let value = u16::from_str_radix(hex, 16).map_err(|_| "Escape unicode JSON inválido")?;
    *cursor = end;
    if (0xd800..=0xdbff).contains(&value) {
        if !bytes
            .get(*cursor..*cursor + 2)
            .is_some_and(|separator| separator == b"\\u")
        {
            return Err("Par surrogate unicode JSON incompleto".to_string());
        }
        *cursor += 2;
        let low_end = (*cursor)
            .checked_add(4)
            .ok_or_else(|| "Escape unicode JSON inválido".to_string())?;
        let low_digits = bytes
            .get(*cursor..low_end)
            .ok_or_else(|| "Par surrogate unicode JSON incompleto".to_string())?;
        let low_hex =
            std::str::from_utf8(low_digits).map_err(|_| "Escape unicode JSON inválido")?;
        let low = u16::from_str_radix(low_hex, 16).map_err(|_| "Escape unicode JSON inválido")?;
        if !(0xdc00..=0xdfff).contains(&low) {
            return Err("Par surrogate unicode JSON inválido".to_string());
        }
        *cursor = low_end;
        let scalar = 0x10000 + (((value - 0xd800) as u32) << 10) + (low - 0xdc00) as u32;
        return char::from_u32(scalar).ok_or_else(|| "Escape unicode JSON inválido".to_string());
    }
    if (0xdc00..=0xdfff).contains(&value) {
        return Err("Surrogate unicode JSON sem par inicial".to_string());
    }
    char::from_u32(value as u32).ok_or_else(|| "Escape unicode JSON inválido".to_string())
}

fn find_json_value_end(source: &str, start: usize) -> Result<usize, String> {
    let mut cursor = start;
    parse_json_value(source, &mut cursor, 0)?;
    Ok(cursor)
}

fn parse_json_value(source: &str, cursor: &mut usize, depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Err("Comando JSON excede a profundidade máxima".to_string());
    }
    let bytes = source.as_bytes();
    skip_json_whitespace(bytes, cursor);
    match bytes.get(*cursor) {
        Some(b'"') => {
            parse_json_string(source, cursor)?;
        }
        Some(b'{') => {
            *cursor += 1;
            skip_json_whitespace(bytes, cursor);
            if bytes.get(*cursor) == Some(&b'}') {
                *cursor += 1;
                return Ok(());
            }
            loop {
                parse_json_string(source, cursor)?;
                skip_json_whitespace(bytes, cursor);
                expect_json_byte(bytes, cursor, b':')?;
                parse_json_value(source, cursor, depth + 1)?;
                skip_json_whitespace(bytes, cursor);
                match bytes.get(*cursor) {
                    Some(b',') => {
                        *cursor += 1;
                        skip_json_whitespace(bytes, cursor);
                    }
                    Some(b'}') => {
                        *cursor += 1;
                        break;
                    }
                    _ => return Err("Esperado , ou } em objeto JSON".to_string()),
                }
            }
        }
        Some(b'[') => {
            *cursor += 1;
            skip_json_whitespace(bytes, cursor);
            if bytes.get(*cursor) == Some(&b']') {
                *cursor += 1;
                return Ok(());
            }
            loop {
                parse_json_value(source, cursor, depth + 1)?;
                skip_json_whitespace(bytes, cursor);
                match bytes.get(*cursor) {
                    Some(b',') => {
                        *cursor += 1;
                        skip_json_whitespace(bytes, cursor);
                    }
                    Some(b']') => {
                        *cursor += 1;
                        break;
                    }
                    _ => return Err("Esperado , ou ] em array JSON".to_string()),
                }
            }
        }
        Some(b't') => consume_json_literal(bytes, cursor, b"true")?,
        Some(b'f') => consume_json_literal(bytes, cursor, b"false")?,
        Some(b'n') => consume_json_literal(bytes, cursor, b"null")?,
        Some(b'-' | b'0'..=b'9') => parse_json_number(bytes, cursor)?,
        _ => return Err("Valor JSON inválido ou ausente".to_string()),
    }
    Ok(())
}

fn consume_json_literal(bytes: &[u8], cursor: &mut usize, literal: &[u8]) -> Result<(), String> {
    if bytes.get(*cursor..*cursor + literal.len()) == Some(literal) {
        *cursor += literal.len();
        Ok(())
    } else {
        Err("Literal JSON inválido".to_string())
    }
}

fn parse_json_number(bytes: &[u8], cursor: &mut usize) -> Result<(), String> {
    let start = *cursor;
    if bytes.get(*cursor) == Some(&b'-') {
        *cursor += 1;
    }
    match bytes.get(*cursor) {
        Some(b'0') => *cursor += 1,
        Some(b'1'..=b'9') => {
            *cursor += 1;
            while bytes.get(*cursor).is_some_and(u8::is_ascii_digit) {
                *cursor += 1;
            }
        }
        _ => return Err("Número JSON inválido".to_string()),
    }
    if bytes.get(*cursor) == Some(&b'.') {
        *cursor += 1;
        let fraction_start = *cursor;
        while bytes.get(*cursor).is_some_and(u8::is_ascii_digit) {
            *cursor += 1;
        }
        if fraction_start == *cursor {
            return Err("Fração JSON inválida".to_string());
        }
    }
    if matches!(bytes.get(*cursor), Some(b'e' | b'E')) {
        *cursor += 1;
        if matches!(bytes.get(*cursor), Some(b'+' | b'-')) {
            *cursor += 1;
        }
        let exponent_start = *cursor;
        while bytes.get(*cursor).is_some_and(u8::is_ascii_digit) {
            *cursor += 1;
        }
        if exponent_start == *cursor {
            return Err("Expoente JSON inválido".to_string());
        }
    }
    if *cursor == start {
        Err("Número JSON inválido".to_string())
    } else {
        Ok(())
    }
}

fn skip_json_whitespace(bytes: &[u8], cursor: &mut usize) {
    while bytes.get(*cursor).is_some_and(u8::is_ascii_whitespace) {
        *cursor += 1;
    }
}

fn expect_json_byte(bytes: &[u8], cursor: &mut usize, expected: u8) -> Result<(), String> {
    if bytes.get(*cursor) == Some(&expected) {
        *cursor += 1;
        Ok(())
    } else {
        Err(format!(
            "Esperado {:?} na sintaxe NoSQL JSON",
            expected as char
        ))
    }
}

fn json_field_string(
    fields: &std::collections::HashMap<String, String>,
    name: &str,
) -> Result<String, String> {
    let raw = fields
        .get(name)
        .ok_or_else(|| format!("Campo JSON obrigatório: {name}"))?;
    let mut cursor = 0;
    parse_json_string(raw, &mut cursor)
}

fn db_value_from_json(raw: &str) -> Result<DbValue, String> {
    if raw.starts_with('"') {
        let mut cursor = 0;
        let value = parse_json_string(raw, &mut cursor)?;
        if cursor != raw.len() {
            return Err("Conteúdo extra após string NoSQL".to_string());
        }
        Ok(parse_parameter_or_literal(value))
    } else {
        Ok(DbValue::Literal(raw.to_string()))
    }
}

fn parse_parameter_or_literal(value: String) -> DbValue {
    if let Some(parameter) = value.strip_prefix(':') {
        if is_rust_identifier(parameter) {
            return DbValue::Parameter(parameter.to_string());
        }
    }
    DbValue::Literal(value)
}

fn binding_name(db: &oxd_parser::DbBlock) -> Result<String, String> {
    let variable = db.let_name.as_deref().ok_or_else(|| {
        format!(
            "Bloco <db id={:?}> precisa de let=\"variavel\" para retornar um documento",
            db.id
        )
    })?;
    if !is_rust_identifier(variable) {
        return Err(format!("Nome inválido em let={variable:?}"));
    }
    Ok(variable.to_string())
}

fn require_mutable(db: &oxd_parser::DbBlock, operation: &str) -> Result<(), String> {
    if db.mutable {
        Ok(())
    } else {
        Err(format!(
            "Bloco <db id={:?}> precisa do atributo mutable para executar {operation}",
            db.id
        ))
    }
}

fn validate_read_count(db: &oxd_parser::DbBlock, statements: &[DbStatement]) -> Result<(), String> {
    if statements
        .iter()
        .filter(|statement| matches!(statement, DbStatement::Find { .. }))
        .count()
        > 1
    {
        Err(format!(
            "Bloco <db id={:?}> só pode conter uma leitura por causa do único atributo let",
            db.id
        ))
    } else {
        Ok(())
    }
}

fn is_rust_identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn append_indented(output: &mut String, source: &str) {
    for line in source.lines() {
        output.push_str("    ");
        output.push_str(line);
        output.push('\n');
    }
}

const RUNTIME_SCRIPT: &str = r#"
(() => {
  const config = JSON.parse(document.getElementById("oxidact-data").textContent);
  const state = { ...config.state };
  const status = document.getElementById("oxidact-status");
  const bindings = [...document.querySelectorAll("input, textarea, select")]
    .map((element) => ({ element, name: element.getAttribute("bind:value") }))
    .filter((binding) => binding.name);

  for (const { element, name } of bindings) {
    const saved = localStorage.getItem(`oxidact:${name}`);
    if (saved !== null) {
      try { state[name] = JSON.parse(saved); } catch { state[name] = saved; }
    }
    if (state[name] !== undefined) element.value = state[name];
    element.addEventListener("input", () => {
      state[name] = element.value;
      renderBindings();
    });
  }

  function storageKey(collection, id) {
    const prefix = collection === "default" ? "" : `${collection}:`;
    return `oxidact:${prefix}${id}`;
  }
  function resolveValue(value) {
    return Object.hasOwn(value, "parameter") ? (state[value.parameter] ?? "") : value.literal;
  }
  function readLocal(collection, id) {
    const saved = localStorage.getItem(storageKey(collection, id));
    if (saved === null) return "";
    try { return JSON.parse(saved); } catch { return saved; }
  }
  for (const operation of config.operations) {
    if (operation.src) continue;
    for (const statement of operation.statements) {
      if (statement.op === "find") {
        state[statement.variable] = readLocal(
          statement.collection,
          resolveValue(statement.id)
        );
      }
    }
  }

  function renderBindings() {
    for (const node of document.querySelectorAll("[data-oxd-bind]")) {
      const value = state[node.getAttribute("data-oxd-bind")];
      node.textContent = value == null ? "" : String(value);
    }
  }
  renderBindings();

  document.addEventListener("submit", async (event) => {
    const form = event.target;
    const action = form.getAttribute("onsubmit");
    if (!action) return;
    event.preventDefault();
    const operation = config.operations.find((item) => item.id === action);
    if (!operation) {
      status.textContent = `Operação Oxidact não encontrada: ${action}`;
      return;
    }

    status.textContent = "Salvando...";
    try {
      if (operation.src) {
        const params = {};
        for (const [, name] of operation.body.matchAll(/:([A-Za-z_][A-Za-z0-9_]*)/g)) {
          params[name] = state[name] ?? "";
        }
        const response = await fetch(operation.src, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: operation.id, lang: operation.lang, params })
        });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const responseText = await response.text();
        if (responseText) {
          let result;
          try { result = JSON.parse(responseText); } catch { result = responseText; }
          if (operation.let) {
            state[operation.let] =
              result && typeof result === "object" && "document" in result
                ? result.document
                : result;
          } else if (result && typeof result === "object" && !Array.isArray(result)) {
            Object.assign(state, result);
          }
        }
      } else {
        for (const statement of operation.statements) {
          if (statement.op === "find") {
            state[statement.variable] = readLocal(
              statement.collection,
              resolveValue(statement.id)
            );
          } else if (["put", "insert", "update"].includes(statement.op)) {
            if (!operation.mutable) throw new Error("A operação de gravação exige mutable");
            const id = resolveValue(statement.id);
            const document = resolveValue(statement.document);
            const key = storageKey(statement.collection, id);
            if (statement.op === "insert" && localStorage.getItem(key) !== null) {
              throw new Error("O documento já existe");
            }
            if (statement.op === "update" && localStorage.getItem(key) === null) {
              throw new Error("O documento a atualizar não foi encontrado");
            }
            localStorage.setItem(
              key,
              JSON.stringify(document)
            );
          } else if (statement.op === "delete") {
            if (!operation.mutable) throw new Error("A operação DELETE exige mutable");
            localStorage.removeItem(
              storageKey(statement.collection, resolveValue(statement.id))
            );
          } else {
            throw new Error(`Operação local desconhecida: ${statement.op}`);
          }
        }
      }
      renderBindings();
      status.textContent = "Salvo.";
    } catch (error) {
      status.textContent = `Falha ao salvar: ${error.message}`;
    }
  });
})();
"#;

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
    fn remote_db_uses_the_injected_rust_adapter_and_href_is_rejected() {
        let remote_db =
            parse_oml(r#"<db lang="sql" id="lookup" let="user" src="https://api.example.test/users">SELECT document FROM users WHERE id = :id</db>"#).unwrap();
        let generated_html = generate_html(&remote_db, None).unwrap();
        assert!(generated_html.contains("https://api.example.test/users"));
        assert!(generated_html
            .contains(r#"JSON.stringify({ id: operation.id, lang: operation.lang, params })"#));
        assert!(generated_html.contains(r#""lang":"sql""#));
        let generated_rust = generate_rust(&remote_db, None).unwrap();
        assert!(generated_rust.contains("pub fn render_with_remote"));
        assert!(generated_rust.contains(
            r#"execute("https://api.example.test/users", "sql", Some("lookup"), "SELECT document FROM users WHERE id = :id""#
        ));
        assert!(generated_rust.contains(r#"__oxd_state.get("id").cloned().unwrap_or_default()"#));
        assert!(generated_rust.contains(r#"__oxd_state.insert("user".to_string()"#));

        let href_db =
            parse_oml(r#"<db lang="sql" href="https://api.example.test/users">SELECT 1</db>"#)
                .unwrap();
        assert!(generate_rust(&href_db, None).unwrap_err().contains("href"));
    }

    #[test]
    fn generated_rust_executes_local_set_through_core_store() {
        let oml = parse_oml(
            r#"
<> let nome = "Mundo"; </>
<db lang="kv" id="salvar" mutable>SET nome = :nome</db>
"#,
        )
        .unwrap();
        let generated = generate_rust(&oml, None).unwrap();

        assert!(generated.contains("oxd_core::DocumentStore::open_default()?"));
        assert!(generated.contains("__oxd_store.transaction(|__oxd_tx| {"));
        assert!(generated.contains("__oxd_tx.put(\"default\", &__oxd_id_0, &__oxd_document_0)?;"));
    }

    #[test]
    fn declared_database_languages_share_the_same_local_backend() {
        let fixtures = [
            (
                "kv",
                "default",
                "put",
                r#"<db lang="kv" id="load" let="name">GET name</db>
<db lang="kv" id="save" mutable>SET name = :name</db>"#,
            ),
            (
                "sql",
                "users",
                "insert",
                r#"<db lang="sql" id="load" let="name">SELECT document FROM users WHERE id = :id</db>
<db lang="sql" id="save" mutable>INSERT INTO users (id, document) VALUES (:id, :name)</db>"#,
            ),
            (
                "nosql",
                "users",
                "insert",
                r#"<db lang="nosql" id="load" let="name">{"op":"find","collection":"users","id":":id"}</db>
<db lang="nosql" id="save" mutable>{"op":"insert","collection":"users","id":":id","document":":name"}</db>"#,
            ),
        ];
        for (language, collection, write_method, source) in fixtures {
            let oml = parse_oml(&source).unwrap();
            let generated_rust = generate_rust(&oml, None).unwrap();
            let generated_html = generate_html(&oml, None).unwrap();

            assert!(generated_rust.contains("oxd_core::DocumentStore::open_default()?"));
            assert!(generated_rust.contains(&format!("__oxd_tx.get({collection:?}, &__oxd_id_0)?")));
            assert!(generated_rust.contains(&format!(
                "__oxd_tx.{write_method}({collection:?}, &__oxd_id_1"
            )));
            assert!(generated_html.contains(&format!(r#""lang":"{language}""#)));
        }
    }

    #[test]
    fn sql_and_nosql_crud_normalize_to_document_operations() {
        let sql = parse_oml(
            r#"
<db lang="sql" id="find" let="doc">SELECT document FROM users WHERE id = :id</db>
<db lang="sql" id="insert" mutable>INSERT INTO users (id, document) VALUES (:id, :doc)</db>
<db lang="sql" id="update" mutable>UPDATE users SET document = :doc WHERE id = :id</db>
<db lang="sql" id="delete" mutable>DELETE FROM users WHERE id = :id</db>
"#,
        )
        .unwrap();
        let generated = generate_html(&sql, None).unwrap();
        for operation in ["find", "insert", "update", "delete"] {
            assert!(generated.contains(&format!(r#""op":"{operation}""#)));
        }
        assert!(generated.contains(r#""collection":"users""#));
        assert!(generated.contains("O documento a atualizar não foi encontrado"));

        let generated_rust = generate_rust(&sql, None).unwrap();
        assert!(generated_rust.contains("document to update was not found"));

        let nosql = parse_oml(
            r#"<db lang="nosql" id="find" let="doc">{"op":"find","collection":"users","id":":id"}</db>
<db lang="nosql" id="write" mutable>{"op":"update","collection":"users","id":":id","document":{"name":"Nia"}}</db>"#,
        )
        .unwrap();
        let generated = generate_html(&nosql, None).unwrap();
        assert!(generated.contains(r#""op":"find""#));
        assert!(generated.contains(r#""op":"update""#));
        assert!(generated.contains(r#"{\"name\":\"Nia\"}"#));
    }

    #[test]
    fn sql_and_nosql_parsers_reject_invalid_commands() {
        let invalid_sql =
            parse_oml(r#"<db lang="sql">SELECT * FROM users WHERE id = :id</db>"#).unwrap();
        assert!(generate_html(&invalid_sql, None)
            .unwrap_err()
            .contains("SQL"));

        let invalid_json =
            parse_oml(r#"<db lang="nosql">{"op":"find","collection":"users","id":}</db>"#).unwrap();
        assert!(generate_html(&invalid_json, None)
            .unwrap_err()
            .contains("JSON"));

        let unicode_json = parse_oml(
            r#"<db lang="nosql" let="doc">{"op":"find","collection":"users","id":"rocket-\uD83D\uDE80"}</db>"#,
        )
        .unwrap();
        assert!(generate_html(&unicode_json, None)
            .unwrap()
            .contains("rocket-🚀"));
    }

    #[test]
    fn local_find_returns_a_binding_in_rust_and_initializes_web_state() {
        let oml = parse_oml(
            r#"
<db lang="kv" id="carregar" let="nome">GET nome</db>
<main><p>{nome}</p></main>
"#,
        )
        .unwrap();
        let rust = generate_rust(&oml, None).unwrap();
        let html = generate_html(&oml, None).unwrap();

        assert!(rust.contains(
            "__oxd_state.insert(\"nome\".to_string(), __oxd_tx.get(\"default\", &__oxd_id_0)?.unwrap_or_default());"
        ));
        assert!(html.contains(r#"{"op":"find","collection":"default""#));
        assert!(html.contains("state[statement.variable] = readLocal("));
    }

    #[test]
    fn local_find_requires_a_let_binding() {
        let oml = parse_oml(r#"<db lang="kv" id="carregar">GET nome</db>"#).unwrap();
        assert!(generate_html(&oml, None)
            .unwrap_err()
            .contains("let=\"variavel\""));
    }

    #[test]
    fn rejects_unsupported_legacy_kv_operations() {
        let oml = parse_oml(r#"<db lang="kv" id="remover" mutable>DELETE nome</db>"#).unwrap();
        assert!(generate_rust(&oml, None)
            .unwrap_err()
            .contains("Operação KV inválida"));
    }

    #[test]
    fn local_set_requires_mutable_flag() {
        let oml = parse_oml(r#"<db lang="kv" id="salvar">SET nome = :nome</db>"#).unwrap();
        assert!(generate_rust(&oml, None)
            .unwrap_err()
            .contains("atributo mutable"));
    }

    #[test]
    fn generated_html_has_bindings_local_storage_and_remote_post_runtime() {
        let source = r#"
<> let nome = "Mundo"; </>
<db lang="kv" id="salvar" mutable>SET nome = :nome</db>
<main class="p-4 cartao"><form onsubmit="salvar"><input bind:value="nome" /><button type="submit">{nome}</button></form></main>
"#;
        let oml = parse_oml(source).unwrap();
        let theme = parse_oss(
            "pub const CARTAO: Style = Style::new().padding(Px(16)).flex().column().gap(Px(8));",
        );
        let html = generate_html(&oml, Some(&theme)).unwrap();

        assert!(html.contains("data-oxd-bind=\"nome\""));
        assert!(html.contains("localStorage.setItem"));
        assert!(html.contains(r#"method: "POST""#));
        assert!(html.contains(r#""mutable":true"#));
        assert!(html.contains(r#""nome":"Mundo""#));
        assert!(html.contains(".p-4 {padding:16px;}"));
        assert!(html.contains(".cartao {padding:16px;gap:8px;display:flex;flex-direction:column;}"));
    }
}
