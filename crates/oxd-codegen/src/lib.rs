use oxd_parser::{parse_oss, OmlFile, OssSheet};

pub fn generate_rust(oml: &OmlFile, theme: Option<&OssSheet>) -> Result<String, String> {
    let (default_names, theme_names) = validate_oml(oml, theme)?;
    validate_native_db_support(oml)?;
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
    out.push_str("    let mut __oxd_state = std::collections::HashMap::new();\n");
    for block in &oml.rust_blocks {
        out.push_str("    // --- bloco <> ---\n");
        append_indented(&mut out, block);
    }
    if local_operations
        .iter()
        .any(|(_, statements)| !statements.is_empty())
    {
        out.push_str("    let mut __oxd_store = oxd_core::KvStore::open_default()?;\n");
        let mut write_index = 0;
        for (_, statements) in &local_operations {
            for statement in statements {
                match statement {
                    DbStatement::Set { key, parameter } => {
                        out.push_str(&format!(
                            "    let __oxd_value_{write_index} = __oxd_state.get({parameter:?}).cloned().unwrap_or_else(|| format!(\"{{}}\", {parameter}));\n"
                        ));
                        out.push_str(&format!(
                            "    __oxd_store.set({key:?}, &__oxd_value_{write_index})?;\n"
                        ));
                        out.push_str(&format!(
                            "    __oxd_state.insert({key:?}.to_string(), __oxd_value_{write_index});\n"
                        ));
                        write_index += 1;
                    }
                    DbStatement::Get { key, variable } => {
                        out.push_str(&format!(
                            "    __oxd_state.insert({variable:?}.to_string(), __oxd_store.get({key:?})?.unwrap_or_default());\n"
                        ));
                    }
                }
            }
        }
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

fn validate_native_db_support(oml: &OmlFile) -> Result<(), String> {
    if oml.db_blocks.iter().any(|db| db.src.is_some()) {
        return Err(
            "O código Rust gerado não executa <db src>; fontes remotas estão disponíveis apenas no runtime Web"
                .to_string(),
        );
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DbStatement {
    Set { key: String, parameter: String },
    Get { key: String, variable: String },
}

impl DbStatement {
    fn to_json(&self) -> String {
        match self {
            Self::Set { key, parameter } => format!(
                "{{\"op\":\"set\",\"key\":{},\"parameter\":{}}}",
                json_string(key),
                json_string(parameter)
            ),
            Self::Get { key, variable } => format!(
                "{{\"op\":\"get\",\"key\":{},\"variable\":{}}}",
                json_string(key),
                json_string(variable)
            ),
        }
    }
}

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
        let mut statements = Vec::new();
        let mut get_count = 0;
        for statement in db
            .body
            .split(';')
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            if let Some(statement) = statement.strip_prefix("SET ") {
                if !db.mutable {
                    return Err(format!(
                        "Bloco <db id={:?}> precisa do atributo mutable para executar SET",
                        db.id
                    ));
                }
                let (key, parameter) = statement
                    .split_once('=')
                    .ok_or_else(|| format!("Operação SET inválida: {statement:?}"))?;
                let key = key.trim();
                let parameter = parameter.trim().strip_prefix(':').ok_or_else(|| {
                    format!("O valor de SET deve ser um parâmetro :nome: {statement:?}")
                })?;
                if !is_rust_identifier(key) || !is_rust_identifier(parameter) {
                    return Err(format!(
                        "Identificador inválido na operação SET: {statement:?}"
                    ));
                }
                statements.push(DbStatement::Set {
                    key: key.to_string(),
                    parameter: parameter.to_string(),
                });
            } else if let Some(key) = statement.strip_prefix("GET ") {
                let key = key.trim();
                if !is_rust_identifier(key) {
                    return Err(format!(
                        "Identificador inválido na operação GET: {statement:?}"
                    ));
                }
                let variable = db.let_name.as_deref().ok_or_else(|| {
                    format!(
                        "Bloco <db id={:?}> precisa de let=\"variavel\" para executar GET",
                        db.id
                    )
                })?;
                if !is_rust_identifier(variable) {
                    return Err(format!("Nome inválido em let={variable:?}"));
                }
                get_count += 1;
                statements.push(DbStatement::Get {
                    key: key.to_string(),
                    variable: variable.to_string(),
                });
            } else {
                return Err(format!(
                    "Operação local não suportada: {statement:?}; use SET chave = :parametro ou GET chave"
                ));
            }
        }
        if get_count > 1 {
            return Err(
                "Um bloco <db> só pode conter um GET por causa do único atributo let".to_string(),
            );
        }
        operations.push((db, statements));
    }
    Ok(operations)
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

  function readLocal(key) {
    const saved = localStorage.getItem(`oxidact:${key}`);
    if (saved === null) return "";
    try { return JSON.parse(saved); } catch { return saved; }
  }
  for (const operation of config.operations) {
    if (operation.src) continue;
    for (const statement of operation.statements) {
      if (statement.op === "get") state[statement.variable] = readLocal(statement.key);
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
      } else {
        for (const statement of operation.statements) {
          if (statement.op === "get") {
            state[statement.variable] = readLocal(statement.key);
          } else if (statement.op === "set") {
            if (!operation.mutable) throw new Error("A operação SET exige o atributo mutable");
            const value = state[statement.parameter] ?? "";
            localStorage.setItem(`oxidact:${statement.key}`, JSON.stringify(value));
            state[statement.key] = value;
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
    fn remote_db_is_web_only_and_href_is_rejected() {
        let remote_db =
            parse_oml(r#"<db lang="sql" src="https://api.example.test/users">SELECT 1</db>"#)
                .unwrap();
        let generated_html = generate_html(&remote_db, None).unwrap();
        assert!(generated_html.contains("https://api.example.test/users"));
        assert!(generated_html
            .contains(r#"JSON.stringify({ id: operation.id, lang: operation.lang, params })"#));
        assert!(generated_html.contains(r#""lang":"sql""#));
        assert!(generate_rust(&remote_db, None)
            .unwrap_err()
            .contains("apenas no runtime Web"));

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

        assert!(generated.contains("oxd_core::KvStore::open_default()?"));
        assert!(generated.contains("__oxd_store.set(\"nome\", &__oxd_value_0)?;"));
    }

    #[test]
    fn declared_database_languages_share_the_same_local_backend() {
        for language in ["kv", "sql", "nosql"] {
            let source = format!(
                r#"<db lang="{language}" id="load" let="name">GET name</db>
<db lang="{language}" id="save" mutable>SET name = :name</db>"#
            );
            let oml = parse_oml(&source).unwrap();
            let generated_rust = generate_rust(&oml, None).unwrap();
            let generated_html = generate_html(&oml, None).unwrap();

            assert!(generated_rust.contains("oxd_core::KvStore::open_default()?"));
            assert!(generated_rust.contains("__oxd_store.get(\"name\")?"));
            assert!(generated_rust.contains("__oxd_store.set(\"name\", &__oxd_value_0)?;"));
            assert!(generated_html.contains(&format!(r#""lang":"{language}""#)));
        }
    }

    #[test]
    fn local_get_returns_a_binding_in_rust_and_initializes_web_state() {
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
            "__oxd_state.insert(\"nome\".to_string(), __oxd_store.get(\"nome\")?.unwrap_or_default());"
        ));
        assert!(html.contains(r#"{"op":"get","key":"nome","variable":"nome"}"#));
        assert!(html.contains("state[statement.variable] = readLocal(statement.key)"));
    }

    #[test]
    fn local_get_requires_a_let_binding() {
        let oml = parse_oml(r#"<db lang="kv" id="carregar">GET nome</db>"#).unwrap();
        assert!(generate_html(&oml, None)
            .unwrap_err()
            .contains("let=\"variavel\""));
    }

    #[test]
    fn rejects_local_operations_outside_supported_set_subset() {
        let oml = parse_oml(r#"<db lang="kv" id="remover" mutable>DELETE nome</db>"#).unwrap();
        assert!(generate_rust(&oml, None)
            .unwrap_err()
            .contains("Operação local não suportada"));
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
